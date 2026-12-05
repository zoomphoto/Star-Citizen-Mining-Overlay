import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  AppSettings,
  AppSnapshotDto,
  AttributeKind,
  InteractiveSnapshotDto,
  OverlayColor,
  WaypointPriority,
} from "./types";

export const api = {
  getAppSnapshot: () => invoke<AppSnapshotDto>("get_app_snapshot"),

  getInteractiveSnapshot: (searchQuery: string, selectedHandle: string | null) =>
    invoke<InteractiveSnapshotDto>("get_interactive_snapshot", {
      searchQuery,
      selectedHandle,
    }),

  onStateChanged: (cb: () => void): Promise<UnlistenFn> =>
    listen("state-changed", () => cb()),

  onInteractiveOpened: (cb: (payload: { focus_poi: boolean }) => void): Promise<UnlistenFn> =>
    listen<{ focus_poi: boolean }>("interactive-opened", (e) => cb(e.payload)),

  // Window & general
  toggleOverlay: () => invoke<void>("toggle_overlay"),
  togglePlayersOrgs: () => invoke<void>("toggle_players_orgs"),
  toggleDebugHud: () => invoke<void>("toggle_debug_hud"),
  openInteractive: (focusPoi = false) =>
    invoke<void>("open_interactive", { focusPoi }),
  closeInteractive: () => invoke<void>("close_interactive"),
  quitApp: () => invoke<void>("quit_app"),
  dismissStatusBanner: () => invoke<void>("dismiss_status_banner"),
  dismissUpdateBanner: () => invoke<void>("dismiss_update_banner"),
  openExternalUrl: (url: string) => invoke<void>("open_external_url", { url }),
  openPath: (kind: "config_dir" | "logs_dir" | "exclusions_file" | "mining_file") =>
    invoke<void>("open_path", { kind }),
  reloadExclusions: () => invoke<void>("reload_exclusions"),
  copyToClipboard: (text: string, statusMsg?: string) =>
    invoke<void>("copy_to_clipboard", { text, statusMsg: statusMsg ?? null }),

  // Players
  addPlayer: (handle: string, color: OverlayColor) =>
    invoke<void>("add_player", { handle, color }),
  updatePlayerColor: (handle: string, color: OverlayColor) =>
    invoke<void>("update_player_color", { handle, color }),
  removePlayer: (handle: string) => invoke<void>("remove_player", { handle }),

  // Orgs
  addOrg: (sid: string, color: OverlayColor) => invoke<void>("add_org", { sid, color }),
  updateOrgColor: (sid: string, color: OverlayColor) =>
    invoke<void>("update_org_color", { sid, color }),
  removeOrg: (sid: string) => invoke<void>("remove_org", { sid }),
  moveOrgColorRank: (color: OverlayColor, delta: number) =>
    invoke<void>("move_org_color_rank", { color, delta }),
  setOrgsMainOrgOnly: (enabled: boolean) =>
    invoke<void>("set_orgs_main_org_only", { enabled }),

  // Org Attributes
  setAttributeRule: (
    kind: AttributeKind,
    value: string | null,
    color: OverlayColor | null
  ) => invoke<void>("set_attribute_rule", { kind, value, color }),
  moveRuleColorRank: (color: OverlayColor, delta: number) =>
    invoke<void>("move_rule_color_rank", { color, delta }),
  setOrgRulesMainOrgOnly: (enabled: boolean) =>
    invoke<void>("set_org_rules_main_org_only", { enabled }),
  setNoMatchColor: (color: OverlayColor) =>
    invoke<void>("set_no_match_color", { color }),

  // Waypoints / POIs
  saveCurrentWaypoint: (
    name: string | null,
    color: OverlayColor,
    priority: WaypointPriority,
    broadcast: boolean
  ) => invoke<void>("save_current_waypoint", { name, color, priority, broadcast }),

  addWaypointFromCoords: (
    coordsText: string,
    name: string | null,
    color: OverlayColor,
    priority: WaypointPriority,
    broadcast: boolean
  ) =>
    invoke<void>("add_waypoint_from_coords", {
      coordsText,
      name,
      color,
      priority,
      broadcast,
    }),

  trackWaypoint: (id: string, tracked: boolean, makePrimary = false) =>
    invoke<void>("track_waypoint", { id, tracked, makePrimary }),

  untrackAllWaypoints: () => invoke<void>("untrack_all_waypoints"),

  updateWaypoint: (
    id: string,
    patch: {
      name?: string;
      notes?: string;
      color?: OverlayColor;
      priority?: WaypointPriority;
    }
  ) =>
    invoke<void>("update_waypoint", {
      id,
      name: patch.name ?? null,
      notes: patch.notes ?? null,
      color: patch.color ?? null,
      priority: patch.priority ?? null,
    }),

  deleteWaypoint: (id: string) => invoke<void>("delete_waypoint", { id }),
  broadcastWaypoint: (id: string) => invoke<void>("broadcast_waypoint", { id }),
  importWaypointsDialog: () => invoke<void>("import_waypoints_dialog"),
  exportWaypointsDialog: () => invoke<void>("export_waypoints_dialog"),

  // Team
  generateTeamPin: () => invoke<string>("generate_team_pin"),
  saveTeamSettings: (input: {
    enabled: boolean;
    room_code: string;
    callsign: string;
    color: OverlayColor;
    warn_on_overlap: boolean;
    auto_pin_high_priority: boolean;
    breadcrumb_ttl_hours: number;
    firebase_url: string;
    firebase_api_key: string;
    status_msg?: string | null;
  }) => invoke<void>("save_team_settings", { input }),
  testTeamConnection: (
    firebaseUrl: string,
    firebaseApiKey: string,
    roomCode: string,
    callsign: string
  ) =>
    invoke<void>("test_team_connection", {
      firebaseUrl,
      firebaseApiKey,
      roomCode,
      callsign,
    }),
  copyFirebaseRules: (variant: "anon_auth" | "room_code_only") =>
    invoke<void>("copy_firebase_rules", { variant }),

  // Settings
  updateSettings: (settings: AppSettings, resetCapture = false) =>
    invoke<void>("update_settings", { settings, resetCapture }),
  setHotkey: (field: string, chord: string) =>
    invoke<void>("set_hotkey", { field, chord }),
  triggerTimedPeek: () => invoke<void>("trigger_timed_peek"),
  showTestOverlay: (
    part: "Boundary" | "Panel" | "DebugHud" | "Breadcrumbs" | "Waypoint"
  ) => invoke<void>("show_test_overlay", { part }),
  clearBreadcrumbs: () => invoke<void>("clear_breadcrumbs"),
  saveHostedConfigUrl: (url: string) => invoke<void>("save_hosted_config_url", { url }),
  syncHostedConfigNow: (urlDraft: string) =>
    invoke<void>("sync_hosted_config_now", { urlDraft }),
  importSocialConfigDialog: () => invoke<void>("import_social_config_dialog"),
  exportSocialConfigDialog: () => invoke<void>("export_social_config_dialog"),
  refreshCacheNow: () => invoke<void>("refresh_cache_now"),

  // Interactive Dossier
  inspectCitizen: (handle: string, forceFetch = false) =>
    invoke<void>("inspect_citizen", { handle, forceFetch }),
  saveDossierNote: (handle: string, citizenRecord: string | null, text: string) =>
    invoke<void>("save_dossier_note", { handle, citizenRecord, text }),
};
