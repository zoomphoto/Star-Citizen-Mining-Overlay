use chrono::Utc;
use crossbeam_channel::Sender;
use iris_core::config::{
    AppSettings, AppSettingsToml, DataPaths, DossierNotes, HostedConfigClient, SocialConfig,
    SocialConfigMerger, SocialConfigToml,
};
use iris_core::lookup::{CacheDatabase, NotFoundKind, RsiClient, RsiNames, RsiResult};
use iris_core::models::{IntRect, OverlayColor, WaypointPriority};
use iris_core::overlay::TestOverlayPart;
use iris_core::pipeline::RosterEntry;
use iris_core::team::{
    load_or_create_member_id, TeamConnectionStatus, TeamSyncClient, TeamSyncConfig,
};
use iris_core::waypoints::{LivePositionFix, WaypointStore};
use iris_platform::GameWindowInfo;
use parking_lot::{Mutex, RwLock};
use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindowBuilder, WindowEvent};

#[derive(Debug, Clone)]
pub enum CoordinatorCommand {
    SettingsUpdated { reset_capture: bool },
    ShowTestOverlay(TestOverlayPart),
    ReloadExclusions,
    LookupPlayer(String),
    ToggleOverlay,
    TogglePlayersOrgs,
    ToggleDebugOverlay,
    TimedOverlay,
    OpenInteractive,
    SaveWaypoint {
        name: Option<String>,
        color: Option<OverlayColor>,
        priority: WaypointPriority,
        broadcast: bool,
    },
    BroadcastExistingPoi(String),
    DeleteTeamPoi(String),
    WaypointsUpdated,
    ClearBreadcrumbs,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct LiveDiagnosticsSnapshot {
    pub coordinator_ticks: u64,
    pub loop_hz: f64,
    pub capture_fps: f64,
    pub last_scan_ms: f64,
    pub frames_captured: u64,
    pub capture_timeouts: u64,
    pub capture_errors: u64,
    pub last_capture_error: Option<String>,
    pub blank_frame: bool,
    pub candidate_boxes: usize,
    pub candidate_pairs: usize,
    pub ocr_reads: usize,
    pub confirmed_tracks: usize,
    pub tentative_tracks: usize,
    pub in_flight_lookups: usize,
    pub mining_status: String,
    pub last_ocr_sample: Option<String>,
    pub overlay_visible: bool,
    pub active_status: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct StatusMessage {
    pub text: String,
    pub is_error: bool,
}

#[derive(Debug, Clone, Serialize)]
struct InteractiveOpenedPayload {
    focus_poi: bool,
}

pub struct AppSharedState {
    pub paths: DataPaths,
    pub settings: RwLock<AppSettings>,
    pub social: RwLock<SocialConfig>,
    pub notes: Arc<RwLock<DossierNotes>>,
    pub cache: Arc<CacheDatabase>,
    pub rsi_client: Arc<RsiClient>,
    pub ui_handle: Mutex<Option<AppHandle>>,
    pub settings_open: AtomicBool,
    pub settings_focus_requested: AtomicBool,
    pub interactive_open: AtomicBool,
    pub interactive_focus_poi: AtomicBool,
    last_applied_settings_open: AtomicBool,
    last_applied_interactive_open: AtomicBool,
    last_emit_at: Mutex<Option<Instant>>,
    pub quit_requested: AtomicBool,
    pub sync_in_progress: AtomicBool,
    pub refresh_in_progress: AtomicBool,
    pub team_test_in_progress: AtomicBool,
    pub last_game_window: RwLock<GameWindowInfo>,
    pub live_roster: RwLock<Vec<RosterEntry>>,
    pub live_diagnostics: RwLock<LiveDiagnosticsSnapshot>,
    pub breadcrumb_summary: RwLock<(usize, String)>,
    pub waypoints: RwLock<WaypointStore>,
    pub last_position_fix: RwLock<LivePositionFix>,
    pub team_member_id: String,
    pub team_sync: Arc<TeamSyncClient>,
    pub team_status: RwLock<TeamConnectionStatus>,
    pub status_banner: RwLock<Option<StatusMessage>>,
    pub update_available: RwLock<Option<(String, String)>>,
    pub coordinator_tx: Sender<CoordinatorCommand>,
}

impl AppSharedState {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        paths: DataPaths,
        settings: AppSettings,
        social: SocialConfig,
        notes: Arc<RwLock<DossierNotes>>,
        cache: Arc<CacheDatabase>,
        rsi_client: Arc<RsiClient>,
        waypoints: WaypointStore,
        start_settings_open: bool,
        coordinator_tx: Sender<CoordinatorCommand>,
    ) -> Arc<Self> {
        let team_member_id = load_or_create_member_id(&paths.data_dir);
        let initial_team_cfg = build_team_sync_config(&settings, &team_member_id);
        let team_sync = Arc::new(TeamSyncClient::start(initial_team_cfg));
        let initial_team_status = team_sync.status();
        Arc::new(Self {
            paths,
            settings: RwLock::new(settings),
            social: RwLock::new(social),
            notes,
            cache,
            rsi_client,
            ui_handle: Mutex::new(None),
            settings_open: AtomicBool::new(start_settings_open),
            settings_focus_requested: AtomicBool::new(start_settings_open),
            interactive_open: AtomicBool::new(false),
            interactive_focus_poi: AtomicBool::new(false),
            last_applied_settings_open: AtomicBool::new(false),
            last_applied_interactive_open: AtomicBool::new(false),
            last_emit_at: Mutex::new(None),
            quit_requested: AtomicBool::new(false),
            sync_in_progress: AtomicBool::new(false),
            refresh_in_progress: AtomicBool::new(false),
            team_test_in_progress: AtomicBool::new(false),
            last_game_window: RwLock::new(GameWindowInfo::default()),
            live_roster: RwLock::new(Vec::new()),
            live_diagnostics: RwLock::new(LiveDiagnosticsSnapshot::default()),
            breadcrumb_summary: RwLock::new((0, "No breadcrumbs recorded yet".to_string())),
            waypoints: RwLock::new(waypoints),
            last_position_fix: RwLock::new(LivePositionFix::default()),
            team_member_id,
            team_sync,
            team_status: RwLock::new(initial_team_status),
            status_banner: RwLock::new(None),
            update_available: RwLock::new(None),
            coordinator_tx,
        })
    }

    pub fn team_config_from_settings(&self) -> TeamSyncConfig {
        let s = self.settings.read();
        build_team_sync_config(&s, &self.team_member_id)
    }

    pub fn spawn_test_team_connection(self: &Arc<Self>) {
        if self
            .team_test_in_progress
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return;
        }
        let cfg = self.team_config_from_settings();
        let shared = Arc::clone(self);
        thread::Builder::new()
            .name("sc-overlay-team-test".to_string())
            .spawn(move || {
                let res = TeamSyncClient::test_connection(&cfg);
                shared.team_test_in_progress.store(false, Ordering::SeqCst);
                match res {
                    Ok(msg) => shared.set_status(msg, false),
                    Err(err) => shared.set_status(err, true),
                }
            })
            .ok();
    }

