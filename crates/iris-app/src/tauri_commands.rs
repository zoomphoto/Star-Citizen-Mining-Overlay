use crate::state::{AppSharedState, CoordinatorCommand, LiveDiagnosticsSnapshot, StatusMessage};
use chrono::Utc;
use iris_core::breadcrumbs::{format_age, SpaceCoord};
use iris_core::config::{
    AppSettings, AttributeKind, AttributeTarget, ColorRanks, ColorResolver, HostedConfigUrl,
    HotkeyText, ImportMode, OrgVocabulary, SocialConfig, SocialConfigMerger, SocialConfigToml,
};
use iris_core::lookup::RsiNames;
use iris_core::models::{MatchKind, OrgMembership, OverlayColor, WaypointPriority};
use iris_core::overlay::{DossierText, GameWindowRules, GameWindowState, TestOverlayPart};
use iris_core::team::{
    generate_channel_pin, has_embedded_firebase_config, normalize_firebase_url,
    TeamConnectionStatus, FIREBASE_RULES_ANON_AUTH, FIREBASE_RULES_ROOM_CODE_ONLY,
};
use iris_core::waypoints::{format_distance_m, Waypoint};
use iris_platform::{open_folder_or_file, open_https_url, set_clipboard_text};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use tauri::{AppHandle, Manager, State};

type Shared<'a> = State<'a, Arc<AppSharedState>>;

// ============================================================================
// DTOs for Settings Window & Interactive Dossier
// ============================================================================

