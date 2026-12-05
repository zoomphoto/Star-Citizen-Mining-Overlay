use crate::state::{AppSharedState, CoordinatorCommand, LiveDiagnosticsSnapshot};
use chrono::{Duration as ChronoDuration, Utc};
use crossbeam_channel::Receiver;
use iris_core::breadcrumbs::{
    planetary_enu_basis, zones_match, BreadcrumbTrail, DisplayInfoStabilizer, LocalBodyStabilizer,
    RecordOutcome, SpaceCoord, TeamTrailInput,
};
use iris_core::config::{AppSettings, CaptureMethod, ShowLocationMode};
use iris_core::models::{
    BreadcrumbOverlayInfo, BreadcrumbWaypointPin, DebugOverlayInfo, DebugStatusLevel, IntRect,
    OverlayColor, OverlayModel, ProximityZone, WaypointPriority,
};
use iris_core::overlay::{
    BorderlessNoticeTracker, GameWindowRules, GameWindowState, SoftwareOverlayPainter,
    TestOverlayBuilder, TestOverlayPart, TrackingBoundary,
};
use iris_core::pipeline::{
    LiveDetectionPipeline, PipelineStats, TimedOverlayPress, TimedOverlayRun,
};
use iris_core::team::{TeamInboundEvent, MAX_TEAM_POINTS_PER_MEMBER};
use iris_core::waypoints::{
    HeadingTracker, LivePositionFix, TeamPoiMergeOutcome, WaypointGuidance,
};
use iris_platform::{
    create_clipboard_watcher, create_display_info_ocr, create_frame_capturer, create_game_detector,
    create_hotkey_listener, create_overlay_window, create_tray_backend, open_folder_or_file,
    set_clipboard_text, trigger_showlocation_autotype, HotkeyAction, IpcCommand,
    OverlayWindowBackend, SingleInstanceIpc, TrayAction,
};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

const TEST_OVERLAY_DURATION_MS: f64 = 15_000.0;
const TOGGLE_TOAST_DURATION_MS: f64 = 2_400.0;
const BREADCRUMB_TOAST_DURATION_MS: f64 = 5_000.0;
const BORDERLESS_TOAST_DURATION_MS: f64 = 8_000.0;

pub fn spawn_coordinator(
    shared: Arc<AppSharedState>,
    ipc: SingleInstanceIpc,
    cmd_rx: Receiver<CoordinatorCommand>,
    initial_action: Option<IpcCommand>,
) {
    thread::Builder::new()
        .name("sc-overlay-coordinator".to_string())
        .spawn(move || {
            run_coordinator_loop(shared, ipc, cmd_rx, initial_action);
        })
        .expect("failed to spawn sc-overlay-coordinator thread");
}