    pub fn set_ui_handle(self: &Arc<Self>, handle: AppHandle) {
        *self.ui_handle.lock() = Some(handle);
        self.sync_ui_windows(true);
    }

    pub fn mark_settings_hidden(&self) {
        self.settings_open.store(false, Ordering::Relaxed);
        self.last_applied_settings_open
            .store(false, Ordering::Relaxed);
    }

    pub fn mark_interactive_hidden(&self) {
        self.interactive_open.store(false, Ordering::Relaxed);
        self.last_applied_interactive_open
            .store(false, Ordering::Relaxed);
    }

    /// Synchronizes Tauri windows (`main` and `interactive`) and notifies visible webviews
    /// whenever backend state changes. Safe to call from any background thread.
    pub fn request_repaint(&self) {
        let Some(app) = self.ui_handle.lock().clone() else {
            return;
        };

        if self.quit_requested.load(Ordering::Relaxed) {
            app.exit(0);
            return;
        }

        // Sync main settings window visibility
        let want_settings = self.settings_open.load(Ordering::Relaxed);
        let prev_settings = self
            .last_applied_settings_open
            .swap(want_settings, Ordering::Relaxed);
        let focus_settings = self
            .settings_focus_requested
            .swap(false, Ordering::Relaxed);
        if want_settings != prev_settings || (want_settings && focus_settings) {
            let app_c = app.clone();
            let _ = app.run_on_main_thread(move || {
                if let Some(win) = app_c.get_webview_window("main") {
                    if want_settings {
                        let _ = win.unminimize();
                        let _ = win.show();
                        let _ = win.set_focus();
                    } else {
                        let _ = win.hide();
                    }
                }
            });
        }

        // Sync interactive dossier / POI overlay window visibility
        let want_interactive = self.interactive_open.load(Ordering::Relaxed);
        let prev_interactive = self
            .last_applied_interactive_open
            .swap(want_interactive, Ordering::Relaxed);
        let focus_poi = if want_interactive {
            self.interactive_focus_poi.swap(false, Ordering::Relaxed)
        } else {
            false
        };

        if want_interactive != prev_interactive || (want_interactive && focus_poi) {
            let target_rect = self.compute_interactive_rect();
            let app_c = app.clone();
            let _ = app.run_on_main_thread(move || {
                if want_interactive {
                    let win = match app_c.get_webview_window("interactive") {
                        Some(w) => Some(w),
                        None => create_interactive_window(&app_c),
                    };
                    if let Some(w) = win {
                        let _ = w.set_position(PhysicalPosition::new(target_rect.x, target_rect.y));
                        let _ = w.set_size(PhysicalSize::new(
                            target_rect.width.max(640) as u32,
                            target_rect.height.max(420) as u32,
                        ));
                        let _ = w.unminimize();
                        let _ = w.show();
                        let _ = w.set_always_on_top(true);
                        let _ = w.set_focus();
                        let _ = app_c.emit_to(
                            "interactive",
                            "interactive-opened",
                            InteractiveOpenedPayload { focus_poi },
                        );
                    }
                } else if let Some(w) = app_c.get_webview_window("interactive") {
                    let _ = w.hide();
                }
            });
        }

        // Emit state-changed event (coalesced at ~60ms minimum gap) only when a window is visible
        if want_settings || want_interactive {
            let should_emit = {
                let mut guard = self.last_emit_at.lock();
                let now = Instant::now();
                let ok = guard
                    .map(|prev| now.duration_since(prev) >= Duration::from_millis(60))
                    .unwrap_or(true);
                if ok {
                    *guard = Some(now);
                }
                ok
            };
            if should_emit {
                let _ = app.emit("state-changed", ());
            }
        }
    }

