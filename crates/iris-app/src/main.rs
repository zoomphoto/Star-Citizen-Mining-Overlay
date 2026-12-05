#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod coordinator;
mod state;
mod tauri_commands;

use chrono::Local;
use coordinator::spawn_coordinator;
use crossbeam_channel::unbounded;
use iris_core::config::{
    AppSettingsToml, DataPaths, DossierNotes, SocialConfig, SocialConfigToml,
};
use iris_core::lookup::{CacheDatabase, RsiClient};
use iris_core::waypoints::WaypointStore;
use iris_platform::{IpcCommand, SingleInstanceIpc};
use parking_lot::{Mutex, RwLock};
use state::AppSharedState;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::sync::Arc;
use tauri::{Manager, RunEvent, WindowEvent};

#[derive(Default)]
struct CliOptions {
    force_portable: bool,
    start_minimized: bool,
    ipc_cmd: Option<IpcCommand>,
    print_help: bool,
    print_version: bool,
}

impl CliOptions {
    fn parse() -> Self {
        let mut opts = Self::default();
        for arg in std::env::args().skip(1) {
            match arg.as_str() {
                "--portable" => opts.force_portable = true,
                "--minimized" | "--tray" | "--silent" => opts.start_minimized = true,
                "--settings" => opts.ipc_cmd = Some(IpcCommand::OpenSettings),
                "--toggle" => opts.ipc_cmd = Some(IpcCommand::ToggleOverlay),
                "--toggle-players" | "--players" => {
                    opts.ipc_cmd = Some(IpcCommand::TogglePlayersOrgs)
                }
                "--debug" => opts.ipc_cmd = Some(IpcCommand::ToggleDebugOverlay),
                "--timed" => opts.ipc_cmd = Some(IpcCommand::TimedOverlay),
                "--interactive" => opts.ipc_cmd = Some(IpcCommand::InteractiveOverlay),
                "--save-poi" => opts.ipc_cmd = Some(IpcCommand::SaveWaypoint),
                "--broadcast-poi" => opts.ipc_cmd = Some(IpcCommand::BroadcastPoi),
                "--showlocation" => opts.ipc_cmd = Some(IpcCommand::ShowLocation),
                "--clear-trail" => opts.ipc_cmd = Some(IpcCommand::ClearBreadcrumbs),
                "--radar-zoom-in" => opts.ipc_cmd = Some(IpcCommand::RadarZoomIn),
                "--radar-zoom-out" => opts.ipc_cmd = Some(IpcCommand::RadarZoomOut),
                "--radar-scale-cycle" => opts.ipc_cmd = Some(IpcCommand::CycleRadarScale),
                "--quit" => opts.ipc_cmd = Some(IpcCommand::Quit),
                "-h" | "--help" => opts.print_help = true,
                "-V" | "--version" => opts.print_version = true,
                _ => {}
            }
        }
        opts
    }
}

fn attach_parent_console_on_windows() {
    #[cfg(windows)]
    unsafe {
        use windows_AttachConsole::{AttachConsole, GetStdHandle, STD_OUTPUT_HANDLE};
        let handle = GetStdHandle(STD_OUTPUT_HANDLE);
        if handle == 0 || handle == -1isize {
            let _ = AttachConsole(u32::MAX);
        }
    }
}

#[cfg(windows)]
#[allow(non_snake_case)]
mod windows_AttachConsole {
    pub const STD_OUTPUT_HANDLE: u32 = -11i32 as u32;
    #[link(name = "kernel32")]
    extern "system" {
        pub fn GetStdHandle(nStdHandle: u32) -> isize;
        pub fn AttachConsole(dwProcessId: u32) -> i32;
    }
}