fn run_coordinator_loop(
    shared: Arc<AppSharedState>,
    ipc: SingleInstanceIpc,
    cmd_rx: Receiver<CoordinatorCommand>,
    initial_action: Option<IpcCommand>,
) {
    let epoch = Instant::now();
    let now_ms_fn = || epoch.elapsed().as_secs_f64() * 1000.0;

    let initial_settings = shared.settings.read().clone();
    let mut detector = create_game_detector();
    let mut capturer = create_frame_capturer();
    let mut hotkeys = create_hotkey_listener(&initial_settings);
    let mut clipboard = create_clipboard_watcher();
    let display_info_ocr = create_display_info_ocr();
    let mut display_info_stab = DisplayInfoStabilizer::default();
    let mut local_body_stab = LocalBodyStabilizer::default();
    let mut live_space_pos: Option<SpaceCoord> = None;
    let mut live_pos_fix = LivePositionFix::default();
    let mut last_body_seen_ms: f64 = f64::NEG_INFINITY;
    let mut active_body_key: Option<String> = None;
    let mut root_heading_tracker = HeadingTracker::default();
    let mut body_heading_tracker = HeadingTracker::default();
    let mut last_display_info_submit_ms: f64 = f64::NEG_INFINITY;
    let mut last_ocr_diag_log_ms: f64 = f64::NEG_INFINITY;
    let mut breadcrumbs = if initial_settings.breadcrumbs_persist {
        BreadcrumbTrail::load(&shared.paths.breadcrumbs_file())
    } else {
        BreadcrumbTrail::default()
    };
    let mut cached_breadcrumb_info: Option<BreadcrumbOverlayInfo> = None;
    let mut last_breadcrumb_refresh_ms: f64 = f64::NEG_INFINITY;
    let mut uploaded_team_pt_ids: std::collections::VecDeque<u64> =
        std::collections::VecDeque::new();
    let mut last_team_pos_upload: Option<(SpaceCoord, f64)> = None;
    {
        let summary = if breadcrumbs.is_empty() {
            "No breadcrumbs recorded yet".to_string()
        } else {
            breadcrumbs
                .build_overlay_info(
                    initial_settings.breadcrumbs_visited_radius_km as f64,
                    initial_settings.effective_breadcrumb_radar_km(),
                    initial_settings.breadcrumbs_screen_cloud,
                    None,
                    Utc::now(),
                )
                .map(|i| i.headline)
                .unwrap_or_else(|| "Trail loaded".to_string())
        };
        *shared.breadcrumb_summary.write() = (breadcrumbs.len(), summary);
    }
    let mut tray = match create_tray_backend(
        !initial_settings.overlay_disabled,
        initial_settings.players_orgs_enabled,
        initial_settings.debug_overlay_enabled,
        initial_settings.breadcrumbs_radar_range_km,
    ) {
        Ok(t) => Some(t),
        Err(e) => {
            tracing::warn!("System tray unavailable: {}", e);
            None
        }
    };
    let mut overlay: Option<Box<dyn OverlayWindowBackend>> = match create_overlay_window() {
        Ok(o) => Some(o),
        Err(e) => {
            tracing::warn!("Overlay window init deferred ({})", e);
            None
        }
    };

    let mut pipeline = LiveDetectionPipeline::new(
        shared.paths.clone(),
        Arc::clone(&shared.cache),
        Arc::clone(&shared.notes),
        Arc::clone(&shared.rsi_client),
    );
    let mut painter = SoftwareOverlayPainter::new();
    let mut timed_run = TimedOverlayRun::default();
    let mut borderless_tracker = BorderlessNoticeTracker::default();
    let mut borderless_until_ms = f64::NEG_INFINITY;
    let mut transient_toast: Option<(String, f64)> = None;
    let mut center_toast: Option<(String, f64)> = None;
    let mut test_overlay: Option<(TestOverlayPart, f64)> = None;
    let mut overlay_currently_shown = false;
    let mut last_drawn_model: Option<OverlayModel> = None;
    let mut last_drawn_bounds = IntRect::default();
    let mut last_drawn_vis_cap = false;
    let mut last_roster_len = 0usize;
    let mut capturer_active = false;

    // Live pipeline & capture diagnostics
    let mut coordinator_ticks: u64 = 0;
    let mut rate_window_start_ms: f64 = 0.0;
    let mut ticks_in_window: u32 = 0;
    let mut captures_in_window: u32 = 0;
    let mut loop_hz: f64 = 0.0;
    let mut capture_fps: f64 = 0.0;
    let mut frames_captured: u64 = 0;
    let mut capture_timeouts: u64 = 0;
    let mut capture_errors: u64 = 0;
    let mut last_capture_ms: f64 = f64::NEG_INFINITY;
    let mut last_capture_error: Option<(String, f64)> = None;
    let mut last_stats = PipelineStats::default();
    let mut last_blank_picture = false;
    let mut heartbeat_step: u64 = 0;
    let mut last_debug_refresh_ms: f64 = f64::NEG_INFINITY;
    let mut cached_debug_info: Option<DebugOverlayInfo> = None;
    let mut last_diag_publish_ms: f64 = f64::NEG_INFINITY;
    let mut next_capture_ms: f64 = 0.0;

    // Startup background checks (Hosted Config daily sync + optional release update check)
    {
        let s = shared.settings.read().clone();
        if s.hosted_config_auto_check && !s.hosted_config_url.trim().is_empty() {
            let due = s
                .hosted_config_last_check
                .map(|last| Utc::now() - last >= ChronoDuration::hours(24))
                .unwrap_or(true);
            if due {
                shared.spawn_hosted_config_sync(false);
            }
        }
        shared.spawn_update_check();
    }

    let apply_toggle = |shared: &Arc<AppSharedState>,
                        tray: &mut Option<Box<dyn iris_platform::TrayBackend>>,
                        timed_run: &mut TimedOverlayRun,
                        transient_toast: &mut Option<(String, f64)>,
                        now_ms: f64| {
        let new_disabled = {
            let mut s = shared.settings.write();
            s.overlay_disabled = !s.overlay_disabled;
            s.overlay_disabled
        };
        timed_run.stop();
        if let Some(t) = tray.as_mut() {
            t.set_overlay_enabled(!new_disabled);
        }
        let msg = if new_disabled {
            "Overlay DISABLED"
        } else {
            "Overlay ENABLED"
        };
        *transient_toast = Some((msg.to_string(), now_ms + TOGGLE_TOAST_DURATION_MS));
        shared.save_settings(false);
    };

    let apply_players_orgs_toggle = |shared: &Arc<AppSharedState>,
                                     tray: &mut Option<Box<dyn iris_platform::TrayBackend>>,
                                     pipeline: &mut LiveDetectionPipeline,
                                     last_roster_len: &mut usize,
                                     transient_toast: &mut Option<(String, f64)>,
                                     now_ms: f64| {
        let new_enabled = {
            let mut s = shared.settings.write();
            s.players_orgs_enabled = !s.players_orgs_enabled;
            s.players_orgs_enabled
        };
        if !new_enabled {
            pipeline.reset_nameplate_tracking();
            if *last_roster_len != 0 {
                *last_roster_len = 0;
                shared.live_roster.write().clear();
            }
        }
        if let Some(t) = tray.as_mut() {
            t.set_players_orgs_enabled(new_enabled);
        }
        let msg = if new_enabled {
            "Players & Orgs ENABLED"
        } else {
            "Players & Orgs DISABLED (CPU Saver)"
        };
        *transient_toast = Some((msg.to_string(), now_ms + TOGGLE_TOAST_DURATION_MS));
        shared.save_settings(false);
    };

    let apply_debug_toggle = |shared: &Arc<AppSharedState>,
                              tray: &mut Option<Box<dyn iris_platform::TrayBackend>>,
                              transient_toast: &mut Option<(String, f64)>,
                              now_ms: f64| {
        let new_debug = {
            let mut s = shared.settings.write();
            s.debug_overlay_enabled = !s.debug_overlay_enabled;
            s.debug_overlay_enabled
        };
        if let Some(t) = tray.as_mut() {
            t.set_debug_enabled(new_debug);
        }
        let msg = if new_debug {
            "Debug HUD ON"
        } else {
            "Debug HUD OFF"
        };
        *transient_toast = Some((msg.to_string(), now_ms + TOGGLE_TOAST_DURATION_MS));
        shared.save_settings(false);
    };

    let apply_timed =
        |shared: &Arc<AppSharedState>, timed_run: &mut TimedOverlayRun, now_ms: f64| {
            let (disabled, secs) = {
                let s = shared.settings.read();
                (s.overlay_disabled, s.timed_overlay_seconds)
            };
            let res = timed_run.press(disabled, secs, now_ms.round() as i64);
            if matches!(
                res,
                TimedOverlayPress::Started | TimedOverlayPress::Restarted
            ) {
                tracing::debug!("Timed overlay peek activated for {}s", secs);
            }
        };

    let apply_interactive = |shared: &Arc<AppSharedState>| {
        let prev = shared.interactive_open.load(Ordering::Relaxed);
        shared.interactive_focus_poi.store(false, Ordering::Relaxed);
        shared.interactive_open.store(!prev, Ordering::Relaxed);
        shared.request_repaint();
    };

    let apply_open_broadcast_poi = |shared: &Arc<AppSharedState>| {
        shared.interactive_focus_poi.store(true, Ordering::Relaxed);
        shared.interactive_open.store(true, Ordering::Relaxed);
        shared.request_repaint();
    };

    let apply_showlocation = |shared: &Arc<AppSharedState>,
                              transient_toast: &mut Option<(String, f64)>,
                              center_toast: &mut Option<(String, f64)>,
                              now_ms: f64| {
        let (mode, toggle_f12) = {
            let s = shared.settings.read();
            (s.showlocation_mode, s.showlocation_toggle_f12)
        };
        match mode {
            ShowLocationMode::ClipboardHelper => match set_clipboard_text("/showlocation") {
                Ok(()) => {
                    *center_toast = Some((
                        "COPIED /showlocation — Press Enter, Ctrl+V, Enter in SC".to_string(),
                        now_ms + BREADCRUMB_TOAST_DURATION_MS,
                    ));
                }
                Err(err) => {
                    let msg = format!("Clipboard write failed: {}", err);
                    *transient_toast = Some((msg.clone(), now_ms + BREADCRUMB_TOAST_DURATION_MS));
                    shared.set_status(msg, true);
                }
            },
            ShowLocationMode::AutoType => {
                let g = shared.last_game_window.read().clone();
                if !g.present || !g.focused || g.minimized {
                    *transient_toast = Some((
                        "Focus Star Citizen first to run /showlocation".to_string(),
                        now_ms + TOGGLE_TOAST_DURATION_MS,
                    ));
                    return;
                }
                match trigger_showlocation_autotype(toggle_f12) {
                    Ok(()) => {
                        let f12_tag = if toggle_f12 { " (with F12)" } else { "" };
                        *transient_toast = Some((
                            format!("Running /showlocation{}…", f12_tag),
                            now_ms + TOGGLE_TOAST_DURATION_MS,
                        ));
                    }
                    Err(err) => {
                        let msg = format!("/showlocation auto-type error: {}", err);
                        *transient_toast =
                            Some((msg.clone(), now_ms + BREADCRUMB_TOAST_DURATION_MS));
                        shared.set_status(msg, true);
                    }
                }
            }
        }
    };

    let apply_clear_breadcrumbs = |shared: &Arc<AppSharedState>,
                                   breadcrumbs: &mut BreadcrumbTrail,
                                   display_info_stab: &mut DisplayInfoStabilizer,
                                   live_space_pos: &mut Option<SpaceCoord>,
                                   cached_breadcrumb_info: &mut Option<BreadcrumbOverlayInfo>,
                                   uploaded_team_pt_ids: &mut std::collections::VecDeque<u64>,
                                   transient_toast: &mut Option<(String, f64)>,
                                   now_ms: f64| {
        breadcrumbs.clear();
        display_info_stab.reset();
        uploaded_team_pt_ids.clear();
        shared.team_sync.clear_my_trail();
        *live_space_pos = None;
        *cached_breadcrumb_info = None;
        let path = shared.paths.breadcrumbs_file();
        if shared.settings.read().breadcrumbs_persist {
            let _ = breadcrumbs.save(&path);
        } else {
            let _ = std::fs::remove_file(&path);
        }
        *shared.breadcrumb_summary.write() = (0, "Trail cleared".to_string());
        *transient_toast = Some((
            "Breadcrumb trail cleared".to_string(),
            now_ms + TOGGLE_TOAST_DURATION_MS,
        ));
        shared.request_repaint();
    };

    let apply_step_radar_scale = |shared: &Arc<AppSharedState>,
                                  tray: &mut Option<Box<dyn iris_platform::TrayBackend>>,
                                  cached_breadcrumb_info: &mut Option<BreadcrumbOverlayInfo>,
                                  transient_toast: &mut Option<(String, f64)>,
                                  delta: i32,
                                  wrap: bool,
                                  now_ms: f64| {
        let (new_km, visited_km) = {
            let mut s = shared.settings.write();
            let next = AppSettings::step_breadcrumb_radar_km(
                s.breadcrumbs_radar_range_km,
                s.breadcrumbs_visited_radius_km,
                delta,
                wrap,
            );
            s.breadcrumbs_radar_range_km = next;
            (next, s.breadcrumbs_visited_radius_km)
        };
        *cached_breadcrumb_info = None;
        if let Some(t) = tray.as_mut() {
            t.set_radar_range_km(new_km);
        }
        let label = AppSettings::format_breadcrumb_radar_scale(new_km, visited_km);
        *transient_toast = Some((
            format!("Breadcrumb Radar: {}", label),
            now_ms + TOGGLE_TOAST_DURATION_MS,
        ));
        shared.save_settings_async();
    };

    let apply_save_waypoint = |shared: &Arc<AppSharedState>,
                               live_pos_fix: &LivePositionFix,
                               local_body_stab: &LocalBodyStabilizer,
                               breadcrumbs: &BreadcrumbTrail,
                               name: Option<String>,
                               color: Option<OverlayColor>,
                               priority: WaypointPriority,
                               broadcast: bool,
                               center_toast: &mut Option<(String, f64)>,
                               now_ms: f64| {
        let now_utc = Utc::now();
        // Prefer confirmed planetary lock; if the user hit Save POI right before the 2nd
        // confirming OCR frame arrived, fall back to a fresh (<= 5s) pending planetary read.
        let active_body = live_pos_fix
            .body
            .clone()
            .or_else(|| local_body_stab.recent_pending(now_utc));

        let (coord, local_body, zone_label) = if let Some((disp, key, body_c)) = active_body {
            // Never borrow a stale breadcrumb Root coord from a different star system when we
            // already have a live planetary Object Container fix.
            let root_c = live_pos_fix.root.unwrap_or(body_c);
            (root_c, Some((key, body_c)), Some(disp))
        } else if let Some(root_c) = live_pos_fix.root {
            (root_c, None, live_pos_fix.display_zone.clone())
        } else if let Some(last_bc) = breadcrumbs.points.last() {
            let bc_local = match (last_bc.local_zone.as_deref(), last_bc.local_coord) {
                (Some(lz), Some(lc)) => {
                    let norm = iris_core::breadcrumbs::normalize_zone_key(lz);
                    if norm.is_empty() {
                        None
                    } else {
                        Some((norm, lc))
                    }
                }
                _ => None,
            };
            let z_lbl = bc_local
                .as_ref()
                .map(|(k, _)| iris_core::breadcrumbs::canonical_zone_display(k));
            (last_bc.coord, bc_local, z_lbl)
        } else {
            let msg = "NO POSITION FIX - Enable r_DisplayInfo 2/3 or run /showlocation";
            *center_toast = Some((msg.to_string(), now_ms + BREADCRUMB_TOAST_DURATION_MS));
            shared.set_status(msg, true);
            return;
        };

        let callsign = if broadcast {
            Some(shared.team_config_from_settings().effective_callsign())
        } else {
            None
        };

        let saved = {
            let mut store = shared.waypoints.write();
            store.add_point_full(
                coord,
                local_body,
                name,
                zone_label,
                None,
                color,
                priority,
                callsign,
                broadcast,
                now_utc,
            )
        };
        shared.save_waypoints();

        let mut broadcast_note = String::new();
        if broadcast {
            match shared.team_sync.broadcast_poi(saved.clone()) {
                Ok(()) => {
                    broadcast_note = if saved.priority == WaypointPriority::High {
                        " • BROADCAST [HIGH]".to_string()
                    } else {
                        " • BROADCAST TO TEAM".to_string()
                    };
                }
                Err(err) => {
                    shared.set_status(format!("Saved locally, but broadcast failed: {}", err), true);
                    return;
                }
            }
        }

        let lock_badge = match saved.local_zone.as_deref() {
            Some(z) => format!("ZONE LOCK: {}", z.to_ascii_uppercase()),
            None => "DEEP SPACE".to_string(),
        };
        let toast = format!("POI SAVED: {}  [{}]{}", saved.name, lock_badge, broadcast_note);
        tracing::info!(
            "Saved POI '{}' (id={}, priority={:?}, broadcast={}) root=({:.1}, {:.1}, {:.1}) local_zone={:?}",
            saved.name,
            saved.id,
            saved.priority,
            broadcast,
            saved.coord.x,
            saved.coord.y,
            saved.coord.z,
            saved.local_zone,
        );
        *center_toast = Some((toast, now_ms + BREADCRUMB_TOAST_DURATION_MS));
        shared.set_status(
            format!("Saved POI \"{}\" [{}]{}.", saved.name, lock_badge, broadcast_note),
            false,
        );
    };

    if let Some(cmd) = initial_action {
        let now_ms = now_ms_fn();
        match cmd {
            IpcCommand::OpenSettings => {
                shared.settings_open.store(true, Ordering::Relaxed);
                shared.request_repaint();
            }
            IpcCommand::ToggleOverlay => {
                apply_toggle(
                    &shared,
                    &mut tray,
                    &mut timed_run,
                    &mut transient_toast,
                    now_ms,
                );
            }
            IpcCommand::TogglePlayersOrgs => {
                apply_players_orgs_toggle(
                    &shared,
                    &mut tray,
                    &mut pipeline,
                    &mut last_roster_len,
                    &mut transient_toast,
                    now_ms,
                );
            }
            IpcCommand::ToggleDebugOverlay => {
                apply_debug_toggle(&shared, &mut tray, &mut transient_toast, now_ms);
            }
            IpcCommand::TimedOverlay => apply_timed(&shared, &mut timed_run, now_ms),
            IpcCommand::InteractiveOverlay => apply_interactive(&shared),
            IpcCommand::SaveWaypoint => apply_save_waypoint(
                &shared,
                &live_pos_fix,
                &local_body_stab,
                &breadcrumbs,
                None,
                None,
                WaypointPriority::Normal,
                false,
                &mut center_toast,
                now_ms,
            ),
            IpcCommand::BroadcastPoi => apply_open_broadcast_poi(&shared),
            IpcCommand::ShowLocation => apply_showlocation(
                &shared,
                &mut transient_toast,
                &mut center_toast,
                now_ms,
            ),
            IpcCommand::ClearBreadcrumbs => apply_clear_breadcrumbs(
                &shared,
                &mut breadcrumbs,
                &mut display_info_stab,
                &mut live_space_pos,
                &mut cached_breadcrumb_info,
                &mut uploaded_team_pt_ids,
                &mut transient_toast,
                now_ms,
            ),
            IpcCommand::RadarZoomIn => apply_step_radar_scale(
                &shared,
                &mut tray,
                &mut cached_breadcrumb_info,
                &mut transient_toast,
                -1,
                false,
                now_ms,
            ),
            IpcCommand::RadarZoomOut => apply_step_radar_scale(
                &shared,
                &mut tray,
                &mut cached_breadcrumb_info,
                &mut transient_toast,
                1,
                false,
                now_ms,
            ),
            IpcCommand::CycleRadarScale => apply_step_radar_scale(
                &shared,
                &mut tray,
                &mut cached_breadcrumb_info,
                &mut transient_toast,
                1,
                true,
                now_ms,
            ),
            IpcCommand::Quit => {
                shared.quit_requested.store(true, Ordering::Relaxed);
                shared.request_repaint();
                return;
            }
        }
    }

    while !shared.quit_requested.load(Ordering::Relaxed) {
        let tick_start = Instant::now();
        let now_ms = now_ms_fn();
        let mut hud_urgent_redraw = false;
        coordinator_ticks = coordinator_ticks.wrapping_add(1);
        ticks_in_window += 1;
        if now_ms - rate_window_start_ms >= 500.0 {
            let dt_s = ((now_ms - rate_window_start_ms) / 1000.0).max(0.001);
            loop_hz = ticks_in_window as f64 / dt_s;
            capture_fps = captures_in_window as f64 / dt_s;
            rate_window_start_ms = now_ms;
            ticks_in_window = 0;
            captures_in_window = 0;
        }

        // 1. Drain IPC commands from secondary CLI invocations
        while let Some(ipc_cmd) = ipc.try_recv() {
            match ipc_cmd {
                IpcCommand::OpenSettings => {
                    shared.settings_open.store(true, Ordering::Relaxed);
                    shared
                        .settings_focus_requested
                        .store(true, Ordering::Relaxed);
                    shared.request_repaint();
                }
                IpcCommand::ToggleOverlay => {
                    apply_toggle(
                        &shared,
                        &mut tray,
                        &mut timed_run,
                        &mut transient_toast,
                        now_ms,
                    );
                }
                IpcCommand::TogglePlayersOrgs => {
                    apply_players_orgs_toggle(
                        &shared,
                        &mut tray,
                        &mut pipeline,
                        &mut last_roster_len,
                        &mut transient_toast,
                        now_ms,
                    );
                }
                IpcCommand::ToggleDebugOverlay => {
                    apply_debug_toggle(&shared, &mut tray, &mut transient_toast, now_ms);
                }
                IpcCommand::TimedOverlay => apply_timed(&shared, &mut timed_run, now_ms),
                IpcCommand::InteractiveOverlay => apply_interactive(&shared),
                IpcCommand::SaveWaypoint => apply_save_waypoint(
                    &shared,
                    &live_pos_fix,
                    &local_body_stab,
                    &breadcrumbs,
                    None,
                    None,
                    WaypointPriority::Normal,
                    false,
                    &mut center_toast,
                    now_ms,
                ),
                IpcCommand::BroadcastPoi => apply_open_broadcast_poi(&shared),
                IpcCommand::ShowLocation => apply_showlocation(
                    &shared,
                    &mut transient_toast,
                    &mut center_toast,
                    now_ms,
                ),
                IpcCommand::ClearBreadcrumbs => apply_clear_breadcrumbs(
                    &shared,
                    &mut breadcrumbs,
                    &mut display_info_stab,
                    &mut live_space_pos,
                    &mut cached_breadcrumb_info,
                    &mut uploaded_team_pt_ids,
                    &mut transient_toast,
                    now_ms,
                ),
                IpcCommand::RadarZoomIn => apply_step_radar_scale(
                    &shared,
                    &mut tray,
                    &mut cached_breadcrumb_info,
                    &mut transient_toast,
                    -1,
                    false,
                    now_ms,
                ),
                IpcCommand::RadarZoomOut => apply_step_radar_scale(
                    &shared,
                    &mut tray,
                    &mut cached_breadcrumb_info,
                    &mut transient_toast,
                    1,
                    false,
                    now_ms,
                ),
                IpcCommand::CycleRadarScale => apply_step_radar_scale(
                    &shared,
                    &mut tray,
                    &mut cached_breadcrumb_info,
                    &mut transient_toast,
                    1,
                    true,
                    now_ms,
                ),
                IpcCommand::Quit => {
                    shared.quit_requested.store(true, Ordering::Relaxed);
                    shared.request_repaint();
                }
            }
        }

        // 2. Drain System Tray actions
        let mut pending_tray_actions = Vec::new();
        if let Some(t) = tray.as_ref() {
            while let Some(act) = t.try_recv() {
                pending_tray_actions.push(act);
            }
        }
        for act in pending_tray_actions {
            match act {
                TrayAction::OpenSettings => {
                    shared.settings_open.store(true, Ordering::Relaxed);
                    shared
                        .settings_focus_requested
                        .store(true, Ordering::Relaxed);
                    shared.request_repaint();
                }
                TrayAction::ToggleOverlay => {
                    apply_toggle(
                        &shared,
                        &mut tray,
                        &mut timed_run,
                        &mut transient_toast,
                        now_ms,
                    );
                }
                TrayAction::TogglePlayersOrgs => {
                    apply_players_orgs_toggle(
                        &shared,
                        &mut tray,
                        &mut pipeline,
                        &mut last_roster_len,
                        &mut transient_toast,
                        now_ms,
                    );
                }
                TrayAction::ToggleDebugOverlay => {
                    apply_debug_toggle(&shared, &mut tray, &mut transient_toast, now_ms);
                }
                TrayAction::SaveWaypoint => {
                    apply_save_waypoint(
                        &shared,
                        &live_pos_fix,
                        &local_body_stab,
                        &breadcrumbs,
                        None,
                        None,
                        WaypointPriority::Normal,
                        false,
                        &mut center_toast,
                        now_ms,
                    );
                }
                TrayAction::CycleRadarScale => {
                    apply_step_radar_scale(
                        &shared,
                        &mut tray,
                        &mut cached_breadcrumb_info,
                        &mut transient_toast,
                        1,
                        true,
                        now_ms,
                    );
                }
                TrayAction::ClearBreadcrumbs => {
                    apply_clear_breadcrumbs(
                        &shared,
                        &mut breadcrumbs,
                        &mut display_info_stab,
                        &mut live_space_pos,
                        &mut cached_breadcrumb_info,
                        &mut uploaded_team_pt_ids,
                        &mut transient_toast,
                        now_ms,
                    );
                }
                TrayAction::OpenLogs => {
                    let _ = open_folder_or_file(&shared.paths.logs_dir);
                }
                TrayAction::OpenConfigDir => {
                    let _ = open_folder_or_file(&shared.paths.config_dir);
                }
                TrayAction::Quit => {
                    shared.quit_requested.store(true, Ordering::Relaxed);
                    shared.request_repaint();
                }
            }
        }

        // 3. Drain Global Hotkey actions
        while let Some(hk) = hotkeys.try_recv() {
            hud_urgent_redraw = true;
            match hk {
                HotkeyAction::ToggleOverlay => {
                    apply_toggle(
                        &shared,
                        &mut tray,
                        &mut timed_run,
                        &mut transient_toast,
                        now_ms,
                    );
                }
                HotkeyAction::TogglePlayersOrgs => {
                    apply_players_orgs_toggle(
                        &shared,
                        &mut tray,
                        &mut pipeline,
                        &mut last_roster_len,
                        &mut transient_toast,
                        now_ms,
                    );
                }
                HotkeyAction::TimedOverlay => apply_timed(&shared, &mut timed_run, now_ms),
                HotkeyAction::InteractiveOverlay => apply_interactive(&shared),
                HotkeyAction::SaveWaypoint => apply_save_waypoint(
                    &shared,
                    &live_pos_fix,
                    &local_body_stab,
                    &breadcrumbs,
                    None,
                    None,
                    WaypointPriority::Normal,
                    false,
                    &mut center_toast,
                    now_ms,
                ),
                HotkeyAction::BroadcastPoi => apply_open_broadcast_poi(&shared),
                HotkeyAction::ShowLocation => apply_showlocation(
                    &shared,
                    &mut transient_toast,
                    &mut center_toast,
                    now_ms,
                ),
                HotkeyAction::RadarZoomIn => apply_step_radar_scale(
                    &shared,
                    &mut tray,
                    &mut cached_breadcrumb_info,
                    &mut transient_toast,
                    -1,
                    false,
                    now_ms,
                ),
                HotkeyAction::RadarZoomOut => apply_step_radar_scale(
                    &shared,
                    &mut tray,
                    &mut cached_breadcrumb_info,
                    &mut transient_toast,
                    1,
                    false,
                    now_ms,
                ),
            }
        }

        // 4. Drain UI CoordinatorCommands
        while let Ok(cmd) = cmd_rx.try_recv() {
            hud_urgent_redraw = true;
            match cmd {
                CoordinatorCommand::SettingsUpdated { reset_capture } => {
                    let s = shared.settings.read().clone();
                    hotkeys.update_bindings(&s);
                    shared.team_sync.update_config(shared.team_config_from_settings());
                    if let Some(t) = tray.as_mut() {
                        t.set_overlay_enabled(!s.overlay_disabled);
                        t.set_players_orgs_enabled(s.players_orgs_enabled);
                        t.set_debug_enabled(s.debug_overlay_enabled);
                        t.set_radar_range_km(s.breadcrumbs_radar_range_km);
                    }
                    if !s.players_orgs_enabled {
                        pipeline.reset_nameplate_tracking();
                        if last_roster_len != 0 {
                            last_roster_len = 0;
                            shared.live_roster.write().clear();
                        }
                    }
                    cached_debug_info = None;
                    cached_breadcrumb_info = None;
                    if reset_capture {
                        capturer.reset();
                        capturer_active = false;
                    }
                }
                CoordinatorCommand::ShowTestOverlay(part) => {
                    test_overlay = Some((part, now_ms + TEST_OVERLAY_DURATION_MS));
                }
                CoordinatorCommand::ReloadExclusions => {
                    pipeline.reload_exclusions();
                }
                CoordinatorCommand::LookupPlayer(handle) => {
                    pipeline.request_lookup(&handle, true, now_ms);
                }
                CoordinatorCommand::ToggleOverlay => {
                    apply_toggle(
                        &shared,
                        &mut tray,
                        &mut timed_run,
                        &mut transient_toast,
                        now_ms,
                    );
                }
                CoordinatorCommand::TogglePlayersOrgs => {
                    apply_players_orgs_toggle(
                        &shared,
                        &mut tray,
                        &mut pipeline,
                        &mut last_roster_len,
                        &mut transient_toast,
                        now_ms,
                    );
                }
                CoordinatorCommand::ToggleDebugOverlay => {
                    apply_debug_toggle(&shared, &mut tray, &mut transient_toast, now_ms);
                }
                CoordinatorCommand::TimedOverlay => {
                    apply_timed(&shared, &mut timed_run, now_ms);
                }
                CoordinatorCommand::OpenInteractive => {
                    apply_interactive(&shared);
                }
                CoordinatorCommand::SaveWaypoint {
                    name,
                    color,
                    priority,
                    broadcast,
                } => {
                    apply_save_waypoint(
                        &shared,
                        &live_pos_fix,
                        &local_body_stab,
                        &breadcrumbs,
                        name,
                        color,
                        priority,
                        broadcast,
                        &mut center_toast,
                        now_ms,
                    );
                }
                CoordinatorCommand::BroadcastExistingPoi(id) => {
                    let callsign = shared.team_config_from_settings().effective_callsign();
                    let wp_opt = shared.waypoints.write().mark_team_shared(&id, &callsign);
                    if let Some(wp) = wp_opt {
                        shared.save_waypoints();
                        match shared.team_sync.broadcast_poi(wp.clone()) {
                            Ok(()) => {
                                let prio_tag = if wp.priority == WaypointPriority::High {
                                    " [HIGH PRIORITY]"
                                } else {
                                    ""
                                };
                                let msg = format!("BROADCAST POI: {}{}", wp.name, prio_tag);
                                center_toast = Some((msg, now_ms + BREADCRUMB_TOAST_DURATION_MS));
                                shared.set_status(
                                    format!("Broadcast POI \"{}\" to team{}.", wp.name, prio_tag),
                                    false,
                                );
                            }
                            Err(err) => {
                                shared.set_status(err, true);
                            }
                        }
                    }
                }
                CoordinatorCommand::DeleteTeamPoi(id) => {
                    shared.team_sync.delete_team_poi(id);
                }
                CoordinatorCommand::WaypointsUpdated => {
                    cached_breadcrumb_info = None;
                }
                CoordinatorCommand::ClearBreadcrumbs => {
                    apply_clear_breadcrumbs(
                        &shared,
                        &mut breadcrumbs,
                        &mut display_info_stab,
                        &mut live_space_pos,
                        &mut cached_breadcrumb_info,
                        &mut uploaded_team_pt_ids,
                        &mut transient_toast,
                        now_ms,
                    );
                }
            }
        }

        if shared.quit_requested.load(Ordering::Relaxed) {
            break;
        }

        // Expire timers
        timed_run.expire(now_ms.round() as i64);
        if let Some((_, until)) = &transient_toast {
            if now_ms >= *until {
                transient_toast = None;
            }
        }
        if let Some((_, until)) = &center_toast {
            if now_ms >= *until {
                center_toast = None;
            }
        }
        if let Some((_, until)) = &test_overlay {
            if now_ms >= *until {
                test_overlay = None;
            }
        }

        // 5. Poll Star Citizen window state & /showlocation clipboard updates
        let game = detector.poll();
        *shared.last_game_window.write() = game.clone();

        let mut settings = shared.settings.read().clone();
        let interactive_open = shared.interactive_open.load(Ordering::Relaxed);

        // 4b. Drain incoming real-time Firebase Team Sync events (teammate trails & POI broadcasts)
        while let Some(ev) = shared.team_sync.try_recv_event() {
            match ev {
                TeamInboundEvent::PoiUpserted {
                    waypoint,
                    is_initial_sync,
                } => {
                    let wp_name = waypoint.name.clone();
                    let wp_author = waypoint
                        .created_by
                        .clone()
                        .unwrap_or_else(|| "Team".to_string());
                    let wp_prio = waypoint.priority;
                    let outcome = shared
                        .waypoints
                        .write()
                        .upsert_team_poi(waypoint, settings.team_auto_pin_high_priority);
                    if outcome != TeamPoiMergeOutcome::Unchanged {
                        shared.save_waypoints();
                        cached_breadcrumb_info = None;
                    }
                    match outcome {
                        TeamPoiMergeOutcome::AutoPinnedHigh => {
                            let msg = format!(
                                "HIGH PRIORITY POI from {}: {}",
                                wp_author.to_ascii_uppercase(),
                                wp_name
                            );
                            center_toast = Some((msg.clone(), now_ms + 7_500.0));
                            shared.set_status(msg, false);
                        }
                        TeamPoiMergeOutcome::Added if !is_initial_sync => {
                            let prio_lbl = if wp_prio == WaypointPriority::High {
                                " [HIGH]"
                            } else {
                                ""
                            };
                            transient_toast = Some((
                                format!("Team POI from {}: {}{}", wp_author, wp_name, prio_lbl),
                                now_ms + BREADCRUMB_TOAST_DURATION_MS,
                            ));
                        }
                        _ => {}
                    }
                }
                TeamInboundEvent::PoiRemoved { poi_id } => {
                    let removed = {
                        let mut store = shared.waypoints.write();
                        let is_team = store
                            .waypoints
                            .iter()
                            .find(|w| w.id == poi_id)
                            .is_some_and(|w| w.team_shared);
                        if is_team {
                            store.remove(&poi_id)
                        } else {
                            false
                        }
                    };
                    if removed {
                        shared.save_waypoints();
                        cached_breadcrumb_info = None;
                    }
                }
                TeamInboundEvent::RoomUpdated => {
                    cached_breadcrumb_info = None;
                    shared.request_repaint();
                }
                TeamInboundEvent::StatusChanged(st) => {
                    *shared.team_status.write() = st;
                    cached_breadcrumb_info = None;
                    shared.request_repaint();
                }
            }
        }

        let (tracked_waypoints, all_waypoints) = if settings.waypoints_enabled {
            let guard = shared.waypoints.read();
            let tracked: Vec<_> = guard.tracked_waypoints().into_iter().cloned().collect();
            let all = guard.waypoints.clone();
            (tracked, all)
        } else {
            (Vec::new(), Vec::new())
        };
        let active_waypoint = tracked_waypoints.first().cloned();
        let track_position = settings.breadcrumbs_enabled || settings.waypoints_enabled;
        let auto_ocr_enabled = (settings.breadcrumbs_enabled
            && settings.breadcrumbs_auto_displayinfo)
            || settings.waypoints_enabled;

        if track_position {
            if let Some(clip_text) = clipboard.poll_text() {
                if let Some(coord) = SpaceCoord::parse_showlocation(&clip_text) {
                    let now_utc = Utc::now();
                    if let Some(prev_root) = live_pos_fix.root {
                        if prev_root.distance_km(&coord) > 5_000.0
                            && live_pos_fix.body.is_some()
                            && now_ms - last_body_seen_ms > 3_000.0
                        {
                            live_pos_fix.body = None;
                            active_body_key = None;
                            body_heading_tracker.reset();
                            local_body_stab.reset();
                        }
                    }
                    live_pos_fix.root = Some(coord);
                    *shared.last_position_fix.write() = live_pos_fix.clone();
                    root_heading_tracker.push(coord, now_ms);

                    if settings.breadcrumbs_enabled {
                        let radius_km = settings.breadcrumbs_visited_radius_km as f64;
                        let fresh_local = if now_ms - last_body_seen_ms <= 15_000.0 {
                            live_pos_fix
                                .body
                                .as_ref()
                                .map(|(disp, _key, c)| (disp.clone(), *c))
                        } else {
                            None
                        };
                        if let RecordOutcome::Recorded { point, proximity } = breadcrumbs
                            .record_with_local(coord, fresh_local, radius_km, None, now_utc)
                        {
                            display_info_stab.note_manual_drop(coord, now_utc);
                            // Keep live_space_pos = None on manual /showlocation so build_overlay_info
                            // evaluates this new point strictly against *earlier* points (never 0.0 km to itself).
                            live_space_pos = None;
                            if settings.breadcrumbs_persist {
                                if let Err(err) = breadcrumbs.save(&shared.paths.breadcrumbs_file())
                                {
                                    tracing::warn!("Failed saving breadcrumbs: {}", err);
                                }
                            }
                            if settings.team_sync_enabled {
                                let prune_ids = record_team_pt_id(&mut uploaded_team_pt_ids, point.id);
                                shared.team_sync.upload_breadcrumb(
                                    point.clone(),
                                    prune_ids,
                                    Some(live_pos_fix.clone()),
                                );
                                last_team_pos_upload = Some((coord, now_ms));
                            }
                            let toast = BreadcrumbTrail::toast_text(&point, &proximity);
                            tracing::info!(
                                "Breadcrumb #{} logged via /showlocation ({:?}, zone={:?}, nearest={:?} km)",
                                point.id,
                                proximity.zone,
                                point.local_zone,
                                proximity.nearest_distance_km
                            );
                            transient_toast = Some((toast, now_ms + BREADCRUMB_TOAST_DURATION_MS));
                            let body_ref = if now_ms - last_body_seen_ms <= 15_000.0 {
                                live_pos_fix.body.as_ref().map(|(_, k, c)| (k.as_str(), *c))
                            } else {
                                None
                            };
                            cached_breadcrumb_info = build_team_breadcrumb_overlay(
                                &breadcrumbs,
                                &shared,
                                &settings,
                                live_space_pos,
                                body_ref,
                                now_utc,
                            );
                            last_breadcrumb_refresh_ms = now_ms;
                            let headline = cached_breadcrumb_info
                                .as_ref()
                                .map(|i| i.headline.clone())
                                .unwrap_or_else(|| format!("Breadcrumb #{}", point.id));
                            *shared.breadcrumb_summary.write() = (breadcrumbs.len(), headline);
                            shared.request_repaint();
                        }
                    } else {
                        shared.request_repaint();
                    }
                }
            }

            if auto_ocr_enabled {
                if let Some(ocr_text) = display_info_ocr.try_recv_text() {
                    let telem = SpaceCoord::parse_display_info_telemetry(&ocr_text);
                    let now_utc = Utc::now();
                    let mut fix_updated = false;

                    // 1. Update planetary/moon rotating local body frame (zero rotation drift!)
                    let saw_any_body_line =
                        telem.body.is_some() || telem.body_ambiguous.is_some();
                    let accepted_body =
                        if let Some((disp_zone, norm_key, raw_body_coord)) = telem.body {
                            local_body_stab.ingest(disp_zone, norm_key, raw_body_coord, now_utc)
                        } else if let Some(raw_amb_coord) = telem.body_ambiguous {
                            local_body_stab.ingest_ambiguous(raw_amb_coord, now_utc)
                        } else {
                            None
                        };

                    if let Some((acc_disp, acc_key, acc_coord)) = accepted_body {
                        if active_body_key.as_deref() != Some(acc_key.as_str()) {
                            active_body_key = Some(acc_key.clone());
                            body_heading_tracker.reset();
                        }
                        body_heading_tracker.push(acc_coord, now_ms);
                        live_pos_fix.body = Some((acc_disp.clone(), acc_key, acc_coord));
                        live_pos_fix.display_zone = Some(acc_disp);
                        last_body_seen_ms = now_ms;
                        fix_updated = true;
                    } else if !saw_any_body_line
                        && telem.root.is_some()
                        && live_pos_fix.body.is_some()
                        && now_ms - last_body_seen_ms > 45_000.0
                    {
                        // We left the planetary container into deep space (confirmed >45s without body line)
                        live_pos_fix.body = None;
                        active_body_key = None;
                        body_heading_tracker.reset();
                        local_body_stab.reset();
                        fix_updated = true;
                    }

                    // 2. Update solar-system Root frame (used for deep space, belts & breadcrumbs)
                    if let Some((raw_coord, dual_confirmed)) = telem.root {
                        if let Some(accepted) =
                            display_info_stab.ingest(raw_coord, dual_confirmed, now_utc)
                        {
                            // If we actually Quantum-Jumped (> 5,000 km in Root Pos), clear stale planetary lock
                            if let Some(prev_root) = live_pos_fix.root {
                                if prev_root.distance_km(&accepted) > 5_000.0
                                    && live_pos_fix.body.is_some()
                                    && now_ms - last_body_seen_ms > 3_000.0
                                {
                                    live_pos_fix.body = None;
                                    active_body_key = None;
                                    body_heading_tracker.reset();
                                    local_body_stab.reset();
                                }
                            }
                            live_space_pos = Some(accepted);
                            live_pos_fix.root = Some(accepted);
                            if live_pos_fix.body.is_none() {
                                if let Some(dz) = telem.display_zone {
                                    live_pos_fix.display_zone = Some(dz);
                                }
                            }
                            root_heading_tracker.push(accepted, now_ms);
                            fix_updated = true;
                        } else if settings.breadcrumbs_enabled && !fix_updated {
                            // First unconfirmed read — waiting for 2nd consistent frame
                            let status = "Acquiring r_DisplayInfo lock (1/2)…".to_string();
                            *shared.breadcrumb_summary.write() = (breadcrumbs.len(), status);
                            shared.request_repaint();
                        }
                    } else if !fix_updated && now_ms - last_ocr_diag_log_ms >= 30_000.0 {
                        last_ocr_diag_log_ms = now_ms;
                        let sample = sanitize_ascii(&ocr_text.replace('\n', " | "), 120);
                        tracing::info!(
                            "r_DisplayInfo OCR sample (no Root/Body Pos matched): {}",
                            sample
                        );
                    }

                    // 3. Drop auto-breadcrumbs & refresh Breadcrumb Cloud in the active reference frame
                    //    (zero-drift planetary local body frame on planets/moons; Root Pos in deep space)
                    if fix_updated && settings.breadcrumbs_enabled {
                        let radius_km = settings.breadcrumbs_visited_radius_km as f64;
                        let interval_s = settings.breadcrumbs_auto_interval_secs as i64;
                        if settings.breadcrumbs_auto_displayinfo {
                            let drop_outcome =
                                if let Some((ref disp, ref key, body_c)) = live_pos_fix.body {
                                    if local_body_stab
                                        .should_auto_drop(key, body_c, interval_s, now_utc)
                                    {
                                        let root_c = live_pos_fix.root.unwrap_or(body_c);
                                        Some(breadcrumbs.record_with_local(
                                            root_c,
                                            Some((disp.clone(), body_c)),
                                            radius_km,
                                            None,
                                            now_utc,
                                        ))
                                    } else {
                                        None
                                    }
                                } else if let Some(root_c) = live_pos_fix.root {
                                    if display_info_stab
                                        .should_auto_drop(root_c, interval_s, now_utc)
                                    {
                                        Some(breadcrumbs.record_with_local(
                                            root_c, None, radius_km, None, now_utc,
                                        ))
                                    } else {
                                        None
                                    }
                                } else {
                                    None
                                };

                            if let Some(RecordOutcome::Recorded { point, proximity }) = drop_outcome
                            {
                                if settings.breadcrumbs_persist {
                                    if let Err(err) =
                                        breadcrumbs.save(&shared.paths.breadcrumbs_file())
                                    {
                                        tracing::warn!("Failed saving breadcrumbs: {}", err);
                                    }
                                }
                                if settings.team_sync_enabled {
                                    let prune_ids =
                                        record_team_pt_id(&mut uploaded_team_pt_ids, point.id);
                                    shared.team_sync.upload_breadcrumb(
                                        point.clone(),
                                        prune_ids,
                                        Some(live_pos_fix.clone()),
                                    );
                                    if let Some(c) = live_pos_fix
                                        .body
                                        .as_ref()
                                        .map(|(_, _, c)| *c)
                                        .or(live_pos_fix.root)
                                    {
                                        last_team_pos_upload = Some((c, now_ms));
                                    }
                                }
                                tracing::info!(
                                    "Auto breadcrumb #{} from r_DisplayInfo ({:?}, zone={:?}, nearest={:?} km)",
                                    point.id,
                                    proximity.zone,
                                    point.local_zone,
                                    proximity.nearest_distance_km
                                );
                                if proximity.zone != ProximityZone::Clear {
                                    let toast = BreadcrumbTrail::toast_text(&point, &proximity);
                                    transient_toast =
                                        Some((toast, now_ms + BREADCRUMB_TOAST_DURATION_MS));
                                }
                            }
                        }

                        let body_ref = live_pos_fix.body.as_ref().map(|(_, k, c)| (k.as_str(), *c));
                        cached_breadcrumb_info = build_team_breadcrumb_overlay(
                            &breadcrumbs,
                            &shared,
                            &settings,
                            live_space_pos,
                            body_ref,
                            now_utc,
                        );
                        last_breadcrumb_refresh_ms = now_ms;
                        let headline = cached_breadcrumb_info
                            .as_ref()
                            .map(|i| i.headline.clone())
                            .unwrap_or_else(|| "Live r_DisplayInfo tracking".to_string());
                        *shared.breadcrumb_summary.write() = (breadcrumbs.len(), headline);
                    }

                    if fix_updated {
                        // Throttled live ship position heartbeat to Firebase (only if moved >= 250 m & >= 10 s)
                        if settings.team_sync_enabled {
                            if let Some(cur_c) = live_pos_fix
                                .body
                                .as_ref()
                                .map(|(_, _, c)| *c)
                                .or(live_pos_fix.root)
                            {
                                let due = match last_team_pos_upload {
                                    None => true,
                                    Some((prev_c, prev_ms)) => {
                                        now_ms - prev_ms >= 10_000.0
                                            && cur_c.distance_m(&prev_c) >= 250.0
                                    }
                                };
                                if due {
                                    shared.team_sync.update_live_pos(live_pos_fix.clone());
                                    last_team_pos_upload = Some((cur_c, now_ms));
                                }
                            }
                        }
                        *shared.last_position_fix.write() = live_pos_fix.clone();
                        shared.request_repaint();
                    }
                }
            }
        }

        // Retry creating overlay window lazily if display server wasn't ready earlier
        if overlay.is_none() && (game.present || test_overlay.is_some()) {
            if let Ok(o) = create_overlay_window() {
                overlay = Some(o);
            }
        }

        // Hide click-through overlay while interactive viewport is open on top
        if interactive_open {
            if overlay_currently_shown {
                if let Some(o) = overlay.as_mut() {
                    o.hide();
                }
                overlay_currently_shown = false;
                last_drawn_model = None;
            }
            thread::sleep(Duration::from_millis(50));
            continue;
        }

        // 6. Test Overlay Preview Mode (works on desktop even if Star Citizen is closed!)
        if let Some((part, until_ms)) = test_overlay {
            let target_bounds = if game.present && !game.bounds.is_empty() {
                game.bounds
            } else if !game.monitor_bounds.is_empty() {
                game.monitor_bounds
            } else {
                IntRect::new(0, 0, 1920, 1080)
            };

            let boundary = TrackingBoundary::from_settings(&settings);
            let mut model = {
                let social_guard = shared.social.read();
                TestOverlayBuilder::build(
                    &social_guard,
                    target_bounds.width as f64,
                    target_bounds.height as f64,
                    Some(boundary),
                    part,
                    Some(&settings),
                )
            };
            let secs_left = (((until_ms - now_ms) / 1000.0).ceil() as i32).max(1);
            model.toast = Some(format!("Test Preview ({}s)", secs_left));
            if let Some(dbg) = model.debug_info.as_mut() {
                let step = (now_ms / 250.0) as u64;
                dbg.heartbeat_phase = (step % 4) as u8;
                dbg.headline = format!("PREVIEW - SCANNING (IDLE)  #{:04}", step % 10_000);
            }
            if let Some(wp) = model.waypoint_info.as_mut() {
                let elapsed_s =
                    ((TEST_OVERLAY_DURATION_MS - (until_ms - now_ms)) / 1000.0).max(0.0);
                let dist_m = (10_000.0 - elapsed_s * 180.0).max(120.0);
                let sweep_deg = -32.0 * (elapsed_s * 0.45).cos();
                wp.distance_m = dist_m;
                wp.distance_text = iris_core::waypoints::format_distance_m(dist_m);
                wp.rel_yaw_rad = Some(sweep_deg.to_radians());
                let abs_deg = sweep_deg.abs().round() as i32;
                wp.steering_text = if abs_deg <= 10 {
                    "ON COURSE".to_string()
                } else if sweep_deg < 0.0 {
                    format!("RIGHT {}°", abs_deg)
                } else {
                    format!("LEFT {}°", abs_deg)
                };
                wp.subline = format!(
                    "{}  |  UP +420 m  |  ETA 0:{:02}",
                    wp.steering_text,
                    ((dist_m / 180.0).round() as u64).min(59)
                );
            }

            if let Some(o) = overlay.as_mut() {
                let vis_cap = settings.overlay_shown_in_capture();
                let unchanged = overlay_currently_shown
                    && last_drawn_bounds == target_bounds
                    && last_drawn_vis_cap == vis_cap
                    && last_drawn_model.as_ref() == Some(&model);
                if !unchanged {
                    let bgra = painter.paint_slice(
                        &model,
                        &settings,
                        target_bounds.width as u32,
                        target_bounds.height as u32,
                    );
                    if o.present(target_bounds, bgra, vis_cap).is_ok() {
                        overlay_currently_shown = true;
                        last_drawn_bounds = target_bounds;
                        last_drawn_vis_cap = vis_cap;
                        last_drawn_model = Some(model);
                    }
                }
            }
            if now_ms - last_diag_publish_ms >= 250.0 {
                last_diag_publish_ms = now_ms;
                publish_diagnostics(
                    &shared,
                    coordinator_ticks,
                    loop_hz,
                    capture_fps,
                    frames_captured,
                    capture_timeouts,
                    capture_errors,
                    &last_capture_error,
                    last_blank_picture,
                    &last_stats,
                    &settings,
                    overlay_currently_shown,
                    "Test Preview Active",
                    now_ms,
                );
            }
            thread::sleep(Duration::from_millis(25));
            continue;
        }

        // 7. Evaluate Star Citizen window readiness & borderless notice
        let win_state = GameWindowRules::decide(game.focused && !game.minimized, game.window_mode);
        if borderless_tracker.should_show(
            win_state,
            settings.overlay_disabled,
            shared.settings_open.load(Ordering::Relaxed) || interactive_open,
            game.window_mode,
        ) {
            borderless_tracker.mark_shown();
            borderless_until_ms = now_ms + BORDERLESS_TOAST_DURATION_MS;
        }

        let show_borderless_note = now_ms < borderless_until_ms && game.focused && !game.minimized;
        let effective_overlay_active = !settings.overlay_disabled || timed_run.is_active;
        let show_toggle_toast = (transient_toast.is_some() || center_toast.is_some())
            && game.focused
            && !game.minimized;
        let show_debug_hud = settings.debug_overlay_enabled
            && effective_overlay_active
            && game.focused
            && !game.minimized;

        if win_state != GameWindowState::Ready && !show_borderless_note && !show_debug_hud {
            if !game.present {
                pipeline.reset_tracking();
                if capturer_active {
                    capturer.reset();
                    capturer_active = false;
                }
                capture_fps = 0.0;
                last_blank_picture = false;
            }
            if overlay_currently_shown {
                if let Some(o) = overlay.as_mut() {
                    o.hide();
                }
                overlay_currently_shown = false;
                last_drawn_model = None;
            }
            if now_ms - last_diag_publish_ms >= 250.0 {
                last_diag_publish_ms = now_ms;
                let idle_status = if !game.present {
                    "Waiting for Star Citizen"
                } else if game.minimized {
                    "Paused (Star Citizen Minimized)"
                } else if win_state == GameWindowState::NotBorderless {
                    "Star Citizen Not Borderless"
                } else {
                    "Paused (Star Citizen Unfocused)"
                };
                publish_diagnostics(
                    &shared,
                    coordinator_ticks,
                    loop_hz,
                    capture_fps,
                    frames_captured,
                    capture_timeouts,
                    capture_errors,
                    &last_capture_error,
                    last_blank_picture,
                    &last_stats,
                    &settings,
                    overlay_currently_shown,
                    idle_status,
                    now_ms,
                );
            }
            thread::sleep(Duration::from_millis(120));
            continue;
        }

        if !effective_overlay_active && !show_toggle_toast && !show_borderless_note {
            if overlay_currently_shown {
                if let Some(o) = overlay.as_mut() {
                    o.hide();
                }
                overlay_currently_shown = false;
                last_drawn_model = None;
            }
            if now_ms - last_diag_publish_ms >= 250.0 {
                last_diag_publish_ms = now_ms;
                publish_diagnostics(
                    &shared,
                    coordinator_ticks,
                    loop_hz,
                    0.0,
                    frames_captured,
                    capture_timeouts,
                    capture_errors,
                    &last_capture_error,
                    last_blank_picture,
                    &last_stats,
                    &settings,
                    overlay_currently_shown,
                    "Overlay Disabled",
                    now_ms,
                );
            }
            thread::sleep(Duration::from_millis(80));
            continue;
        }

        let target_bounds = game.bounds;
        if target_bounds.width < 64 || target_bounds.height < 64 {
            thread::sleep(Duration::from_millis(100));
            continue;
        }

        // 8. Capture & Process Live Frame (or render toast/debug model if disabled / not borderless)
        let mut model_to_draw = OverlayModel {
            window_width: target_bounds.width,
            window_height: target_bounds.height,
            ..Default::default()
        };

        let need_nameplate_scan = settings.players_orgs_enabled;
        let need_mining_scan = !settings.mining_disabled;
        let need_frame_capture = need_nameplate_scan || need_mining_scan || auto_ocr_enabled;
        let ocr_interval_ms = if active_waypoint.is_some() {
            150.0
        } else if local_body_stab.has_pending() {
            250.0
        } else {
            1_500.0
        };
        let capture_due_this_tick = !hud_urgent_redraw
            && now_ms >= next_capture_ms
            && (need_nameplate_scan
                || need_mining_scan
                || (auto_ocr_enabled && now_ms - last_display_info_submit_ms >= ocr_interval_ms));

        if win_state == GameWindowState::Ready && effective_overlay_active {
            if !need_frame_capture {
                if capturer_active {
                    capturer.reset();
                    capturer_active = false;
                }
                {
                    let social_guard = shared.social.read();
                    pipeline.drain_lookups(&social_guard);
                }
                if last_roster_len != 0 {
                    last_roster_len = 0;
                    shared.live_roster.write().clear();
                }
                last_stats = PipelineStats::default();
                last_blank_picture = false;
                capture_fps = 0.0;
            } else if capture_due_this_tick {
                capturer_active = true;
                match capturer.capture_frame(&game, &mut settings, now_ms) {
                    Ok((maybe_frame, mutated_settings)) => {
                        if mutated_settings {
                            shared.settings.write().linux_portal_restore_token =
                                settings.linux_portal_restore_token.clone();
                            shared.save_settings(false);
                        }
                        if let Some(frame) = maybe_frame {
                            frames_captured = frames_captured.wrapping_add(1);
                            captures_in_window += 1;
                            last_capture_ms = now_ms;
                            let snap = {
                                let social_guard = shared.social.read();
                                pipeline.process_frame(&frame, &settings, &social_guard)
                            };
                            if auto_ocr_enabled
                                && !snap.blank_picture
                                && now_ms - last_display_info_submit_ms >= ocr_interval_ms
                            {
                                last_display_info_submit_ms = now_ms;
                                let fw = frame.bgr.width;
                                let fh = frame.bgr.height;
                                if fw >= 320 && fh >= 200 {
                                    // Top 26% x right 45% captures full r_DisplayInfo 2/3 stack including
                                    // long `Zone: OOC_Stanton_1_Hurston Pos: ...` lines without left/bottom
                                    // clipping, while staying <= 3600px at full 3x OCR upscale on 1080p & 1440p.
                                    let cw = ((fw as f64) * 0.45).round() as usize;
                                    let ch = ((fh as f64) * 0.26).round() as usize;
                                    let x0 = fw.saturating_sub(cw);
                                    let mut crop = Vec::with_capacity(cw * ch * 3);
                                    for y in 0..ch {
                                        let row_start = (y * fw + x0) * 3;
                                        let row_end = row_start + cw * 3;
                                        if row_end <= frame.bgr.data.len() {
                                            crop.extend_from_slice(
                                                &frame.bgr.data[row_start..row_end],
                                            );
                                        }
                                    }
                                    if crop.len() == cw * ch * 3 {
                                        display_info_ocr.submit_top_right_bgr(crop, cw, ch);
                                    }
                                }
                            }
                            capturer.recycle_frame(frame);
                            if !snap.roster.is_empty() || last_roster_len != 0 {
                                last_roster_len = snap.roster.len();
                                *shared.live_roster.write() = snap.roster;
                            }
                            last_stats = snap.stats;
                            last_blank_picture = snap.blank_picture;
                            model_to_draw = snap.model;
                        } else {
                            capture_timeouts = capture_timeouts.wrapping_add(1);
                            if let Some(prev) = &last_drawn_model {
                                // Frame timeout / cursor-only update: keep still-enabled HUD markers steady
                                if settings.players_orgs_enabled {
                                    model_to_draw.brackets = prev.brackets.clone();
                                    model_to_draw.panel_entries = prev.panel_entries.clone();
                                }
                                if !settings.mining_disabled {
                                    model_to_draw.mining_labels = prev.mining_labels.clone();
                                }
                                model_to_draw.note = prev.note.clone();
                            }
                        }
                    }
                    Err(err) => {
                        tracing::debug!("Frame capture transient error: {}", err);
                        capture_errors = capture_errors.wrapping_add(1);
                        last_capture_error = Some((sanitize_ascii(&err.to_string(), 42), now_ms));
                        capturer.reset();
                        capturer_active = false;
                    }
                }
            } else {
                // Skip blocking GPU capture on urgent HUD redraws or between capture intervals
                let social_guard = shared.social.read();
                pipeline.drain_lookups(&social_guard);
                if let Some(prev) = &last_drawn_model {
                    if settings.players_orgs_enabled {
                        model_to_draw.brackets = prev.brackets.clone();
                        model_to_draw.panel_entries = prev.panel_entries.clone();
                    }
                    if !settings.mining_disabled {
                        model_to_draw.mining_labels = prev.mining_labels.clone();
                    }
                    model_to_draw.note = prev.note.clone();
                }
            }
        }

        if show_borderless_note {
            model_to_draw.note = Some(BorderlessNoticeTracker::TEXT.to_string());
        }
        if timed_run.is_active {
            let secs = timed_run.seconds_left(now_ms.round() as i64);
            if secs > 0 {
                model_to_draw.toast = Some(TimedOverlayRun::countdown_text(secs));
            }
        } else if let Some((ref msg, _)) = transient_toast {
            model_to_draw.toast = Some(msg.clone());
        }
        if let Some((ref msg, _)) = center_toast {
            model_to_draw.center_toast = Some(msg.clone());
        }

        let active_status = compute_active_status_text(
            win_state,
            &settings,
            need_frame_capture,
            &last_capture_error,
            last_capture_ms,
            last_blank_picture,
            &model_to_draw,
            now_ms,
        );

        if show_debug_hud {
            let refresh_interval = if settings.debug_show_candidates {
                125.0
            } else {
                250.0
            };
            if cached_debug_info.is_none() || now_ms - last_debug_refresh_ms >= refresh_interval {
                heartbeat_step = heartbeat_step.wrapping_add(1);
                last_debug_refresh_ms = now_ms;
                cached_debug_info = Some(build_debug_overlay_info(
                    win_state,
                    &settings,
                    need_frame_capture,
                    target_bounds,
                    loop_hz,
                    capture_fps,
                    frames_captured,
                    capture_errors,
                    &last_capture_error,
                    last_capture_ms,
                    last_blank_picture,
                    &last_stats,
                    &model_to_draw,
                    heartbeat_step,
                    now_ms,
                ));
            }
            model_to_draw.debug_info = cached_debug_info.clone();
        } else {
            cached_debug_info = None;
            model_to_draw.debug_info = None;
        }

        if effective_overlay_active && settings.breadcrumbs_enabled {
            if cached_breadcrumb_info.is_none() || now_ms - last_breadcrumb_refresh_ms >= 2_500.0 {
                last_breadcrumb_refresh_ms = now_ms;
                let body_ref = live_pos_fix.body.as_ref().map(|(_, k, c)| (k.as_str(), *c));
                let radar_range_km = settings.effective_breadcrumb_radar_km();
                cached_breadcrumb_info = build_team_breadcrumb_overlay(
                    &breadcrumbs,
                    &shared,
                    &settings,
                    live_space_pos,
                    body_ref,
                    Utc::now(),
                )
                .or_else(|| {
                    let team_badge = if settings.team_sync_enabled {
                        let cnt = shared.team_sync.snapshot().members.len();
                        if cnt > 0 {
                            Some(format!("TEAM {}", cnt))
                        } else {
                            None
                        }
                    } else {
                        None
                    };
                    Some(BreadcrumbOverlayInfo {
                        zone: ProximityZone::Clear,
                        headline: if settings.breadcrumbs_auto_displayinfo {
                            "WAITING FOR r_DisplayInfo / /showlocation".to_string()
                        } else {
                            "READY - Type /showlocation in chat".to_string()
                        },
                        subline: format!(
                            "0 pts  |  Cloud {} km",
                            settings.breadcrumbs_visited_radius_km
                        ),
                        visited_radius_km: settings.breadcrumbs_visited_radius_km as f64,
                        radar_range_km,
                        heading_rad: None,
                        show_screen_cloud: false,
                        points: Vec::new(),
                        team_trails: Vec::new(),
                        active_waypoint: None,
                        waypoint_pins: Vec::new(),
                        team_badge,
                        visited_by: None,
                    })
                });
            }
            let mut bc_model = cached_breadcrumb_info.clone();
            if let Some(bc) = bc_model.as_mut() {
                bc.waypoint_pins.clear();
                bc.active_waypoint = None;
                for wp in &all_waypoints {
                    let is_tracked = tracked_waypoints.iter().any(|t| t.id == wp.id);
                    if let Some((dx_km, dy_km)) = project_waypoint_to_radar(wp, &live_pos_fix) {
                        let pin = BreadcrumbWaypointPin {
                            name: wp.name.clone(),
                            dx_km,
                            dy_km,
                            color: wp.color,
                            priority: wp.priority,
                            is_active: is_tracked,
                            created_by: wp.created_by.clone(),
                        };
                        if active_waypoint.as_ref().is_some_and(|a| a.id == wp.id) {
                            bc.active_waypoint = Some(pin.clone());
                        }
                        bc.waypoint_pins.push(pin);
                    }
                }
            }
            model_to_draw.breadcrumb_info = bc_model;
        } else {
            model_to_draw.breadcrumb_info = None;
        }

        if effective_overlay_active && settings.waypoints_enabled && !tracked_waypoints.is_empty() {
            let mut infos = tracked_waypoints.iter().map(|wp| {
                WaypointGuidance::build_overlay_info_dual(
                    wp,
                    &live_pos_fix,
                    &root_heading_tracker,
                    &body_heading_tracker,
                    settings.waypoints_show_ring_marker,
                    now_ms,
                )
            });
            model_to_draw.waypoint_info = infos.next();
            model_to_draw.extra_waypoints = infos.collect();
        } else {
            model_to_draw.waypoint_info = None;
            model_to_draw.extra_waypoints.clear();
        }

        if model_to_draw.is_empty() {
            if overlay_currently_shown {
                if let Some(o) = overlay.as_mut() {
                    o.hide();
                }
                overlay_currently_shown = false;
                last_drawn_model = None;
            }
        } else if let Some(o) = overlay.as_mut() {
            let vis_cap = settings.overlay_shown_in_capture();
            let unchanged = overlay_currently_shown
                && last_drawn_bounds == target_bounds
                && last_drawn_vis_cap == vis_cap
                && last_drawn_model.as_ref() == Some(&model_to_draw);
            if !unchanged {
                let bgra = painter.paint_slice(
                    &model_to_draw,
                    &settings,
                    target_bounds.width as u32,
                    target_bounds.height as u32,
                );
                if o.present(target_bounds, bgra, vis_cap).is_ok() {
                    overlay_currently_shown = true;
                    last_drawn_bounds = target_bounds;
                    last_drawn_vis_cap = vis_cap;
                    last_drawn_model = Some(model_to_draw);
                }
            }
        }

        if now_ms - last_diag_publish_ms >= 250.0 {
            last_diag_publish_ms = now_ms;
            publish_diagnostics(
                &shared,
                coordinator_ticks,
                loop_hz,
                capture_fps,
                frames_captured,
                capture_timeouts,
                capture_errors,
                &last_capture_error,
                last_blank_picture,
                &last_stats,
                &settings,
                overlay_currently_shown,
                &active_status,
                now_ms,
            );
        }

        // 9. Frame rate pacing — gate GPU capture at `target_fps` while keeping hotkey polling <= 16 ms
        let target_fps = if settings.players_orgs_enabled {
            if settings.nameplate_tracking_fps > AppSettings::TRACKING_FPS_HIGHEST {
                120.0
            } else {
                settings
                    .nameplate_tracking_fps
                    .max(AppSettings::TRACKING_FPS_MIN) as f64
            }
        } else if !settings.mining_disabled {
            // Mining HUD scanner runs at lock_hz (12 Hz); 15 Hz keeps mining & 150 ms waypoint OCR responsive
            15.0
        } else if auto_ocr_enabled && active_waypoint.is_some() {
            20.0
        } else {
            10.0
        };
        let capture_budget_ms = 1000.0 / target_fps;
        if capture_due_this_tick {
            next_capture_ms = now_ms + capture_budget_ms;
        }
        let poll_budget = Duration::from_secs_f64((1.0 / target_fps).min(0.016));
        let elapsed = tick_start.elapsed();
        if elapsed < poll_budget {
            thread::sleep(poll_budget - elapsed);
        }
    }

    if let Some(mut o) = overlay {
        o.hide();
    }
}