    pub fn emit_state_now(&self) {
        if let Some(app) = self.ui_handle.lock().clone() {
            *self.last_emit_at.lock() = Some(Instant::now());
            let _ = app.emit("state-changed", ());
        }
    }

    fn sync_ui_windows(self: &Arc<Self>, force_emit: bool) {
        self.request_repaint();
        if force_emit {
            self.emit_state_now();
        }
    }

    fn compute_interactive_rect(&self) -> IntRect {
        let game = self.last_game_window.read().clone();
        if game.present && game.bounds.width >= 320 && game.bounds.height >= 240 {
            game.bounds
        } else if game.monitor_bounds.width >= 320 && game.monitor_bounds.height >= 240 {
            game.monitor_bounds
        } else {
            IntRect::new(60, 60, 1440, 860)
        }
    }

    pub fn set_status(&self, text: impl Into<String>, is_error: bool) {
        *self.status_banner.write() = Some(StatusMessage {
            text: text.into(),
            is_error,
        });
        self.emit_state_now();
    }

    pub fn clear_status(&self) {
        *self.status_banner.write() = None;
        self.emit_state_now();
    }

    pub fn save_settings(&self, reset_capture: bool) {
        let snap = self.settings.read().clone();
        if let Err(err) = AppSettingsToml::save(&self.paths.settings_file(), &snap) {
            self.set_status(err, true);
        } else {
            let _ = self
                .coordinator_tx
                .send(CoordinatorCommand::SettingsUpdated { reset_capture });
        }
        self.emit_state_now();
    }

