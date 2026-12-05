export type OverlayColor =
  | "Red"
  | "Orange"
  | "Yellow"
  | "Green"
  | "Cyan"
  | "Blue"
  | "Magenta"
  | "Purple"
  | "Grey";

export const OVERLAY_COLORS: OverlayColor[] = [
  "Red",
  "Orange",
  "Yellow",
  "Green",
  "Cyan",
  "Blue",
  "Magenta",
  "Purple",
  "Grey",
];

export const OVERLAY_COLOR_HEX: Record<OverlayColor, { light: string; dark: string }> = {
  Red: { light: "#dc2626", dark: "#ff5c5c" },
  Orange: { light: "#ea580c", dark: "#ff9b3d" },
  Yellow: { light: "#ca8a04", dark: "#facc15" },
  Green: { light: "#16a34a", dark: "#34d399" },
  Cyan: { light: "#0891b2", dark: "#22d3ee" },
  Blue: { light: "#2563eb", dark: "#60a5fa" },
  Magenta: { light: "#db2777", dark: "#f472b6" },
  Purple: { light: "#9333ea", dark: "#c084fc" },
  Grey: { light: "#64748b", dark: "#94a3b8" },
};

export type WaypointPriority = "Low" | "Normal" | "High";
export const WAYPOINT_PRIORITIES: WaypointPriority[] = ["Low", "Normal", "High"];

export type MatchKind = "PlayerList" | "OrgList" | "OrgAttribute" | "NoMatch";

export type AttributeKind =
  | "Archetype"
  | "Activity"
  | "Redacted"
  | "NoOrg"
  | "HiddenMainOrg"
  | "NoMatch";

export type CaptureMethod = "DesktopDuplication" | "WindowCapture";
export type ImportMode = "Merge" | "MergeImportedWins" | "BackupExisting";
export type OrgDisplay = "FullName" | "Sid";
export type DarkMode = "System" | "On" | "Off";
export type ShowLocationMode = "ClipboardHelper" | "AutoType";

export interface AppSettings {
  cache_ttl_days: number;
  session_log_enabled: boolean;
  hosted_config_url: string;
  hosted_config_last_hash: string;
  hosted_config_auto_check: boolean;
  hosted_config_last_check: string | null;
  import_mode: ImportMode;
  panel_width_percent: number;
  panel_text_size: number;
  panel_right_gap_percent: number;
  panel_top_gap_percent: number;
  panel_org_display: OrgDisplay;
  panel_main_org_only: boolean;
  dossier_width_percent: number;
  boundary_top: number;
  boundary_bottom: number;
  boundary_left: number;
  boundary_right: number;
  nameplate_tracking_fps: number;
  tracking_loss_display_seconds: number;
  capture_method: CaptureMethod;
  overlay_visible_in_capture: boolean;
  hide_capture_border: boolean;
  check_for_updates: boolean;
  settings_window_scale: number;
  settings_dark_mode: DarkMode;
  overlay_disabled: boolean;
  players_orgs_enabled: boolean;
  hotkey_toggle_overlay: string;
  hotkey_toggle_players_orgs: string;
  hotkey_timed_overlay: string;
  hotkey_interactive_overlay: string;
  hotkey_save_waypoint: string;
  hotkey_broadcast_poi: string;
  hotkey_showlocation: string;
  hotkey_radar_zoom_in: string;
  hotkey_radar_zoom_out: string;
  timed_overlay_seconds: number;
  mining_disabled: boolean;
  mining_label_zoom_percent: number;
  breadcrumbs_enabled: boolean;
  breadcrumbs_persist: boolean;
  breadcrumbs_visited_radius_km: number;
  breadcrumbs_radar_range_km: number;
  breadcrumbs_screen_cloud: boolean;
  breadcrumbs_auto_displayinfo: boolean;
  breadcrumbs_auto_interval_secs: number;
  showlocation_mode: ShowLocationMode;
  showlocation_toggle_f12: boolean;
  waypoints_enabled: boolean;
  waypoints_show_ring_marker: boolean;
  team_sync_enabled: boolean;
  team_firebase_url: string;
  team_firebase_api_key: string;
  team_room_code: string;
  team_callsign: string;
  team_color: OverlayColor;
  team_warn_on_overlap: boolean;
  team_auto_pin_high_priority: boolean;
  team_breadcrumb_ttl_hours: number;
  debug_overlay_enabled: boolean;
  debug_show_candidates: boolean;
  linux_portal_restore_token: string;
}