fn main() -> anyhow::Result<()> {
    let cli = CliOptions::parse();
    if cli.print_version {
        attach_parent_console_on_windows();
        println!("sc-overlay {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if cli.print_help {
        attach_parent_console_on_windows();
        println!(
            "SC Overlay v{} — Cross-platform Star Citizen overlay for Windows 11 & Bazzite Linux\n\n\
             USAGE:\n  sc-overlay [OPTIONS]\n\n\
             OPTIONS:\n  \
               --settings      Open or focus the Settings window\n  \
               --minimized     Start hidden in the system tray\n  \
               --toggle          Toggle the overlay on/off (signals running instance)\n  \
               --toggle-players  Toggle Players & Orgs nameplate scanning on/off (CPU saver)\n  \
               --debug           Toggle the live Debug / Heartbeat HUD on/off (signals running instance)\n  \
               --timed         Trigger timed overlay peek (signals running instance)\n  \
               --interactive   Open/close Interactive Citizen Dossier (signals running instance)\n  \
               --save-poi          Save current position as a POI beacon (signals running instance)\n  \
               --broadcast-poi     Open in-game POI Broadcast form (Name, Priority, Broadcast)\n  \
               --showlocation      Trigger /showlocation coordinate capture (Clipboard Helper or Auto-Type)\n  \
               --clear-trail       Clear recorded /showlocation mining breadcrumbs (signals running instance)\n  \
               --radar-zoom-in     Zoom breadcrumb radar in one step (e.g. 100 km -> 50 km)\n  \
               --radar-zoom-out    Zoom breadcrumb radar out one step (e.g. 10 km -> 25 km)\n  \
               --radar-scale-cycle Cycle breadcrumb radar scale presets (1 km .. 1000 km / Auto)\n  \
               --quit              Stop a running SC Overlay instance\n  \
               --portable      Store Config/, Data/, and Logs/ next to the executable\n  \
               -h, --help      Print help\n  \
               -V, --version   Print version",
            env!("CARGO_PKG_VERSION")
        );
        return Ok(());
    }

    let paths = DataPaths::resolve(cli.force_portable);
    paths.seed_defaults_if_missing();

    let cmd_for_existing = cli.ipc_cmd.unwrap_or(IpcCommand::OpenSettings);
    let ipc = match SingleInstanceIpc::acquire_or_send(&paths.data_dir, cmd_for_existing) {
        Ok(guard) => {
            if cli.ipc_cmd == Some(IpcCommand::Quit) {
                return Ok(());
            }
            guard
        }
        Err(sent_to_existing) => {
            if sent_to_existing || cli.ipc_cmd == Some(IpcCommand::Quit) {
                return Ok(());
            }
            anyhow::bail!("Could not bind local single-instance IPC socket");
        }
    };

    let settings_loaded = AppSettingsToml::load(&paths.settings_file());
    let settings = settings_loaded.settings;

    init_logging(&paths, settings.session_log_enabled);
    tracing::info!(
        "Starting SC Overlay v{} (config_dir={}, data_dir={})",
        env!("CARGO_PKG_VERSION"),
        paths.config_dir.display(),
        paths.data_dir.display()
    );

    let social_loaded = SocialConfigToml::load(&paths.social_config_file());
    let mut social = social_loaded.config.unwrap_or_else(SocialConfig::default);
    social.ensure_normalized();

    let notes = Arc::new(RwLock::new(DossierNotes::load(&paths.dossier_notes_file())));
    let cache = Arc::new(
        CacheDatabase::open_file(&paths.cache_db_file()).or_else(|e| {
            tracing::warn!(
                "Opening cache.db failed ({}), falling back to in-memory cache",
                e
            );
            CacheDatabase::open_in_memory()
        })?,
    );
    let rsi_client = Arc::new(RsiClient::new()?);
    let waypoints = WaypointStore::load(&paths.waypoints_file());

    let action_only = matches!(
        cli.ipc_cmd,
        Some(
            IpcCommand::ToggleOverlay
                | IpcCommand::TogglePlayersOrgs
                | IpcCommand::ToggleDebugOverlay
                | IpcCommand::TimedOverlay
                | IpcCommand::InteractiveOverlay
                | IpcCommand::SaveWaypoint
                | IpcCommand::BroadcastPoi
                | IpcCommand::ShowLocation
                | IpcCommand::ClearBreadcrumbs
                | IpcCommand::RadarZoomIn
                | IpcCommand::RadarZoomOut
                | IpcCommand::CycleRadarScale
        )
    );
    let start_settings_open = !cli.start_minimized && !action_only;

    let (coord_tx, coord_rx) = unbounded();
    let shared = AppSharedState::new(
        paths,
        settings,
        social,
        notes,
        cache,
        rsi_client,
        waypoints,
        start_settings_open,
        coord_tx,
    );

    if !social_loaded.errors.is_empty() {
        shared.set_status(
            format!(
                "Warning in social-config.txt: {}",
                social_loaded.errors.join("; ")
            ),
            true,
        );
    } else if !settings_loaded.warnings.is_empty() {
        shared.set_status(settings_loaded.warnings.join(" "), false);
    }

    spawn_coordinator(Arc::clone(&shared), ipc, coord_rx, cli.ipc_cmd);

    let shared_for_setup = Arc::clone(&shared);
    let shared_for_events = Arc::clone(&shared);

    let app = tauri::Builder::default()
        .manage(Arc::clone(&shared))
        .invoke_handler(tauri::generate_handler![
            tauri_commands::get_app_snapshot,
            tauri_commands::get_interactive_snapshot,
            tauri_commands::toggle_overlay,
            tauri_commands::toggle_players_orgs,
            tauri_commands::toggle_debug_hud,
            tauri_commands::open_interactive,
            tauri_commands::close_interactive,
            tauri_commands::quit_app,
            tauri_commands::dismiss_status_banner,
            tauri_commands::dismiss_update_banner,
            tauri_commands::open_external_url,
            tauri_commands::open_path,
            tauri_commands::reload_exclusions,
            tauri_commands::copy_to_clipboard,
            tauri_commands::add_player,
            tauri_commands::update_player_color,
            tauri_commands::remove_player,
            tauri_commands::add_org,
            tauri_commands::update_org_color,
            tauri_commands::remove_org,
            tauri_commands::move_org_color_rank,
            tauri_commands::set_orgs_main_org_only,
            tauri_commands::set_attribute_rule,
            tauri_commands::move_rule_color_rank,
            tauri_commands::set_org_rules_main_org_only,
            tauri_commands::set_no_match_color,
            tauri_commands::save_current_waypoint,
            tauri_commands::add_waypoint_from_coords,
            tauri_commands::track_waypoint,
            tauri_commands::untrack_all_waypoints,
            tauri_commands::update_waypoint,
            tauri_commands::delete_waypoint,
            tauri_commands::broadcast_waypoint,
            tauri_commands::import_waypoints_dialog,
            tauri_commands::export_waypoints_dialog,
            tauri_commands::generate_team_pin,
            tauri_commands::save_team_settings,
            tauri_commands::test_team_connection,
            tauri_commands::copy_firebase_rules,
            tauri_commands::update_settings,
            tauri_commands::set_hotkey,
            tauri_commands::trigger_timed_peek,
            tauri_commands::show_test_overlay,
            tauri_commands::clear_breadcrumbs,
            tauri_commands::save_hosted_config_url,
            tauri_commands::sync_hosted_config_now,
            tauri_commands::import_social_config_dialog,
            tauri_commands::export_social_config_dialog,
            tauri_commands::refresh_cache_now,
            tauri_commands::inspect_citizen,
            tauri_commands::save_dossier_note,
        ])
        .setup(move |app| {
            let handle = app.handle().clone();
            if let Some(main_win) = app.get_webview_window("main") {
                let shared_c = Arc::clone(&shared_for_setup);
                let win_c = main_win.clone();
                main_win.on_window_event(move |event| {
                    if let WindowEvent::CloseRequested { api, .. } = event {
                        // Intercept root window [X] so SC Overlay hides to system tray instead of exiting
                        api.prevent_close();
                        shared_c.mark_settings_hidden();
                        let _ = win_c.hide();
                    }
                });
            }
            shared_for_setup.set_ui_handle(handle);
            Ok(())
        })
        .build(tauri::generate_context!())
        .map_err(|e| anyhow::anyhow!("Tauri initialization error: {}", e))?;

    app.run(move |_app_handle, event| {
        if let RunEvent::ExitRequested { api, .. } = event {
            if !shared_for_events
                .quit_requested
                .load(std::sync::atomic::Ordering::Relaxed)
            {
                // Keep running in the system tray when windows are hidden
                api.prevent_exit();
            }
        }
    });

    Ok(())
}

struct DualLogWriter {
    file: Option<Arc<Mutex<fs::File>>>,
}

impl Write for DualLogWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let _ = std::io::stderr().write_all(buf);
        if let Some(f) = &self.file {
            let mut guard = f.lock();
            let _ = guard.write_all(buf);
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        let _ = std::io::stderr().flush();
        if let Some(f) = &self.file {
            let mut guard = f.lock();
            let _ = guard.flush();
        }
        Ok(())
    }
}

fn init_logging(paths: &DataPaths, session_log_enabled: bool) {
    let file_arc = if session_log_enabled {
        let _ = fs::create_dir_all(&paths.logs_dir);
        let date_str = Local::now().format("%Y-%m-%d").to_string();
        let log_path = paths.logs_dir.join(format!("sc-overlay-{}.log", date_str));
        OpenOptions::new()
            .create(true)
            .append(true)
            .open(log_path)
            .ok()
            .map(|f| Arc::new(Mutex::new(f)))
    } else {
        None
    };

    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));

    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_ansi(false)
        .with_writer(move || DualLogWriter {
            file: file_arc.clone(),
        })
        .try_init();
}