    /// Persists `settings.txt` on a background thread without blocking the coordinator loop
    /// or triggering a full hotkey/tray reload (ideal for rapid radar zoom steps).
    pub fn save_settings_async(&self) {
        let snap = self.settings.read().clone();
        let path = self.paths.settings_file();
        thread::Builder::new()
            .name("sc-overlay-save-settings".to_string())
            .spawn(move || {
                if let Err(err) = AppSettingsToml::save(&path, &snap) {
                    tracing::warn!("Async settings save failed: {}", err);
                }
            })
            .ok();
        self.request_repaint();
    }

    pub fn save_social(&self) {
        let snap = {
            let mut guard = self.social.write();
            guard.ensure_normalized();
            guard.clone()
        };
        if let Err(err) = SocialConfigToml::save(&self.paths.social_config_file(), &snap) {
            self.set_status(err, true);
        }
        self.emit_state_now();
    }

    pub fn save_notes(&self) {
        let guard = self.notes.read();
        if let Err(err) = guard.save_to(&self.paths.dossier_notes_file()) {
            self.set_status(format!("Failed saving dossier-notes.txt: {}", err), true);
        }
    }

    pub fn save_waypoints(&self) {
        let snap = self.waypoints.read().clone();
        if let Err(err) = snap.save(&self.paths.waypoints_file()) {
            self.set_status(err, true);
        } else {
            let _ = self.coordinator_tx.send(CoordinatorCommand::WaypointsUpdated);
        }
        self.emit_state_now();
    }