fn sanitize_ascii(raw: &str, max_chars: usize) -> String {
    let mut out = String::with_capacity(raw.len().min(max_chars));
    for c in raw.chars() {
        if out.chars().count() >= max_chars {
            break;
        }
        if (' '..='~').contains(&c) {
            out.push(c);
        } else if c.is_whitespace() {
            out.push(' ');
        }
    }
    out.trim().to_string()
}

fn capture_backend_short_name(method: CaptureMethod) -> &'static str {
    match method {
        CaptureMethod::DesktopDuplication => {
            if cfg!(target_os = "linux") {
                "PipeWire/X11"
            } else {
                "DXGI"
            }
        }
        CaptureMethod::WindowCapture => {
            if cfg!(target_os = "linux") {
                "XDG Portal"
            } else {
                "WGC"
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn compute_active_status_text(
    win_state: GameWindowState,
    settings: &AppSettings,
    need_frame_capture: bool,
    last_capture_error: &Option<(String, f64)>,
    last_capture_ms: f64,
    last_blank_picture: bool,
    model_to_draw: &OverlayModel,
    now_ms: f64,
) -> String {
    if win_state == GameWindowState::NotBorderless {
        return "Not Borderless (Windowed/Fullscreen)".to_string();
    }
    if !settings.players_orgs_enabled {
        if !need_frame_capture {
            return "Players & Orgs Off (CPU Saver)".to_string();
        }
        if !model_to_draw.mining_labels.is_empty() {
            return format!(
                "Players/Orgs Off • Mining ({} active)",
                model_to_draw.mining_labels.len()
            );
        }
        if !settings.mining_disabled {
            return "Players/Orgs Off (Mining Active)".to_string();
        }
        return "Players/Orgs Off (Position OCR Only)".to_string();
    }
    if let Some((_, err_ms)) = last_capture_error {
        if now_ms - *err_ms < 3_000.0 && last_capture_ms < *err_ms {
            return "Capture Error".to_string();
        }
    }
    if last_blank_picture {
        return "Blank Black Frame".to_string();
    }
    if now_ms - last_capture_ms > 1_200.0 {
        return "Scanning (Static Screen / Idle)".to_string();
    }
    let active_targets = model_to_draw.brackets.len() + model_to_draw.mining_labels.len();
    if active_targets > 0 {
        format!("Tracking ({} active)", active_targets)
    } else {
        "Scanning (Idle - 0 targets)".to_string()
    }
}

#[allow(clippy::too_many_arguments)]
fn build_debug_overlay_info(
    win_state: GameWindowState,
    settings: &AppSettings,
    need_frame_capture: bool,
    target_bounds: IntRect,
    loop_hz: f64,
    capture_fps: f64,
    frames_captured: u64,
    capture_errors: u64,
    last_capture_error: &Option<(String, f64)>,
    last_capture_ms: f64,
    last_blank_picture: bool,
    stats: &PipelineStats,
    model_to_draw: &OverlayModel,
    heartbeat_step: u64,
    now_ms: f64,
) -> DebugOverlayInfo {
    let recent_err = last_capture_error
        .as_ref()
        .filter(|(_, err_ms)| now_ms - *err_ms < 3_000.0 && last_capture_ms < *err_ms);

    let (level, status_tag) = if win_state == GameWindowState::NotBorderless {
        (
            DebugStatusLevel::Warning,
            "WARN - NOT BORDERLESS".to_string(),
        )
    } else if !settings.players_orgs_enabled {
        if !need_frame_capture {
            (
                DebugStatusLevel::Idle,
                "CPU SAVER - PLAYERS/ORGS OFF".to_string(),
            )
        } else if !model_to_draw.mining_labels.is_empty() {
            (
                DebugStatusLevel::Active,
                format!(
                    "MINING ONLY - LOCKED ({} ACTIVE)",
                    model_to_draw.mining_labels.len()
                ),
            )
        } else if !settings.mining_disabled {
            (
                DebugStatusLevel::Active,
                "CPU SAVER - MINING ONLY".to_string(),
            )
        } else {
            (
                DebugStatusLevel::Idle,
                "CPU SAVER - NAV OCR ONLY".to_string(),
            )
        }
    } else if recent_err.is_some() {
        (DebugStatusLevel::Error, "ERR - CAPTURE FAILED".to_string())
    } else if last_blank_picture {
        (
            DebugStatusLevel::Warning,
            "WARN - BLANK BLACK FRAME".to_string(),
        )
    } else if now_ms - last_capture_ms > 1_200.0 {
        (
            DebugStatusLevel::Idle,
            "LIVE - STATIC SCREEN (IDLE)".to_string(),
        )
    } else {
        let active_targets = model_to_draw.brackets.len() + model_to_draw.mining_labels.len();
        if active_targets > 0 {
            (
                DebugStatusLevel::Active,
                format!("LIVE - TRACKING ({} ACTIVE)", active_targets),
            )
        } else {
            (
                DebugStatusLevel::Active,
                "LIVE - SCANNING (0 TARGETS)".to_string(),
            )
        }
    };

    let headline = format!("{}  #{:04}", status_tag, heartbeat_step % 10_000);
    let backend = capture_backend_short_name(settings.capture_method);

    let line1 = format!(
        "Loop: {:.0} Hz  |  Cap: {:.0} FPS ({} {}x{})  |  Scan: {:.1} ms",
        loop_hz, capture_fps, backend, target_bounds.width, target_bounds.height, stats.process_ms
    );

    let line2 = if settings.players_orgs_enabled {
        format!(
            "Plates: {} box, {} pair, {} OCR  |  Tracks: {} conf, {} tent  |  RSI: {}",
            stats.candidate_boxes,
            stats.candidate_pairs,
            stats.ocr_reads,
            stats.confirmed_tracks,
            stats.tentative_tracks,
            stats.in_flight_lookups
        )
    } else {
        format!(
            "Players/Orgs: OFF (CPU Saver)  |  Capture: {}  |  RSI: {}",
            if need_frame_capture {
                "Throttled"
            } else {
                "Paused"
            },
            stats.in_flight_lookups
        )
    };

    let mining_txt = if settings.mining_disabled {
        "Off".to_string()
    } else if let Some(lbl) = &stats.mining_locked {
        format!("Locked ({})", sanitize_ascii(lbl, 18))
    } else {
        "Searching".to_string()
    };

    let ocr_txt = match &stats.last_read_sample {
        Some((sample, verdict, seen_ms)) if now_ms - *seen_ms < 20_000.0 => {
            let age_s = ((now_ms - *seen_ms) / 1000.0).max(0.0);
            format!(
                "\"{}\" ({}, {:.0}s)",
                sanitize_ascii(sample, 18),
                verdict,
                age_s
            )
        }
        _ => "none".to_string(),
    };

    let line3 = if win_state == GameWindowState::NotBorderless {
        "Set Options > Graphics > Window Mode = Borderless in Star Citizen".to_string()
    } else if let Some((err_txt, err_ms)) = last_capture_error {
        if now_ms - *err_ms < 8_000.0 {
            format!(
                "Cap Err: {}  |  Frames: {} ({} err)",
                err_txt, frames_captured, capture_errors
            )
        } else {
            format!(
                "Mining: {}  |  Last OCR: {}  |  Frames: {}",
                mining_txt, ocr_txt, frames_captured
            )
        }
    } else {
        format!(
            "Mining: {}  |  Last OCR: {}  |  Frames: {}",
            mining_txt, ocr_txt, frames_captured
        )
    };

    let (candidate_boxes, scan_boundary) =
        if settings.players_orgs_enabled
            && settings.debug_show_candidates
            && win_state == GameWindowState::Ready
        {
            let boundary = TrackingBoundary::from_settings(settings);
            (
                stats.debug_boxes.clone(),
                Some(boundary.to_pixels(target_bounds.width as f64, target_bounds.height as f64)),
            )
        } else {
            (Vec::new(), None)
        };

    DebugOverlayInfo {
        level,
        headline,
        lines: vec![line1, line2, line3],
        heartbeat_phase: (heartbeat_step % 4) as u8,
        candidate_boxes,
        scan_boundary,
    }
}

#[allow(clippy::too_many_arguments)]
fn publish_diagnostics(
    shared: &Arc<AppSharedState>,
    coordinator_ticks: u64,
    loop_hz: f64,
    capture_fps: f64,
    frames_captured: u64,
    capture_timeouts: u64,
    capture_errors: u64,
    last_capture_error: &Option<(String, f64)>,
    blank_frame: bool,
    stats: &PipelineStats,
    settings: &AppSettings,
    overlay_visible: bool,
    active_status: &str,
    now_ms: f64,
) {
    let mining_status = if settings.mining_disabled {
        "Disabled".to_string()
    } else if let Some(lbl) = &stats.mining_locked {
        format!("Locked: {}", lbl)
    } else {
        "Searching".to_string()
    };

    let last_ocr_sample = stats
        .last_read_sample
        .as_ref()
        .map(|(txt, verdict, seen_ms)| {
            let age_s = ((now_ms - *seen_ms) / 1000.0).max(0.0);
            format!("\"{}\" ({}, {:.0}s ago)", txt, verdict, age_s)
        });

    let snap = LiveDiagnosticsSnapshot {
        coordinator_ticks,
        loop_hz,
        capture_fps,
        last_scan_ms: stats.process_ms,
        frames_captured,
        capture_timeouts,
        capture_errors,
        last_capture_error: last_capture_error.as_ref().map(|(e, _)| e.clone()),
        blank_frame,
        candidate_boxes: stats.candidate_boxes,
        candidate_pairs: stats.candidate_pairs,
        ocr_reads: stats.ocr_reads,
        confirmed_tracks: stats.confirmed_tracks,
        tentative_tracks: stats.tentative_tracks,
        in_flight_lookups: stats.in_flight_lookups,
        mining_status,
        last_ocr_sample,
        overlay_visible,
        active_status: active_status.to_string(),
    };
    *shared.live_diagnostics.write() = snap;
}

fn record_team_pt_id(queue: &mut std::collections::VecDeque<u64>, new_id: u64) -> Vec<u64> {
    queue.push_back(new_id);
    let mut prune = Vec::new();
    while queue.len() > MAX_TEAM_POINTS_PER_MEMBER {
        if let Some(old) = queue.pop_front() {
            prune.push(old);
        }
    }
    prune
}

fn build_team_breadcrumb_overlay(
    breadcrumbs: &BreadcrumbTrail,
    shared: &Arc<AppSharedState>,
    settings: &AppSettings,
    live_root: Option<SpaceCoord>,
    live_body: Option<(&str, SpaceCoord)>,
    now: chrono::DateTime<Utc>,
) -> Option<BreadcrumbOverlayInfo> {
    let radius_km = settings.breadcrumbs_visited_radius_km as f64;
    let radar_range_km = settings.effective_breadcrumb_radar_km();
    if !settings.team_sync_enabled {
        return breadcrumbs.build_overlay_info_dual(
            radius_km,
            radar_range_km,
            settings.breadcrumbs_screen_cloud,
            live_root,
            live_body,
            now,
        );
    }
    let room = shared.team_sync.snapshot();
    let total_members = room.members.len();
    let others: Vec<TeamTrailInput<'_>> = room
        .members
        .iter()
        .filter(|m| m.member_id != shared.team_member_id)
        .map(|m| TeamTrailInput {
            member_id: m.member_id.as_str(),
            name: m.name.as_str(),
            color: m.color,
            live_root: m.live_root,
            live_body: m.live_body.as_ref().map(|(z, c)| (z.as_str(), *c)),
            points: m.points.as_slice(),
        })
        .collect();

    breadcrumbs.build_overlay_info_with_team(
        radius_km,
        radar_range_km,
        settings.breadcrumbs_screen_cloud,
        live_root,
        live_body,
        &others,
        settings.team_warn_on_overlap,
        total_members,
        now,
    )
}

fn project_waypoint_to_radar(
    wp: &iris_core::waypoints::Waypoint,
    live_pos_fix: &LivePositionFix,
) -> Option<(f64, f64)> {
    if let Some((_, cur_key, cur_local)) = &live_pos_fix.body {
        if let (Some(wp_zone), Some(wp_local)) = (wp.local_zone.as_deref(), wp.local_coord) {
            if zones_match(cur_key, wp_zone) {
                let d_m = [
                    wp_local.x - cur_local.x,
                    wp_local.y - cur_local.y,
                    wp_local.z - cur_local.z,
                ];
                if let Some((east, north, _)) = planetary_enu_basis(*cur_local) {
                    let de = (d_m[0] * east[0] + d_m[1] * east[1] + d_m[2] * east[2]) / 1000.0;
                    let dn = (d_m[0] * north[0] + d_m[1] * north[1] + d_m[2] * north[2]) / 1000.0;
                    return Some((de, dn));
                } else {
                    return Some((d_m[0] / 1000.0, d_m[1] / 1000.0));
                }
            }
            // Pin belongs to a different planet/moon — don't project it onto our local surface ENU radar.
            return None;
        }
    }
    live_pos_fix
        .root
        .map(|r| ((wp.coord.x - r.x) / 1000.0, (wp.coord.y - r.y) / 1000.0))
}
