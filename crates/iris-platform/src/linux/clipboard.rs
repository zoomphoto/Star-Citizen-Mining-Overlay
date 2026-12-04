use crate::ClipboardWatcher;
use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

static AUTOTYPE_IN_PROGRESS: AtomicBool = AtomicBool::new(false);

/// Copies UTF-8 text onto the Linux clipboard via `wl-copy` (Wayland) or `xclip`/`xsel` (X11).
pub fn set_clipboard_text(text: &str) -> anyhow::Result<()> {
    let candidates: &[(&str, &[&str])] = if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        &[
            ("wl-copy", &[]),
            ("xclip", &["-selection", "clipboard"]),
            ("xsel", &["-ib"]),
        ]
    } else {
        &[
            ("xclip", &["-selection", "clipboard"]),
            ("xsel", &["-ib"]),
            ("wl-copy", &[]),
        ]
    };

    for (bin, args) in candidates {
        if let Ok(mut child) = Command::new(bin)
            .args(*args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(text.as_bytes());
            }
            if let Ok(st) = child.wait() {
                if st.success() {
                    return Ok(());
                }
            }
        }
    }
    anyhow::bail!("Could not write clipboard (install wl-clipboard or xclip)")
}

/// Opt-in Linux `/showlocation` auto-type helper using `ydotool` (Wayland) or `xdotool` (X11).
pub fn trigger_showlocation_autotype(toggle_f12: bool) -> anyhow::Result<()> {
    let has_ydotool = Command::new("which")
        .arg("ydotool")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    let has_xdotool = Command::new("which")
        .arg("xdotool")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());

    if !has_ydotool && !has_xdotool {
        anyhow::bail!(
            "Auto-Type on Linux requires `ydotool` (Wayland) or `xdotool` (X11). Switch to Clipboard Helper mode or install ydotool."
        );
    }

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

            // Allow hotkey modifiers to release cleanly
            thread::sleep(Duration::from_millis(320));

            if has_ydotool {
                // Linux evdev keycodes: F12=88, Enter=28
                if toggle_f12 {
                    let _ = Command::new("ydotool").args(["key", "88:1", "88:0"]).status();
                    thread::sleep(Duration::from_millis(160));
                }
                let _ = Command::new("ydotool").args(["key", "28:1", "28:0"]).status();
                thread::sleep(Duration::from_millis(150));
                let _ = Command::new("ydotool")
                    .args(["type", "--key-delay", "18", "/showlocation"])
                    .status();
                thread::sleep(Duration::from_millis(60));
                let _ = Command::new("ydotool").args(["key", "28:1", "28:0"]).status();
                if toggle_f12 {
                    thread::sleep(Duration::from_millis(180));
                    let _ = Command::new("ydotool").args(["key", "88:1", "88:0"]).status();
                }
            } else if has_xdotool {
                if toggle_f12 {
                    let _ = Command::new("xdotool").args(["key", "F12"]).status();
                    thread::sleep(Duration::from_millis(160));
                }
                let _ = Command::new("xdotool").args(["key", "Return"]).status();
                thread::sleep(Duration::from_millis(150));
                let _ = Command::new("xdotool")
                    .args(["type", "--delay", "20", "/showlocation"])
                    .status();
                thread::sleep(Duration::from_millis(60));
                let _ = Command::new("xdotool").args(["key", "Return"]).status();
                if toggle_f12 {
                    thread::sleep(Duration::from_millis(180));
                    let _ = Command::new("xdotool").args(["key", "F12"]).status();
                }
            }
        })?;

    Ok(())
}

/// Lightweight Linux clipboard watcher supporting Wayland (`wl-paste`) and X11 (`xclip` / `xsel`).
pub struct LinuxClipboardWatcher {
    last_poll: Instant,
    last_text: String,
    initialized: bool,
}

impl LinuxClipboardWatcher {
    pub fn new() -> Self {
        Self {
            last_poll: Instant::now() - Duration::from_secs(1),
            last_text: String::new(),
            initialized: false,
        }
    }

    fn read_clipboard_text() -> Option<String> {
        let candidates: &[(&str, &[&str])] = if std::env::var_os("WAYLAND_DISPLAY").is_some() {
            &[
                ("wl-paste", &["--no-newline", "--type", "text/plain"]),
                ("xclip", &["-o", "-selection", "clipboard"]),
                ("xsel", &["-ob"]),
            ]
        } else {
            &[
                ("xclip", &["-o", "-selection", "clipboard"]),
                ("xsel", &["-ob"]),
                ("wl-paste", &["--no-newline", "--type", "text/plain"]),
            ]
        };

        for (bin, args) in candidates {
            if let Ok(out) = Command::new(bin).args(*args).output() {
                if out.status.success() {
                    if let Ok(s) = String::from_utf8(out.stdout) {
                        return Some(s);
                    }
                }
            }
        }
        None
    }
}

impl Default for LinuxClipboardWatcher {
    fn default() -> Self {
        Self::new()
    }
}

impl ClipboardWatcher for LinuxClipboardWatcher {
    fn poll_text(&mut self) -> Option<String> {
        if self.last_poll.elapsed() < Duration::from_millis(450) {
            return None;
        }
        self.last_poll = Instant::now();
        let current = Self::read_clipboard_text()?;
        if !self.initialized {
            self.initialized = true;
            self.last_text = current;
            return None;
        }
        if current == self.last_text || current.is_empty() {
            return None;
        }
        self.last_text = current.clone();
        Some(current)
    }
}