    /// Background RSI lookup + verification when adding a player or inspecting a handle in Dossier.
    pub fn spawn_verify_and_cache_player(self: &Arc<Self>, raw_handle: String, announce: bool) {
        let trimmed = raw_handle.trim().to_string();
        if !RsiNames::is_valid_handle(&trimmed) {
            if announce {
                self.set_status(
                    format!("\"{}\" is not a valid Star Citizen handle.", trimmed),
                    true,
                );
            }
            return;
        }
        let shared = Arc::clone(self);
        thread::Builder::new()
            .name("sc-overlay-verify-player".to_string())
            .spawn(move || {
                let now = Utc::now();
                let mut canonical = trimmed.clone();
                let mut found_any = false;

                match shared.rsi_client.fetch_player_profile(&trimmed) {
                    RsiResult::Found(prof) => {
                        found_any = true;
                        canonical = prof.handle.clone();
                        shared.cache.save_profile(
                            &prof.handle,
                            prof.moniker.as_deref(),
                            prof.citizen_record.as_deref(),
                            now,
                        );
                        if let Some(rec) = prof.citizen_record.as_deref() {
                            let (_, changed) = shared.notes.read().link(&prof.handle, Some(rec));
                            if changed {
                                shared.save_notes();
                            }
                        }
                    }
                    RsiResult::NotFound => {
                        let _ = shared.cache.record_not_found(
                            NotFoundKind::Player,
                            &trimmed,
                            "ui",
                            now,
                        );
                    }
                    RsiResult::Failed(_) => {}
                }

                match shared.rsi_client.fetch_player_orgs(&canonical) {
                    RsiResult::Found(mut p_orgs) => {
                        found_any = true;
                        for m in &mut p_orgs.orgs {
                            if let Some(sid) = m.sid.clone() {
                                if let Some(cached_org) = shared.cache.get_org(&sid) {
                                    if m.archetype.is_none() {
                                        m.archetype = cached_org.info.archetype;
                                    }
                                    if m.activities.is_empty() {
                                        m.activities = cached_org.info.activities;
                                    }
                                    if m.name.is_none() {
                                        m.name = Some(cached_org.info.long_name);
                                    }
                                } else if m.archetype.is_none() || m.activities.is_empty() {
                                    if let RsiResult::Found(org_info) =
                                        shared.rsi_client.fetch_org(&sid)
                                    {
                                        let _ = shared.cache.save_org(&org_info, "ui", Utc::now());
                                        if m.archetype.is_none() {
                                            m.archetype = org_info.archetype;
                                        }
                                        if m.activities.is_empty() {
                                            m.activities = org_info.activities;
                                        }
                                        if m.name.is_none() {
                                            m.name = Some(org_info.long_name);
                                        }
                                    }
                                }
                            }
                        }
                        canonical = p_orgs.handle.clone();
                        let _ = shared.cache.save_player(&p_orgs, "ui", Utc::now());
                    }
                    RsiResult::NotFound => {
                        if !found_any {
                            let _ = shared.cache.record_not_found(
                                NotFoundKind::Player,
                                &canonical,
                                "ui",
                                Utc::now(),
                            );
                        }
                    }
                    RsiResult::Failed(_) => {}
                }

                {
                    let mut social = shared.social.write();
                    let mut updated_case = false;
                    for p in &mut social.players {
                        if p.handle.eq_ignore_ascii_case(&canonical) && p.handle != canonical {
                            p.handle = canonical.clone();
                            updated_case = true;
                        }
                    }
                    if updated_case {
                        drop(social);
                        shared.save_social();
                    }
                }

                let _ = shared
                    .coordinator_tx
                    .send(CoordinatorCommand::LookupPlayer(canonical.clone()));

                if announce {
                    if found_any {
                        shared.set_status(
                            format!("Verified citizen \"{}\" on RSI.", canonical),
                            false,
                        );
                    } else {
                        shared.set_status(
                            format!(
                                "Added \"{}\", but citizen was not found on RSI (or RSI is unreachable).",
                                trimmed
                            ),
                            true,
                        );
                    }
                } else {
                    shared.emit_state_now();
                }
            })
            .ok();
    }

    /// Background RSI lookup when adding an Organization SID in Settings.
    pub fn spawn_verify_and_cache_org(self: &Arc<Self>, raw_sid: String) {
        let sid = raw_sid.trim().to_ascii_uppercase();
        if !RsiNames::is_valid_sid(&sid) {
            self.set_status(format!("\"{}\" is not a valid Org SID.", raw_sid), true);
            return;
        }
        let shared = Arc::clone(self);
        thread::Builder::new()
            .name("sc-overlay-verify-org".to_string())
            .spawn(move || match shared.rsi_client.fetch_org(&sid) {
                RsiResult::Found(info) => {
                    let count_txt = info
                        .member_count
                        .map(|n| format!(" ({} members)", n))
                        .unwrap_or_default();
                    let msg = format!(
                        "Verified org [{}] — {}{}.",
                        info.sid, info.long_name, count_txt
                    );
                    let _ = shared.cache.save_org(&info, "ui", Utc::now());
                    shared.set_status(msg, false);
                }
                RsiResult::NotFound => {
                    let _ =
                        shared
                            .cache
                            .record_not_found(NotFoundKind::Org, &sid, "ui", Utc::now());
                    shared.set_status(format!("Org [{}] was not found on RSI.", sid), true);
                }
                RsiResult::Failed(err) => {
                    shared.set_status(
                        format!("Added [{}], RSI check failed: {}", sid, err),
                        true,
                    );
                }
            })
            .ok();
    }

