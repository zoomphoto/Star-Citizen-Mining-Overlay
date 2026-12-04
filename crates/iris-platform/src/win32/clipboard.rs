use crate::ClipboardWatcher;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HANDLE, HGLOBAL};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardSequenceNumber, OpenClipboard,
    SetClipboardData,
};
use windows::Win32::System::Memory::{
    GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, MapVirtualKeyW, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT,
    KEYEVENTF_KEYUP, KEYEVENTF_SCANCODE, MAPVK_VK_TO_VSC, VIRTUAL_KEY, VK_CONTROL, VK_F12,
    VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_MENU, VK_OEM_2, VK_RCONTROL, VK_RETURN, VK_RMENU,
    VK_RSHIFT, VK_SHIFT,
};

const CF_UNICODETEXT: u32 = 13;
static AUTOTYPE_IN_PROGRESS: AtomicBool = AtomicBool::new(false);

/// Copies UTF-8 text onto the Windows clipboard (used by Zero-Input `/showlocation` Clipboard Helper).
pub fn set_clipboard_text(text: &str) -> anyhow::Result<()> {
    let mut wide: Vec<u16> = text.encode_utf16().collect();
    wide.push(0);
    let byte_len = wide.len() * std::mem::size_of::<u16>();

    unsafe {
        // Retry briefly in case another app momentarily holds the clipboard open
        let mut opened = false;
        for _ in 0..8 {
            if OpenClipboard(None).is_ok() {
                opened = true;
                break;
            }
            thread::sleep(Duration::from_millis(12));
        }
        if !opened {
            anyhow::bail!("Could not open Windows clipboard");
        }

        let _ = EmptyClipboard();
        let Ok(hmem) = GlobalAlloc(GMEM_MOVEABLE, byte_len) else {
            let _ = CloseClipboard();
            anyhow::bail!("GlobalAlloc failed for clipboard text");
        };
        let ptr = GlobalLock(hmem) as *mut u16;
        if ptr.is_null() {
            let _ = CloseClipboard();
            anyhow::bail!("GlobalLock failed for clipboard text");
        }
        std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr, wide.len());
        let _ = GlobalUnlock(hmem);

        let set_res = SetClipboardData(CF_UNICODETEXT, HANDLE(hmem.0));
        let _ = CloseClipboard();
        if set_res.is_err() {
            anyhow::bail!("SetClipboardData failed");
        }
    }
    Ok(())
}

/// Opt-in Windows `/showlocation` auto-type helper: waits for hotkey modifiers (`Ctrl`/`Alt`/`Shift`)
/// to release so `Alt+Enter` is never triggered, then sends hardware scan codes for
/// `[F12 ->] Enter -> /showlocation -> Enter [-> F12]` into the focused Star Citizen window.
pub fn trigger_showlocation_autotype(toggle_f12: bool) -> anyhow::Result<()> {
    if AUTOTYPE_IN_PROGRESS
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return Ok(());
    }

    thread::Builder::new()
        .name("sc-overlay-showlocation-type".to_string())
        .spawn(move || {
            struct ResetGuard;
            impl Drop for ResetGuard {
                fn drop(&mut self) {
                    AUTOTYPE_IN_PROGRESS.store(false, Ordering::SeqCst);
                }
            }
            let _guard = ResetGuard;

            // 1. Wait up to 750 ms for Alt/Ctrl/Shift from the hotkey chord to be released
            let wait_start = Instant::now();
            while wait_start.elapsed() < Duration::from_millis(750) {
                if !any_modifier_held() {
                    break;
                }
                thread::sleep(Duration::from_millis(15));
            }
            // Brief settle delay after modifier release
            thread::sleep(Duration::from_millis(45));

            // 2. Optionally un-hide chat visor with F12
            if toggle_f12 {
                tap_vk(VK_F12, 35);
                thread::sleep(Duration::from_millis(160));
            }

            // 3. Open Star Citizen chat input line
            tap_vk(VK_RETURN, 35);
            thread::sleep(Duration::from_millis(150));

            // 4. Type `/showlocation` using hardware scan codes (reliable in StarEngine/DirectInput)
            for ch in "/showlocation".bytes() {
                if let Some(vk) = ascii_to_vk(ch) {
                    tap_vk(vk, 18);
                    thread::sleep(Duration::from_millis(18));
                }
            }
            thread::sleep(Duration::from_millis(60));

            // 5. Submit `/showlocation` (copies exact coordinates to clipboard)
            tap_vk(VK_RETURN, 35);

            // 6. Optionally re-hide chat visor with F12
            if toggle_f12 {
                thread::sleep(Duration::from_millis(180));
                tap_vk(VK_F12, 35);
            }
        })?;

    Ok(())
}