export interface PlayerEntry {
  handle: string;
  color: OverlayColor;
}

export interface OrgEntry {
  sid: string;
  priority: number;
  color: OverlayColor;
}

export interface AttributeTarget {
  kind: AttributeKind;
  value: string | null;
}

export interface OrgAttributeRule {
  kind: AttributeKind;
  value: string | null;
  priority: number;
  color: OverlayColor;
}

export interface SocialConfig {
  name?: string | null;
  players: PlayerEntry[];
  orgs: OrgEntry[];
  orgs_main_org_only: boolean;
  org_rules: OrgAttributeRule[];
  org_rules_main_org_only: boolean;
}

export interface EnrichedPlayerDto {
  handle: string;
  color: OverlayColor;
  main_org_text: string;
  has_note: boolean;
}

export interface EnrichedOrgDto {
  sid: string;
  priority: number;
  color: OverlayColor;
  long_name: string | null;
  member_count: number | null;
  archetype: string | null;
}

export interface GameWindowStatusDto {
  present: boolean;
  focused: boolean;
  minimized: boolean;
  state_kind: "waiting" | "not_borderless" | "active" | "unfocused";
  state_label: string;
}

export interface LiveDiagnosticsSnapshot {
  coordinator_ticks: number;
  loop_hz: number;
  capture_fps: number;
  last_scan_ms: number;
  frames_captured: number;
  capture_timeouts: number;
  capture_errors: number;
  last_capture_error: string | null;
  blank_frame: boolean;
  candidate_boxes: number;
  candidate_pairs: number;
  ocr_reads: number;
  confirmed_tracks: number;
  tentative_tracks: number;
  in_flight_lookups: number;
  mining_status: string;
  last_ocr_sample: string | null;
  overlay_visible: boolean;
  active_status: string;
}

export interface LivePositionFixDto {
  has_any: boolean;
  zone_locked: boolean;
  zone_label: string | null;
  x_km: number | null;
  y_km: number | null;
  z_km: number | null;
}

export interface SpaceCoord {
  x: number;
  y: number;
  z: number;
}

export interface Waypoint {
  id: string;
  name: string;
  coord: SpaceCoord;
  zone?: string | null;
  local_coord?: SpaceCoord | null;
  local_zone?: string | null;
  notes?: string | null;
  color: OverlayColor;
  priority: WaypointPriority;
  created_by?: string | null;
  team_shared: boolean;
  created_at: string;
}

export interface WaypointViewDto {
  waypoint: Waypoint;
  is_primary: boolean;
  is_tracked: boolean;
  distance_m: number | null;
  distance_formatted: string | null;
  distance_zone_locked: boolean;
  display_x_km: number;
  display_y_km: number;
  display_z_km: number;
}

export interface TeamMemberDto {
  member_id: string;
  name: string;
  color: OverlayColor;
  points_count: number;
  age_formatted: string;
  is_me: boolean;
}

export interface TeamSnapshotDto {
  member_id: string;
  status_label: string;
  status_kind: "connected" | "error" | "idle";
  has_builtin_server: boolean;
  has_custom_server: boolean;
  server_ready: boolean;
  members: TeamMemberDto[];
}

export interface StatusMessage {
  text: string;
  is_error: boolean;
}

export interface OrgVocabDto {
  archetypes: string[];
  activities: string[];
  radar_scales_km: number[];
  window_scales: number[];
}

export interface AppSnapshotDto {
  version: string;
  platform: "windows" | "linux";
  settings: AppSettings;
  social: SocialConfig;
  active_org_colors: OverlayColor[];
  active_rule_colors: OverlayColor[];
  players_enriched: EnrichedPlayerDto[];
  orgs_enriched: EnrichedOrgDto[];
  game_window: GameWindowStatusDto;
  diagnostics: LiveDiagnosticsSnapshot;
  breadcrumb_count: number;
  breadcrumb_summary: string;
  position_fix: LivePositionFixDto;
  waypoints: WaypointViewDto[];
  active_waypoint_id: string | null;
  tracked_waypoint_ids: string[];
  team: TeamSnapshotDto;
  status_banner: StatusMessage | null;
  update_available: [string, string] | null;
  sync_in_progress: boolean;
  refresh_in_progress: boolean;
  team_test_in_progress: boolean;
  vocab: OrgVocabDto;
}