    /// Syncs `social-config.txt` from `settings.hosted_config_url`.
    pub fn spawn_hosted_config_sync(self: &Arc<Self>, manual: bool) {
        if self
            .sync_in_progress
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return;
        }
        self.emit_state_now();
        let (url, last_hash, mode) = {
            let s = self.settings.read();
            (
                s.hosted_config_url.trim().to_string(),
                s.hosted_config_last_hash.clone(),
                s.import_mode,
            )
        };
        if url.is_empty() {
            self.sync_in_progress.store(false, Ordering::SeqCst);
            if manual {
                self.set_status("Enter an https:// Hosted Config URL first.", true);
            } else {
                self.emit_state_now();
            }
            return;
        }

        let shared = Arc::clone(self);
        thread::Builder::new()
            .name("sc-overlay-hosted-sync".to_string())
            .spawn(move || {
                let res = HostedConfigClient::fetch(&url);
                shared.sync_in_progress.store(false, Ordering::SeqCst);

                match res {
                    Err(err) => {
                        if manual {
                            shared.set_status(format!("Hosted sync failed: {}", err), true);
                        } else {
                            tracing::warn!("Auto hosted config sync failed: {}", err);
                            shared.emit_state_now();
                        }
                    }
                    Ok((_raw_txt, hash, remote_cfg)) => {
                        let now = Utc::now();
                        {
                            let mut s = shared.settings.write();
                            s.hosted_config_last_check = Some(now);
                        }
                        if !manual && !last_hash.is_empty() && last_hash.eq_ignore_ascii_case(&hash)
                        {
                            shared.save_settings(false);
                            return;
                        }

                        if mode == iris_core::config::ImportMode::BackupExisting {
                            let _ = SocialConfigMerger::backup_existing(
                                &shared.paths.social_config_file(),
                            );
                        }
                        let merged = {
                            let local = shared.social.read();
                            SocialConfigMerger::apply(&local, &remote_cfg, mode)
                        };
                        *shared.social.write() = merged;
                        shared.save_social();

                        {
                            let mut s = shared.settings.write();
                            s.hosted_config_last_hash = hash;
                            s.hosted_config_last_check = Some(now);
                        }
                        shared.save_settings(false);

                        let label = remote_cfg
                            .name
                            .as_deref()
                            .map(|n| format!(" \"{}\"", n))
                            .unwrap_or_default();
                        shared.set_status(
                            format!(
                                "Synced hosted config{} ({} players, {} orgs).",
                                label,
                                remote_cfg.players.len(),
                                remote_cfg.orgs.len()
                            ),
                            false,
                        );
                    }
                }
            })
            .ok();
    }

    /// Background refresh of listed orgs & cached players on RSI.
    pub fn spawn_cache_refresh(self: &Arc<Self>) {
        if self
            .refresh_in_progress
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return;
        }
        self.emit_state_now();
        let shared = Arc::clone(self);
        thread::Builder::new()
            .name("sc-overlay-cache-refresh".to_string())
            .spawn(move || {
                let sids: Vec<String> = shared
                    .social
                    .read()
                    .orgs
                    .iter()
                    .map(|o| o.sid.clone())
                    .collect();
                let mut handles: Vec<String> = shared
                    .social
                    .read()
                    .players
                    .iter()
                    .map(|p| p.handle.clone())
                    .collect();
                for h in shared.cache.all_cached_handles().into_iter().take(60) {
                    if !handles.iter().any(|x| x.eq_ignore_ascii_case(&h)) {
                        handles.push(h);
                    }
                }

                let mut refreshed_orgs = 0usize;
                for sid in &sids {
                    if shared.quit_requested.load(Ordering::Relaxed) {
                        break;
                    }
                    if let RsiResult::Found(info) = shared.rsi_client.fetch_org(sid) {
                        let _ = shared.cache.save_org(&info, "refresh", Utc::now());
                        refreshed_orgs += 1;
                    }
                }

                let mut refreshed_players = 0usize;
                for handle in handles.iter().take(50) {
                    if shared.quit_requested.load(Ordering::Relaxed) {
                        break;
                    }
                    if let RsiResult::Found(p_orgs) = shared.rsi_client.fetch_player_orgs(handle) {
                        let _ = shared.cache.save_player(&p_orgs, "refresh", Utc::now());
                        refreshed_players += 1;
                    }
                }

                shared.refresh_in_progress.store(false, Ordering::SeqCst);
                shared.set_status(
                    format!(
                        "Cache refresh complete: {} orgs and {} players updated.",
                        refreshed_orgs, refreshed_players
                    ),
                    false,
                );
            })
            .ok();
    }

    /// Optional non-intrusive GitHub release check (`settings.check_for_updates`).
    pub fn spawn_update_check(self: &Arc<Self>) {
        if !self.settings.read().check_for_updates {
            return;
        }
        let shared = Arc::clone(self);
        thread::Builder::new()
            .name("sc-overlay-update-check".to_string())
            .spawn(move || {
                let Ok(client) = reqwest::blocking::Client::builder()
                    .timeout(Duration::from_secs(8))
                    .user_agent(format!("sc-overlay/{}", env!("CARGO_PKG_VERSION")))
                    .build()
                else {
                    return;
                };
                let url = "https://api.github.com/repos/joesp/sc_overlay_rust/releases/latest";
                let Ok(resp) = client.get(url).send() else {
                    return;
                };
                if !resp.status().is_success() {
                    return;
                }
                let Ok(json) = resp.json::<serde_json::Value>() else {
                    return;
                };
                let Some(tag) = json.get("tag_name").and_then(|v| v.as_str()) else {
                    return;
                };
                let Some(html_url) = json.get("html_url").and_then(|v| v.as_str()) else {
                    return;
                };
                let clean_tag = tag.trim_start_matches('v').trim();
                if clean_tag != env!("CARGO_PKG_VERSION") && !clean_tag.is_empty() {
                    *shared.update_available.write() =
                        Some((tag.to_string(), html_url.to_string()));
                    shared.emit_state_now();
                }
            })
            .ok();
    }
}