fn any_modifier_held() -> bool {
    unsafe {
        let down = |vk: VIRTUAL_KEY| (GetAsyncKeyState(vk.0 as i32) as u16 & 0x8000) != 0;
        down(VK_CONTROL)
            || down(VK_LCONTROL)
            || down(VK_RCONTROL)
            || down(VK_MENU)
            || down(VK_LMENU)
            || down(VK_RMENU)
            || down(VK_SHIFT)
            || down(VK_LSHIFT)
            || down(VK_RSHIFT)
    }
}

fn ascii_to_vk(ch: u8) -> Option<VIRTUAL_KEY> {
    match ch {
        b'/' => Some(VK_OEM_2),
        b'a'..=b'z' => Some(VIRTUAL_KEY((ch - b'a' + b'A') as u16)),
        b'0'..=b'9' => Some(VIRTUAL_KEY(ch as u16)),
        _ => None,
    }
}

fn tap_vk(vk: VIRTUAL_KEY, hold_ms: u64) {
    unsafe {
        let scan = MapVirtualKeyW(vk.0 as u32, MAPVK_VK_TO_VSC) as u16;
        let down = INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(0),
                    wScan: scan,
                    dwFlags: KEYEVENTF_SCANCODE,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };
        let up = INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(0),
                    wScan: scan,
                    dwFlags: KEYEVENTF_SCANCODE | KEYEVENTF_KEYUP,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };
        let _ = SendInput(&[down], std::mem::size_of::<INPUT>() as i32);
        thread::sleep(Duration::from_millis(hold_ms));
        let _ = SendInput(&[up], std::mem::size_of::<INPUT>() as i32);
    }
}

/// Zero-overhead Win32 clipboard watcher using `GetClipboardSequenceNumber()`.
/// Only opens the clipboard when the kernel sequence counter actually advances.
pub struct Win32ClipboardWatcher {
    last_seq: u32,
}

impl Win32ClipboardWatcher {
    pub fn new() -> Self {
        let initial_seq = unsafe { GetClipboardSequenceNumber() };
        Self {
            last_seq: initial_seq,
        }
    }
}

impl Default for Win32ClipboardWatcher {
    fn default() -> Self {
        Self::new()
    }
}

impl ClipboardWatcher for Win32ClipboardWatcher {
    fn poll_text(&mut self) -> Option<String> {
        let seq = unsafe { GetClipboardSequenceNumber() };
        if seq == 0 || seq == self.last_seq {
            return None;
        }
        // Only advance `last_seq` once we successfully open the clipboard so a transient
        // lock by Star Citizen doesn't cause us to miss a `/showlocation` copy.
        unsafe {
            if OpenClipboard(None).is_err() {
                return None;
            }
            self.last_seq = seq;
            let text = read_unicode_clipboard();
            let _ = CloseClipboard();
            text
        }
    }
}

unsafe fn read_unicode_clipboard() -> Option<String> {
    let handle = GetClipboardData(CF_UNICODETEXT).ok()?;
    if handle.0.is_null() {
        return None;
    }
    let hglobal = HGLOBAL(handle.0);
    let byte_len = GlobalSize(hglobal);
    if byte_len < 2 {
        return None;
    }
    let ptr = GlobalLock(hglobal) as *const u16;
    if ptr.is_null() {
        return None;
    }
    let max_u16 = (byte_len / 2).min(65_536);
    let slice = std::slice::from_raw_parts(ptr, max_u16);
    let nul_pos = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
    let text = String::from_utf16_lossy(&slice[..nul_pos]);
    let _ = GlobalUnlock(hglobal);
    if text.is_empty() {
        None
    } else {
        Some(text)
    }
}