#[derive(Debug, Clone, Serialize)]
pub struct EnrichedPlayerDto {
    pub handle: String,
    pub color: OverlayColor,
    pub main_org_text: String,
    pub has_note: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct EnrichedOrgDto {
    pub sid: String,
    pub priority: i32,
    pub color: OverlayColor,
    pub long_name: Option<String>,
    pub member_count: Option<u64>,
    pub archetype: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct GameWindowStatusDto {
    pub present: bool,
    pub focused: bool,
    pub minimized: bool,
    pub state_kind: String, // "waiting" | "not_borderless" | "active" | "unfocused"
    pub state_label: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct LivePositionFixDto {
    pub has_any: bool,
    pub zone_locked: bool,
    pub zone_label: Option<String>,
    pub x_km: Option<f64>,
    pub y_km: Option<f64>,
    pub z_km: Option<f64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct WaypointViewDto {
    pub waypoint: Waypoint,
    pub is_primary: bool,
    pub is_tracked: bool,
    pub distance_m: Option<f64>,
    pub distance_formatted: Option<String>,
    pub distance_zone_locked: bool,
    pub display_x_km: f64,
    pub display_y_km: f64,
    pub display_z_km: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct TeamMemberDto {
    pub member_id: String,
    pub name: String,
    pub color: OverlayColor,
    pub points_count: usize,
    pub age_formatted: String,
    pub is_me: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct TeamSnapshotDto {
    pub member_id: String,
    pub status_label: String,
    pub status_kind: String, // "connected" | "error" | "idle"
    pub has_builtin_server: bool,
    pub has_custom_server: bool,
    pub server_ready: bool,
    pub members: Vec<TeamMemberDto>,
}

#[derive(Debug, Clone, Serialize)]
pub struct OrgVocabDto {
    pub archetypes: Vec<String>,
    pub activities: Vec<String>,
    pub radar_scales_km: Vec<i32>,
    pub window_scales: Vec<i32>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AppSnapshotDto {
    pub version: String,
    pub platform: String,
    pub settings: AppSettings,
    pub social: SocialConfig,
    pub active_org_colors: Vec<OverlayColor>,
    pub active_rule_colors: Vec<OverlayColor>,
    pub players_enriched: Vec<EnrichedPlayerDto>,
    pub orgs_enriched: Vec<EnrichedOrgDto>,
    pub game_window: GameWindowStatusDto,
    pub diagnostics: LiveDiagnosticsSnapshot,
    pub breadcrumb_count: usize,
    pub breadcrumb_summary: String,
    pub position_fix: LivePositionFixDto,
    pub waypoints: Vec<WaypointViewDto>,
    pub active_waypoint_id: Option<String>,
    pub tracked_waypoint_ids: Vec<String>,
    pub team: TeamSnapshotDto,
    pub status_banner: Option<StatusMessage>,
    pub update_available: Option<(String, String)>,
    pub sync_in_progress: bool,
    pub refresh_in_progress: bool,
    pub team_test_in_progress: bool,
    pub vocab: OrgVocabDto,
}

#[derive(Debug, Clone, Serialize)]
pub struct SearchSuggestionDto {
    pub handle: String,
    pub source: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct RosterCardDto {
    pub handle: String,
    pub recent: bool,
    pub color: OverlayColor,
    pub match_kind: MatchKind,
    pub main_org_label: String,
    pub has_note: bool,
    pub is_listed_player: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct DossierOrgBoxDto {
    pub title: String,
    pub sid: Option<String>,
    pub full_name: Option<String>,
    pub archetype: Option<String>,
    pub primary: Option<String>,
    pub secondary: Option<String>,
    pub is_deciding: bool,
    pub is_listed_org: bool,
    pub rule_target: Option<AttributeTarget>,
    pub rule_display_name: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct CitizenDossierDto {
    pub handle: String,
    pub moniker: Option<String>,
    pub citizen_record: Option<String>,
    pub color: OverlayColor,
    pub match_kind: MatchKind,
    pub classification: String,
    pub is_listed_player: bool,
    pub org_boxes: Vec<DossierOrgBoxDto>,
    pub note_text: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct InteractiveHotkeysDto {
    pub interactive: String,
    pub save_poi: String,
    pub broadcast_poi: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct InteractiveSnapshotDto {
    pub suggestions: Vec<SearchSuggestionDto>,
    pub roster: Vec<RosterCardDto>,
    pub dossier: Option<CitizenDossierDto>,
    pub position_fix: LivePositionFixDto,
    pub waypoints: Vec<WaypointViewDto>,
    pub active_waypoint_id: Option<String>,
    pub tracked_waypoint_ids: Vec<String>,
    pub team_enabled: bool,
    pub team_status_label: String,
    pub team_connected: bool,
    pub hotkeys: InteractiveHotkeysDto,
}

// ============================================================================
// Helper Builders
// ============================================================================

fn build_position_fix_dto(shared: &AppSharedState) -> LivePositionFixDto {
    let live_fix = shared.last_position_fix.read().clone();
    if let Some((disp, _key, c)) = live_fix.body {
        LivePositionFixDto {
            has_any: true,
            zone_locked: true,
            zone_label: Some(disp),
            x_km: Some(c.x / 1000.0),
            y_km: Some(c.y / 1000.0),
            z_km: Some(c.z / 1000.0),
        }
    } else if let Some(c) = live_fix.root {
        LivePositionFixDto {
            has_any: true,
            zone_locked: false,
            zone_label: live_fix.display_zone.or_else(|| Some("Deep Space".to_string())),
            x_km: Some(c.x / 1000.0),
            y_km: Some(c.y / 1000.0),
            z_km: Some(c.z / 1000.0),
        }
    } else {
        LivePositionFixDto {
            has_any: false,
            zone_locked: false,
            zone_label: None,
            x_km: None,
            y_km: None,
            z_km: None,
        }
    }
}

fn build_waypoints_view(shared: &AppSharedState) -> (Vec<WaypointViewDto>, Option<String>, Vec<String>) {
    let store = shared.waypoints.read().clone();
    let live_fix = shared.last_position_fix.read().clone();
    let active_id = store.active_waypoint_id.clone();
    let tracked_ids = store.tracked_waypoint_ids.clone();

    let list: Vec<WaypointViewDto> = store
        .waypoints
        .iter()
        .rev()
        .map(|wp| {
            let is_primary = active_id.as_deref() == Some(wp.id.as_str());
            let is_tracked = store.is_tracked(&wp.id);
            let dist = live_fix.distance_to_waypoint_m(wp);
            let display_c = wp.local_coord.unwrap_or(wp.coord);
            WaypointViewDto {
                waypoint: wp.clone(),
                is_primary,
                is_tracked,
                distance_m: dist.map(|(d, _)| d),
                distance_formatted: dist.map(|(d, _)| format_distance_m(d)),
                distance_zone_locked: dist.map(|(_, l)| l).unwrap_or(false),
                display_x_km: display_c.x / 1000.0,
                display_y_km: display_c.y / 1000.0,
                display_z_km: display_c.z / 1000.0,
            }
        })
        .collect();

    (list, active_id, tracked_ids)
}

fn build_game_window_status(shared: &AppSharedState) -> GameWindowStatusDto {
    let game = shared.last_game_window.read().clone();
    let state = GameWindowRules::decide(game.focused && !game.minimized, game.window_mode);
    let (state_kind, state_label) = if !game.present {
        ("waiting", "Waiting for Star Citizen")
    } else if state == GameWindowState::NotBorderless {
        ("not_borderless", "Star Citizen Not Borderless")
    } else if game.focused {
        ("active", "Star Citizen Active (Borderless)")
    } else {
        ("unfocused", "Star Citizen Running (Unfocused)")
    };
    GameWindowStatusDto {
        present: game.present,
        focused: game.focused,
        minimized: game.minimized,
        state_kind: state_kind.to_string(),
        state_label: state_label.to_string(),
    }
}

fn build_team_snapshot(shared: &AppSharedState, settings: &AppSettings) -> TeamSnapshotDto {
    let status = shared.team_status.read().clone();
    let room_snap = shared.team_sync.snapshot();
    let has_builtin = has_embedded_firebase_config();
    let has_custom = normalize_firebase_url(&settings.team_firebase_url).is_some();
    let status_kind = if status.is_connected() {
        "connected"
    } else if matches!(
        status,
        TeamConnectionStatus::Error(_) | TeamConnectionStatus::Misconfigured(_)
    ) {
        "error"
    } else {
        "idle"
    };
    let now = Utc::now();
    let members = room_snap
        .members
        .iter()
        .map(|m| {
            let age_s = (now - m.updated_at).num_seconds().max(0);
            TeamMemberDto {
                member_id: m.member_id.clone(),
                name: m.name.clone(),
                color: m.color,
                points_count: m.points.len(),
                age_formatted: format_age(age_s),
                is_me: m.member_id == shared.team_member_id,
            }
        })
        .collect();

    TeamSnapshotDto {
        member_id: shared.team_member_id.clone(),
        status_label: status.label(),
        status_kind: status_kind.to_string(),
        has_builtin_server: has_builtin,
        has_custom_server: has_custom,
        server_ready: has_builtin || has_custom,
        members,
    }
}

// ============================================================================
// Query Commands
// ============================================================================

#[tauri::command]
pub fn get_app_snapshot(shared: Shared<'_>) -> AppSnapshotDto {
    let settings = shared.settings.read().clone();
    let social = shared.social.read().clone();
    let active_org_colors = ColorRanks::active_org_colors(&social.orgs);
    let active_rule_colors = ColorRanks::active_rule_colors(&social.org_rules);

    let notes_guard = shared.notes.read();
    let players_enriched: Vec<EnrichedPlayerDto> = social
        .players
        .iter()
        .map(|entry| {
            let cached = shared.cache.get_player(&entry.handle);
            let main_org_text = cached
                .as_ref()
                .and_then(|c| c.orgs.iter().find(|o| o.is_main))
                .map(|o| {
                    if o.is_redacted() {
                        "Hidden Main Org".to_string()
                    } else {
                        format!(
                            "[{}] {}",
                            o.sid.as_deref().unwrap_or(""),
                            o.name.as_deref().unwrap_or("")
                        )
                    }
                })
                .unwrap_or_default();
            EnrichedPlayerDto {
                handle: entry.handle.clone(),
                color: entry.color,
                main_org_text,
                has_note: notes_guard.has_note(&entry.handle),
            }
        })
        .collect();
    drop(notes_guard);

    let mut orgs_sorted = social.orgs.clone();
    orgs_sorted.sort_by(|a, b| a.priority.cmp(&b.priority).then_with(|| a.sid.cmp(&b.sid)));
    let orgs_enriched: Vec<EnrichedOrgDto> = orgs_sorted
        .into_iter()
        .map(|org| {
            let cached = shared.cache.get_org(&org.sid);
            EnrichedOrgDto {
                sid: org.sid,
                priority: org.priority,
                color: org.color,
                long_name: cached.as_ref().map(|c| c.info.long_name.clone()),
                member_count: cached.as_ref().and_then(|c| c.info.member_count.map(|n| n as u64)),
                archetype: cached.as_ref().and_then(|c| c.info.archetype.clone()),
            }
        })
        .collect();

    let (breadcrumb_count, breadcrumb_summary) = shared.breadcrumb_summary.read().clone();
    let (waypoints, active_waypoint_id, tracked_waypoint_ids) = build_waypoints_view(&shared);
    let team = build_team_snapshot(&shared, &settings);

    AppSnapshotDto {
        version: env!("CARGO_PKG_VERSION").to_string(),
        platform: if cfg!(target_os = "linux") {
            "linux".to_string()
        } else {
            "windows".to_string()
        },
        settings,
        social,
        active_org_colors,
        active_rule_colors,
        players_enriched,
        orgs_enriched,
        game_window: build_game_window_status(&shared),
        diagnostics: shared.live_diagnostics.read().clone(),
        breadcrumb_count,
        breadcrumb_summary,
        position_fix: build_position_fix_dto(&shared),
        waypoints,
        active_waypoint_id,
        tracked_waypoint_ids,
        team,
        status_banner: shared.status_banner.read().clone(),
        update_available: shared.update_available.read().clone(),
        sync_in_progress: shared.sync_in_progress.load(Ordering::Relaxed),
        refresh_in_progress: shared.refresh_in_progress.load(Ordering::Relaxed),
        team_test_in_progress: shared.team_test_in_progress.load(Ordering::Relaxed),
        vocab: OrgVocabDto {
            archetypes: OrgVocabulary::ARCHETYPES
                .iter()
                .map(|s| s.to_string())
                .collect(),
            activities: OrgVocabulary::ACTIVITIES
                .iter()
                .map(|s| s.to_string())
                .collect(),
            radar_scales_km: AppSettings::BREADCRUMB_RADAR_SCALES_KM.to_vec(),
            window_scales: AppSettings::WINDOW_SCALES.to_vec(),
        },
    }
}

#[tauri::command]
pub fn get_interactive_snapshot(
    shared: Shared<'_>,
    search_query: String,
    selected_handle: Option<String>,
) -> InteractiveSnapshotDto {
    let social_snap = shared.social.read().clone();
    let roster_snap = shared.live_roster.read().clone();
    let settings = shared.settings.read().clone();
    let trimmed_q = search_query.trim().to_string();
    let q_lower = trimmed_q.to_ascii_lowercase();

    // 1. Autocomplete suggestions
    let mut suggestions = Vec::new();
    let mut seen_lower = HashSet::new();

    for r in &roster_snap {
        if q_lower.is_empty() || r.handle.to_ascii_lowercase().contains(&q_lower) {
            if seen_lower.insert(r.handle.to_ascii_lowercase()) {
                suggestions.push(SearchSuggestionDto {
                    handle: r.handle.clone(),
                    source: "Session".to_string(),
                });
            }
        }
    }

    if !q_lower.is_empty() {
        for h in shared.notes.read().handles_matching(&trimmed_q, 15) {
            if seen_lower.insert(h.to_ascii_lowercase()) {
                suggestions.push(SearchSuggestionDto {
                    handle: h,
                    source: "Note".to_string(),
                });
            }
        }
        for sp in shared.cache.search_seen_players(&trimmed_q, 15) {
            if seen_lower.insert(sp.handle.to_ascii_lowercase()) {
                suggestions.push(SearchSuggestionDto {
                    handle: sp.handle,
                    source: "Seen".to_string(),
                });
            }
        }
        for pl in &social_snap.players {
            if pl.handle.to_ascii_lowercase().contains(&q_lower)
                && seen_lower.insert(pl.handle.to_ascii_lowercase())
            {
                suggestions.push(SearchSuggestionDto {
                    handle: pl.handle.clone(),
                    source: "Listed".to_string(),
                });
            }
        }
    } else {
        for h in shared.notes.read().handles().into_iter().take(15) {
            if seen_lower.insert(h.to_ascii_lowercase()) {
                suggestions.push(SearchSuggestionDto {
                    handle: h,
                    source: "Note".to_string(),
                });
            }
        }
    }
    suggestions.truncate(30);

    // 2. Roster cards
    let notes_guard = shared.notes.read();
    let roster: Vec<RosterCardDto> = roster_snap
        .iter()
        .map(|entry| {
            let cm = ColorResolver::resolve(&social_snap, &entry.handle, &entry.identity.orgs);
            let main_org_label = entry
                .identity
                .orgs
                .iter()
                .find(|o| o.is_main)
                .map(|o| {
                    if o.is_redacted() {
                        "Hidden Main".to_string()
                    } else {
                        o.sid.clone().unwrap_or_default()
                    }
                })
                .unwrap_or_else(|| "No Org".to_string());
            let is_listed_player = social_snap
                .players
                .iter()
                .any(|pl| pl.handle.eq_ignore_ascii_case(&entry.handle));
            RosterCardDto {
                handle: entry.handle.clone(),
                recent: entry.recent,
                color: cm.color,
                match_kind: cm.kind,
                main_org_label,
                has_note: notes_guard.has_note(&entry.handle),
                is_listed_player,
            }
        })
        .collect();
    drop(notes_guard);

    // 3. Selected Citizen Dossier
    let dossier = selected_handle
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .map(|selected| {
            let cached_player = shared.cache.get_player(&selected);
            let extra = shared.cache.get_player_extra(&selected);
            let display_handle = cached_player
                .as_ref()
                .map(|c| c.handle.clone())
                .or_else(|| extra.as_ref().map(|e| e.handle.clone()))
                .unwrap_or_else(|| selected.clone());

            let orgs: Vec<OrgMembership> = cached_player
                .as_ref()
                .map(|c| c.orgs.clone())
                .or_else(|| {
                    roster_snap
                        .iter()
                        .find(|r| r.handle.eq_ignore_ascii_case(&display_handle))
                        .map(|r| r.identity.orgs.clone())
                })
                .unwrap_or_default();

            let cm = if cached_player.is_some() || !orgs.is_empty() {
                ColorResolver::resolve(&social_snap, &display_handle, &orgs)
            } else {
                ColorResolver::resolve_unknown(&social_snap, &display_handle)
            };

            let citizen_record = extra.as_ref().and_then(|e| e.citizen_record.clone());
            let moniker = extra.as_ref().and_then(|e| e.moniker.clone());
            let note_text = shared
                .notes
                .read()
                .find(&display_handle, citizen_record.as_deref())
                .map(|n| n.text)
                .unwrap_or_default();

            let classification =
                DossierText::classification_from(cm.kind, Some(&cm), &social_snap);
            let is_listed_player = social_snap
                .players
                .iter()
                .any(|pl| pl.handle.eq_ignore_ascii_case(&display_handle));

            let org_boxes = DossierText::org_boxes(&orgs)
                .into_iter()
                .map(|obox| {
                    let is_deciding = obox.sid.as_deref().is_some_and(|s| {
                        cm.deciding_org_sid
                            .as_deref()
                            .is_some_and(|ds| ds.eq_ignore_ascii_case(s))
                    });
                    let is_listed_org = obox.sid.as_deref().is_some_and(|s| {
                        social_snap
                            .orgs
                            .iter()
                            .any(|o| o.sid.eq_ignore_ascii_case(s))
                    });
                    let rule_display_name = obox
                        .target
                        .as_ref()
                        .map(|t| t.kind.display_name().to_string());
                    DossierOrgBoxDto {
                        title: obox.title,
                        sid: obox.sid,
                        full_name: obox.full_name,
                        archetype: obox.archetype,
                        primary: obox.primary,
                        secondary: obox.secondary,
                        is_deciding,
                        is_listed_org,
                        rule_target: obox.target,
                        rule_display_name,
                    }
                })
                .collect();

            CitizenDossierDto {
                handle: display_handle,
                moniker,
                citizen_record,
                color: cm.color,
                match_kind: cm.kind,
                classification,
                is_listed_player,
                org_boxes,
                note_text,
            }
        });

    let (waypoints, active_waypoint_id, tracked_waypoint_ids) = build_waypoints_view(&shared);
    let team_status = shared.team_status.read().clone();

    InteractiveSnapshotDto {
        suggestions,
        roster,
        dossier,
        position_fix: build_position_fix_dto(&shared),
        waypoints,
        active_waypoint_id,
        tracked_waypoint_ids,
        team_enabled: settings.team_sync_enabled,
        team_status_label: team_status.label(),
        team_connected: team_status.is_connected(),
        hotkeys: InteractiveHotkeysDto {
            interactive: settings.hotkey_interactive_overlay,
            save_poi: settings.hotkey_save_waypoint,
            broadcast_poi: settings.hotkey_broadcast_poi,
        },
    }
}

// ============================================================================
// Window & General Commands
// ============================================================================

#[tauri::command]
pub fn toggle_overlay(shared: Shared<'_>) {
    let _ = shared.coordinator_tx.send(CoordinatorCommand::ToggleOverlay);
}

#[tauri::command]
pub fn toggle_players_orgs(shared: Shared<'_>) {
    let _ = shared
        .coordinator_tx
        .send(CoordinatorCommand::TogglePlayersOrgs);
}

#[tauri::command]
pub fn toggle_debug_hud(shared: Shared<'_>) {
    let _ = shared
        .coordinator_tx
        .send(CoordinatorCommand::ToggleDebugOverlay);
}

#[tauri::command]
pub fn open_interactive(shared: Shared<'_>, focus_poi: bool) {
    if focus_poi {
        shared.interactive_focus_poi.store(true, Ordering::Relaxed);
        shared.interactive_open.store(true, Ordering::Relaxed);
        shared.request_repaint();
    } else {
        let _ = shared
            .coordinator_tx
            .send(CoordinatorCommand::OpenInteractive);
    }
}

#[tauri::command]
pub fn close_interactive(app: AppHandle, shared: Shared<'_>) {
    shared.mark_interactive_hidden();
    if let Some(win) = app.get_webview_window("interactive") {
        let _ = win.hide();
    }
}

#[tauri::command]
pub fn quit_app(app: AppHandle, shared: Shared<'_>) {
    shared.quit_requested.store(true, Ordering::Relaxed);
    app.exit(0);
}

#[tauri::command]
pub fn dismiss_status_banner(shared: Shared<'_>) {
    shared.clear_status();
}

#[tauri::command]
pub fn dismiss_update_banner(shared: Shared<'_>) {
    *shared.update_available.write() = None;
    shared.emit_state_now();
}

#[tauri::command]
pub fn open_external_url(url: String) -> Result<(), String> {
    open_https_url(&url).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn open_path(shared: Shared<'_>, kind: String) -> Result<(), String> {
    let path = match kind.as_str() {
        "config_dir" => shared.paths.config_dir.clone(),
        "logs_dir" => shared.paths.logs_dir.clone(),
        "exclusions_file" => shared.paths.exclusions_file(),
        "mining_file" => shared.paths.mining_file(),
        _ => return Err(format!("Unknown path kind: {}", kind)),
    };
    open_folder_or_file(&path).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn reload_exclusions(shared: Shared<'_>) {
    let _ = shared
        .coordinator_tx
        .send(CoordinatorCommand::ReloadExclusions);
    shared.set_status("Reloaded exclusions.txt.", false);
}

#[tauri::command]
pub fn copy_to_clipboard(
    shared: Shared<'_>,
    text: String,
    status_msg: Option<String>,
) -> Result<(), String> {
    set_clipboard_text(&text).map_err(|e| e.to_string())?;
    if let Some(msg) = status_msg {
        shared.set_status(msg, false);
    }
    Ok(())
}

// ============================================================================
// Players Commands
// ============================================================================

#[tauri::command]
pub fn add_player(shared: Shared<'_>, handle: String, color: OverlayColor) -> Result<(), String> {
    let raw = handle.trim().to_string();
    if !RsiNames::is_valid_handle(&raw) {
        let msg = format!(
            "\"{}\" is not a valid handle (4-64 chars: letters, digits, - and _).",
            raw
        );
        shared.set_status(msg.clone(), true);
        return Err(msg);
    }
    shared.social.write().upsert_player(&raw, color);
    shared.save_social();
    shared.spawn_verify_and_cache_player(raw, true);
    Ok(())
}

#[tauri::command]
pub fn update_player_color(shared: Shared<'_>, handle: String, color: OverlayColor) {
    shared.social.write().upsert_player(&handle, color);
    shared.save_social();
}

#[tauri::command]
pub fn remove_player(shared: Shared<'_>, handle: String) {
    shared.social.write().remove_player(&handle);
    shared.save_social();
}

// ============================================================================
// Orgs Commands
// ============================================================================

#[tauri::command]
pub fn add_org(shared: Shared<'_>, sid: String, color: OverlayColor) -> Result<(), String> {
    let clean = sid.trim().to_ascii_uppercase();
    if !RsiNames::is_valid_sid(&clean) {
        let msg = format!(
            "\"{}\" is not a valid Org SID (2-10 letters/digits).",
            clean
        );
        shared.set_status(msg.clone(), true);
        return Err(msg);
    }
    shared.social.write().upsert_org(&clean, color);
    shared.save_social();
    shared.spawn_verify_and_cache_org(clean);
    Ok(())
}

#[tauri::command]
pub fn update_org_color(shared: Shared<'_>, sid: String, color: OverlayColor) {
    shared.social.write().upsert_org(&sid, color);
    shared.save_social();
}

#[tauri::command]
pub fn remove_org(shared: Shared<'_>, sid: String) {
    shared.social.write().remove_org(&sid);
    shared.save_social();
}

#[tauri::command]
pub fn move_org_color_rank(shared: Shared<'_>, color: OverlayColor, delta: isize) {
    {
        let mut social = shared.social.write();
        ColorRanks::move_org_color(&mut social.orgs, color, delta);
    }
    shared.save_social();
}

#[tauri::command]
pub fn set_orgs_main_org_only(shared: Shared<'_>, enabled: bool) {
    shared.social.write().orgs_main_org_only = enabled;
    shared.save_social();
}

// ============================================================================
// Org-Attribute Rules Commands
// ============================================================================

#[tauri::command]
pub fn set_attribute_rule(
    shared: Shared<'_>,
    kind: AttributeKind,
    value: Option<String>,
    color: Option<OverlayColor>,
) {
    let target = AttributeTarget::new(kind, value);
    {
        let mut social = shared.social.write();
        match color {
            Some(c) => social.upsert_attribute_rule(&target, c),
            None => {
                social.remove_attribute_rule(&target);
            }
        }
    }
    shared.save_social();
}

#[tauri::command]
pub fn move_rule_color_rank(shared: Shared<'_>, color: OverlayColor, delta: isize) {
    {
        let mut social = shared.social.write();
        ColorRanks::move_rule_color(&mut social.org_rules, color, delta);
    }
    shared.save_social();
}

#[tauri::command]
pub fn set_org_rules_main_org_only(shared: Shared<'_>, enabled: bool) {
    shared.social.write().org_rules_main_org_only = enabled;
    shared.save_social();
}

#[tauri::command]
pub fn set_no_match_color(shared: Shared<'_>, color: OverlayColor) {
    shared.social.write().set_no_match_color(color);
    shared.save_social();
}

// ============================================================================
// Waypoints / POIs Commands
// ============================================================================

#[tauri::command]
pub fn save_current_waypoint(
    shared: Shared<'_>,
    name: Option<String>,
    color: OverlayColor,
    priority: WaypointPriority,
    broadcast: bool,
) {
    let opt_name = name
        .map(|n| n.trim().to_string())
        .filter(|n| !n.is_empty());
    let team_enabled = shared.settings.read().team_sync_enabled;
    let _ = shared.coordinator_tx.send(CoordinatorCommand::SaveWaypoint {
        name: opt_name,
        color: Some(color),
        priority,
        broadcast: team_enabled && broadcast,
    });
}

#[tauri::command]
pub fn add_waypoint_from_coords(
    shared: Shared<'_>,
    coords_text: String,
    name: Option<String>,
    color: OverlayColor,
    priority: WaypointPriority,
    broadcast: bool,
) -> Result<(), String> {
    let telem = SpaceCoord::parse_display_info_telemetry(&coords_text);
    let parsed_showloc = SpaceCoord::parse_showlocation(&coords_text);

    let (coord, local_body, zone_label) = if let Some((disp, key, body_c)) = telem.body {
        // Pasted r_DisplayInfo text with a planetary Object Container line!
        let root_c = parsed_showloc
            .or_else(|| telem.root.map(|(c, _)| c))
            .unwrap_or(body_c);
        (root_c, Some((key, body_c)), Some(disp))
    } else if let Some(c) = parsed_showloc.or_else(|| telem.root.map(|(c, _)| c)) {
        // If the user pasted /showlocation coordinates matching our current live planetary fix
        // (within 500 m), automatically anchor the pin to that planet so it rotates with it.
        let live_fix = shared.last_position_fix.read().clone();
        let matched_local = match (&live_fix.root, &live_fix.body) {
            (Some(live_r), Some((disp, key, body_c))) if live_r.distance_m(&c) <= 500.0 => {
                Some((disp.clone(), key.clone(), *body_c))
            }
            _ => None,
        };
        if let Some((disp, key, body_c)) = matched_local {
            (c, Some((key, body_c)), Some(disp))
        } else {
            (c, None, telem.display_zone)
        }
    } else {
        let msg =
            "Could not parse coordinates. Paste a /showlocation line (x:... y:... z:...) or r_DisplayInfo Zone/Pos lines.";
        shared.set_status(msg, true);
        return Err(msg.to_string());
    };

    let team_enabled = shared.settings.read().team_sync_enabled;
    let do_broadcast = team_enabled && broadcast;
    let opt_name = name
        .map(|n| n.trim().to_string())
        .filter(|n| !n.is_empty());
    let callsign = if do_broadcast {
        Some(shared.team_config_from_settings().effective_callsign())
    } else {
        None
    };

    let wp = shared.waypoints.write().add_point_full(
        coord,
        local_body,
        opt_name,
        zone_label,
        None,
        Some(color),
        priority,
        callsign,
        do_broadcast,
        Utc::now(),
    );
    shared.save_waypoints();
    if do_broadcast {
        let _ = shared
            .coordinator_tx
            .send(CoordinatorCommand::BroadcastExistingPoi(wp.id));
    } else {
        let lock_badge = match wp.local_zone.as_deref() {
            Some(z) => format!(" [ZONE LOCK: {}]", z.to_ascii_uppercase()),
            None => String::new(),
        };
        shared.set_status(format!("Added POI \"{}\"{}.", wp.name, lock_badge), false);
    }
    Ok(())
}

#[tauri::command]
pub fn track_waypoint(shared: Shared<'_>, id: String, tracked: bool, make_primary: bool) {
    let dirty = {
        let mut store = shared.waypoints.write();
        if tracked {
            store.track_waypoint(&id, make_primary)
        } else {
            store.untrack_waypoint(&id)
        }
    };
    if dirty {
        shared.save_waypoints();
    }
}

#[tauri::command]
pub fn untrack_all_waypoints(shared: Shared<'_>) {
    shared.waypoints.write().untrack_all();
    shared.save_waypoints();
}

#[tauri::command]
pub fn update_waypoint(
    shared: Shared<'_>,
    id: String,
    name: Option<String>,
    notes: Option<String>,
    color: Option<OverlayColor>,
    priority: Option<WaypointPriority>,
) {
    let mut dirty = false;
    {
        let mut store = shared.waypoints.write();
        if let Some(n) = name {
            if store.rename(&id, &n) {
                dirty = true;
            }
        }
        if let Some(nt) = notes {
            if store.set_notes(&id, Some(nt)) {
                dirty = true;
            }
        }
        if let Some(c) = color {
            if store.set_color(&id, c) {
                dirty = true;
            }
        }
        if let Some(p) = priority {
            if store.set_priority(&id, p) {
                dirty = true;
            }
        }
    }
    if dirty {
        shared.save_waypoints();
    }
}

#[tauri::command]
pub fn delete_waypoint(shared: Shared<'_>, id: String) {
    let team_enabled = shared.settings.read().team_sync_enabled;
    let was_team = shared
        .waypoints
        .read()
        .waypoints
        .iter()
        .find(|w| w.id == id)
        .map(|w| w.team_shared)
        .unwrap_or(false);
    let removed = shared.waypoints.write().remove(&id);
    if removed {
        shared.save_waypoints();
        if was_team && team_enabled {
            let _ = shared
                .coordinator_tx
                .send(CoordinatorCommand::DeleteTeamPoi(id));
        }
    }
}

#[tauri::command]
pub fn broadcast_waypoint(shared: Shared<'_>, id: String) {
    let _ = shared
        .coordinator_tx
        .send(CoordinatorCommand::BroadcastExistingPoi(id));
}

#[tauri::command]
pub async fn import_waypoints_dialog(shared: Shared<'_>) -> Result<(), String> {
    let shared_arc = Arc::clone(&shared);
    tauri::async_runtime::spawn_blocking(move || {
        let Some(path) = rfd::FileDialog::new()
            .set_title("Import POIs / Waypoints JSON")
            .add_filter("Waypoints JSON (*.json)", &["json"])
            .pick_file()
        else {
            return;
        };
        let text = match fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) => {
                shared_arc.set_status(format!("Failed reading {}: {}", path.display(), e), true);
                return;
            }
        };
        match shared_arc.waypoints.write().import_json(&text) {
            Ok(added) => {
                shared_arc.save_waypoints();
                shared_arc.set_status(format!("Imported {} new POI(s).", added), false);
            }
            Err(err) => shared_arc.set_status(err, true),
        }
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn export_waypoints_dialog(shared: Shared<'_>) -> Result<(), String> {
    let shared_arc = Arc::clone(&shared);
    tauri::async_runtime::spawn_blocking(move || {
        let Some(path) = rfd::FileDialog::new()
            .set_title("Export POIs / Waypoints JSON")
            .set_file_name("waypoints.json")
            .add_filter("Waypoints JSON (*.json)", &["json"])
            .save_file()
        else {
            return;
        };
        let json = match shared_arc.waypoints.read().export_json() {
            Ok(j) => j,
            Err(err) => {
                shared_arc.set_status(err, true);
                return;
            }
        };
        match iris_core::config::AtomicFile::write_text(&path, &json, false) {
            Ok(()) => {
                shared_arc.set_status(format!("Exported POIs to {}.", path.display()), false)
            }
            Err(e) => shared_arc.set_status(format!("Export failed: {}", e), true),
        }
    })
    .await
    .map_err(|e| e.to_string())
}

// ============================================================================
// Team Sync Commands
// ============================================================================

#[tauri::command]
pub fn generate_team_pin() -> String {
    generate_channel_pin()
}

#[derive(Debug, Deserialize)]
pub struct SaveTeamSettingsInput {
    pub enabled: bool,
    pub room_code: String,
    pub callsign: String,
    pub color: OverlayColor,
    pub warn_on_overlap: bool,
    pub auto_pin_high_priority: bool,
    pub breadcrumb_ttl_hours: i32,
    pub firebase_url: String,
    pub firebase_api_key: String,
    pub status_msg: Option<String>,
}

#[tauri::command]
pub fn save_team_settings(shared: Shared<'_>, input: SaveTeamSettingsInput) {
    {
        let mut s = shared.settings.write();
        s.team_sync_enabled = input.enabled;
        s.team_room_code = input.room_code.trim().to_string();
        s.team_callsign = input.callsign.trim().chars().take(28).collect();
        s.team_color = input.color;
        s.team_warn_on_overlap = input.warn_on_overlap;
        s.team_auto_pin_high_priority = input.auto_pin_high_priority;
        s.team_breadcrumb_ttl_hours = input
            .breadcrumb_ttl_hours
            .clamp(AppSettings::TEAM_TTL_MIN_HOURS, AppSettings::TEAM_TTL_MAX_HOURS);
        s.team_firebase_url = input
            .firebase_url
            .trim()
            .trim_end_matches('/')
            .to_string();
        s.team_firebase_api_key = input.firebase_api_key.trim().to_string();
    }
    shared.save_settings(false);
    if let Some(msg) = input.status_msg {
        shared.set_status(msg, false);
    }
}

#[tauri::command]
pub fn test_team_connection(
    shared: Shared<'_>,
    firebase_url: String,
    firebase_api_key: String,
    room_code: String,
    callsign: String,
) {
    {
        let mut s = shared.settings.write();
        s.team_firebase_url = firebase_url.trim().trim_end_matches('/').to_string();
        s.team_firebase_api_key = firebase_api_key.trim().to_string();
        s.team_room_code = room_code.trim().to_string();
        s.team_callsign = callsign.trim().chars().take(28).collect();
    }
    shared.save_settings(false);
    shared.spawn_test_team_connection();
}

#[tauri::command]
pub fn copy_firebase_rules(shared: Shared<'_>, variant: String) -> Result<(), String> {
    let (rules, msg) = match variant.as_str() {
        "anon_auth" => (
            FIREBASE_RULES_ANON_AUTH,
            "Copied Firebase RTDB Security Rules (Anonymous Auth).",
        ),
        _ => (
            FIREBASE_RULES_ROOM_CODE_ONLY,
            "Copied Firebase RTDB Security Rules (Room-Code Only).",
        ),
    };
    set_clipboard_text(rules).map_err(|e| e.to_string())?;
    shared.set_status(msg, false);
    Ok(())
}

// ============================================================================
// Settings & Sync Commands
// ============================================================================

#[tauri::command]
pub fn update_settings(shared: Shared<'_>, settings: AppSettings, reset_capture: bool) {
    *shared.settings.write() = settings;
    shared.save_settings(reset_capture);
}

#[tauri::command]
pub fn set_hotkey(shared: Shared<'_>, field: String, chord: String) -> Result<(), String> {
    HotkeyText::parse(&chord).map_err(|e| format!("Invalid hotkey \"{}\": {}", chord, e))?;
    {
        let mut s = shared.settings.write();
        match field.as_str() {
            "hotkey_toggle_overlay" => s.hotkey_toggle_overlay = chord,
            "hotkey_toggle_players_orgs" => s.hotkey_toggle_players_orgs = chord,
            "hotkey_timed_overlay" => s.hotkey_timed_overlay = chord,
            "hotkey_interactive_overlay" => s.hotkey_interactive_overlay = chord,
            "hotkey_save_waypoint" => s.hotkey_save_waypoint = chord,
            "hotkey_broadcast_poi" => s.hotkey_broadcast_poi = chord,
            "hotkey_showlocation" => s.hotkey_showlocation = chord,
            "hotkey_radar_zoom_in" => s.hotkey_radar_zoom_in = chord,
            "hotkey_radar_zoom_out" => s.hotkey_radar_zoom_out = chord,
            _ => return Err(format!("Unknown hotkey field: {}", field)),
        }
    }
    shared.save_settings(false);
    Ok(())
}

#[tauri::command]
pub fn trigger_timed_peek(shared: Shared<'_>) {
    let _ = shared.coordinator_tx.send(CoordinatorCommand::TimedOverlay);
}

#[tauri::command]
pub fn show_test_overlay(shared: Shared<'_>, part: String) -> Result<(), String> {
    let p = match part.as_str() {
        "Boundary" => TestOverlayPart::Boundary,
        "Panel" => TestOverlayPart::Panel,
        "DebugHud" => TestOverlayPart::DebugHud,
        "Breadcrumbs" => TestOverlayPart::Breadcrumbs,
        "Waypoint" => TestOverlayPart::Waypoint,
        _ => return Err(format!("Unknown preview part: {}", part)),
    };
    let _ = shared
        .coordinator_tx
        .send(CoordinatorCommand::ShowTestOverlay(p));
    Ok(())
}

#[tauri::command]
pub fn clear_breadcrumbs(shared: Shared<'_>) {
    let _ = shared
        .coordinator_tx
        .send(CoordinatorCommand::ClearBreadcrumbs);
}

#[tauri::command]
pub fn save_hosted_config_url(shared: Shared<'_>, url: String) -> Result<(), String> {
    let trimmed = url.trim().to_string();
    if trimmed.is_empty() {
        {
            let mut s = shared.settings.write();
            s.hosted_config_url.clear();
            s.hosted_config_auto_check = false;
        }
        shared.save_settings(false);
        return Ok(());
    }
    match HostedConfigUrl::check(&trimmed) {
        Ok(_) => {
            shared.settings.write().hosted_config_url = trimmed;
            shared.save_settings(false);
            shared.set_status("Saved Hosted Config URL.", false);
            Ok(())
        }
        Err(err) => {
            shared.set_status(err.clone(), true);
            Err(err)
        }
    }
}

#[tauri::command]
pub fn sync_hosted_config_now(shared: Shared<'_>, url_draft: String) {
    let trimmed = url_draft.trim().to_string();
    if !trimmed.is_empty() {
        let current = shared.settings.read().hosted_config_url.clone();
        if trimmed != current && HostedConfigUrl::check(&trimmed).is_ok() {
            shared.settings.write().hosted_config_url = trimmed;
            shared.save_settings(false);
        }
    }
    shared.spawn_hosted_config_sync(true);
}

#[tauri::command]
pub async fn import_social_config_dialog(shared: Shared<'_>) -> Result<(), String> {
    let shared_arc = Arc::clone(&shared);
    let mode = shared_arc.settings.read().import_mode;
    tauri::async_runtime::spawn_blocking(move || {
        let Some(path) = rfd::FileDialog::new()
            .set_title("Import IRIS / SC Overlay Social Config")
            .add_filter("Social Config (*.txt, *.toml)", &["txt", "toml"])
            .pick_file()
        else {
            return;
        };
        let text = match fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) => {
                shared_arc.set_status(format!("Failed reading {}: {}", path.display(), e), true);
                return;
            }
        };
        let loaded = SocialConfigToml::read(&text);
        let Some(imported_cfg) = loaded.config else {
            shared_arc.set_status(
                format!("Invalid social-config: {}", loaded.errors.join("; ")),
                true,
            );
            return;
        };
        if mode == ImportMode::BackupExisting {
            let _ =
                SocialConfigMerger::backup_existing(&shared_arc.paths.social_config_file());
        }
        let merged = {
            let local = shared_arc.social.read();
            SocialConfigMerger::apply(&local, &imported_cfg, mode)
        };
        let p_cnt = merged.players.len();
        let o_cnt = merged.orgs.len();
        *shared_arc.social.write() = merged;
        shared_arc.save_social();
        shared_arc.set_status(
            format!(
                "Imported {} ({} players, {} orgs active).",
                path.file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("social-config.txt"),
                p_cnt,
                o_cnt
            ),
            false,
        );
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn export_social_config_dialog(shared: Shared<'_>) -> Result<(), String> {
    let shared_arc = Arc::clone(&shared);
    tauri::async_runtime::spawn_blocking(move || {
        let Some(path) = rfd::FileDialog::new()
            .set_title("Export Shareable Social Config")
            .set_file_name("social-config.txt")
            .add_filter("Social Config (*.txt)", &["txt", "toml"])
            .save_file()
        else {
            return;
        };
        let text = {
            let social = shared_arc.social.read();
            SocialConfigToml::write(&social)
        };
        match iris_core::config::AtomicFile::write_text(&path, &text, false) {
            Ok(()) => shared_arc.set_status(
                format!("Exported shareable social config to {}.", path.display()),
                false,
            ),
            Err(e) => shared_arc.set_status(format!("Export failed: {}", e), true),
        }
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn refresh_cache_now(shared: Shared<'_>) {
    shared.spawn_cache_refresh();
}

// ============================================================================
// Interactive Dossier Commands
// ============================================================================

#[tauri::command]
pub fn inspect_citizen(shared: Shared<'_>, handle: String, force_fetch: bool) {
    let trimmed = handle.trim().to_string();
    if trimmed.is_empty() || !RsiNames::is_valid_handle(&trimmed) {
        return;
    }
    let needs_fetch = force_fetch
        || shared.cache.get_player(&trimmed).is_none()
        || shared
            .cache
            .get_player_extra(&trimmed)
            .and_then(|e| e.profile_refreshed)
            .is_none();
    if needs_fetch {
        shared.spawn_verify_and_cache_player(trimmed, force_fetch);
    }
}

#[tauri::command]
pub fn save_dossier_note(
    shared: Shared<'_>,
    handle: String,
    citizen_record: Option<String>,
    text: String,
) {
    if shared
        .notes
        .read()
        .set(&handle, citizen_record.as_deref(), &text, Utc::now())
    {
        shared.save_notes();
        shared.emit_state_now();
    }
}