fn create_interactive_window(app: &AppHandle) -> Option<tauri::WebviewWindow> {
    let builder = WebviewWindowBuilder::new(
        app,
        "interactive",
        WebviewUrl::App("index.html#interactive".into()),
    )
    .title("SC Overlay — Interactive Dossier")
    .decorations(false)
    .transparent(true)
    .always_on_top(true)
    .skip_taskbar(true)
    .resizable(false)
    .shadow(false)
    .visible(false);

    match builder.build() {
        Ok(win) => {
            let app_c = app.clone();
            let win_c = win.clone();
            win.on_window_event(move |event| {
                if let WindowEvent::CloseRequested { api, .. } = event {
                    api.prevent_close();
                    if let Some(state) = app_c.try_state::<Arc<AppSharedState>>() {
                        state.mark_interactive_hidden();
                    }
                    let _ = win_c.hide();
                }
            });
            Some(win)
        }
        Err(e) => {
            tracing::error!("Failed to create interactive dossier window: {}", e);
            None
        }
    }
}

pub fn build_team_sync_config(s: &AppSettings, member_id: &str) -> TeamSyncConfig {
    let custom_url = s.team_firebase_url.trim();
    let (firebase_url, firebase_api_key) = if !custom_url.is_empty() {
        (
            custom_url.to_string(),
            s.team_firebase_api_key.trim().to_string(),
        )
    } else {
        (
            iris_core::team::embedded_firebase_url().to_string(),
            iris_core::team::embedded_firebase_api_key().to_string(),
        )
    };
    TeamSyncConfig {
        enabled: s.team_sync_enabled,
        firebase_url,
        firebase_api_key,
        room_code: s.team_room_code.clone(),
        member_id: member_id.to_string(),
        callsign: s.team_callsign.clone(),
        color: s.team_color,
        breadcrumb_ttl_hours: s.team_breadcrumb_ttl_hours,
    }
}