export interface SearchSuggestionDto {
  handle: string;
  source: string;
}

export interface RosterCardDto {
  handle: string;
  recent: boolean;
  color: OverlayColor;
  match_kind: MatchKind;
  main_org_label: string;
  has_note: boolean;
  is_listed_player: boolean;
}

export interface DossierOrgBoxDto {
  title: string;
  sid: string | null;
  full_name: string | null;
  archetype: string | null;
  primary: string | null;
  secondary: string | null;
  is_deciding: boolean;
  is_listed_org: boolean;
  rule_target: AttributeTarget | null;
  rule_display_name: string | null;
}

export interface CitizenDossierDto {
  handle: string;
  moniker: string | null;
  citizen_record: string | null;
  color: OverlayColor;
  match_kind: MatchKind;
  classification: string;
  is_listed_player: boolean;
  org_boxes: DossierOrgBoxDto[];
  note_text: string;
}

export interface InteractiveHotkeysDto {
  interactive: string;
  save_poi: string;
  broadcast_poi: string;
}

export interface InteractiveSnapshotDto {
  suggestions: SearchSuggestionDto[];
  roster: RosterCardDto[];
  dossier: CitizenDossierDto | null;
  position_fix: LivePositionFixDto;
  waypoints: WaypointViewDto[];
  active_waypoint_id: string | null;
  tracked_waypoint_ids: string[];
  team_enabled: boolean;
  team_status_label: string;
  team_connected: boolean;
  hotkeys: InteractiveHotkeysDto;
}

export function formatBracketedHandle(handle: string, kind: MatchKind): string {
  switch (kind) {
    case "PlayerList":
      return `{${handle}}`;
    case "OrgList":
      return `[${handle}]`;
    default:
      return `<${handle}>`;
  }
}

export function isValidHandle(raw: string): boolean {
  const s = raw.trim();
  if (s.length < 4 || s.length > 64) return false;
  return /^[A-Za-z0-9_-]+$/.test(s);
}

/** Converts a browser KeyboardEvent into an IRIS HotkeyText string (e.g. `Shift+F12`, `Alt+Shift+[`, `Tab`). */
export function keyboardEventToHotkeyChord(e: KeyboardEvent): string | null {
  const code = e.code;
  // Ignore bare modifier presses
  if (
    code === "ShiftLeft" ||
    code === "ShiftRight" ||
    code === "ControlLeft" ||
    code === "ControlRight" ||
    code === "AltLeft" ||
    code === "AltRight" ||
    code === "MetaLeft" ||
    code === "MetaRight"
  ) {
    return null;
  }

  let keyName: string | null = null;
  if (code.startsWith("Key") && code.length === 4) {
    keyName = code.slice(3).toUpperCase();
  } else if (code.startsWith("Digit") && code.length === 6) {
    keyName = code.slice(5);
  } else if (/^F([1-9]|1[0-9]|20)$/.test(code)) {
    keyName = code;
  } else {
    const map: Record<string, string> = {
      Tab: "Tab",
      Space: "Space",
      Enter: "Enter",
      Backspace: "Backspace",
      Insert: "Insert",
      Delete: "Delete",
      Home: "Home",
      End: "End",
      PageUp: "PageUp",
      PageDown: "PageDown",
      ArrowUp: "Up",
      ArrowDown: "Down",
      ArrowLeft: "Left",
      ArrowRight: "Right",
      Minus: "-",
      Equal: "=",
      BracketLeft: "[",
      BracketRight: "]",
      Backslash: "\\",
      Semicolon: ";",
      Quote: "'",
      Backquote: "`",
      Comma: ",",
      Period: ".",
      Slash: "/",
    };
    keyName = map[code] ?? null;
  }

  if (!keyName) return null;

  const parts: string[] = [];
  if (e.ctrlKey) parts.push("Ctrl");
  if (e.altKey) parts.push("Alt");
  if (e.shiftKey) parts.push("Shift");
  parts.push(keyName);
  return parts.join("+");
}
