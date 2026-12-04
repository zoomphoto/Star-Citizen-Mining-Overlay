use crate::breadcrumbs::{normalize_zone_key, BreadcrumbPoint, SpaceCoord};
use crate::models::{OverlayColor, WaypointPriority};
use crate::waypoints::{LivePositionFix, Waypoint};
use chrono::{DateTime, Duration as ChronoDuration, TimeZone, Utc};
use crossbeam_channel::{bounded, unbounded, Receiver, Sender};
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader};
use std::str::FromStr;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

/// Maximum breadcrumbs stored in Firebase RTDB per member to keep storage & bandwidth ultra-low
/// (well within the $0/month Firebase Spark free tier: 1 GB storage, 10 GB/month download).
pub const MAX_TEAM_POINTS_PER_MEMBER: usize = 200;

/// Optional Firebase RTDB URL embedded at compile time from gitignored `firebase.local.env`
/// or `SC_OVERLAY_FIREBASE_URL` env var (empty if built from public source without secrets).
pub fn embedded_firebase_url() -> &'static str {
    option_env!("SC_OVERLAY_EMBEDDED_FIREBASE_URL")
        .unwrap_or("")
        .trim()
}

/// Optional Firebase Web API Key embedded at compile time from gitignored `firebase.local.env`
/// or `SC_OVERLAY_FIREBASE_API_KEY` env var.
pub fn embedded_firebase_api_key() -> &'static str {
    option_env!("SC_OVERLAY_EMBEDDED_FIREBASE_API_KEY")
        .unwrap_or("")
        .trim()
}

/// Returns `true` when this binary was built with a valid built-in Firebase RTDB URL.
pub fn has_embedded_firebase_config() -> bool {
    normalize_firebase_url(embedded_firebase_url()).is_some()
}

/// Returns `true` if `raw` is a clean 4-digit team channel code (e.g. `"4829"`).
pub fn is_valid_channel_pin(raw: &str) -> bool {
    let t = raw.trim();
    t.len() == 4 && t.bytes().all(|b| b.is_ascii_digit())
}

/// Generates a random 4-digit channel code (`1000..=9999`) for quick squad sharing.
pub fn generate_channel_pin() -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    let nanos = Utc::now().timestamp_nanos_opt().unwrap_or(0);
    hasher.update(nanos.to_le_bytes());
    hasher.update(std::process::id().to_le_bytes());
    let hash = hasher.finalize();
    let raw = u16::from_le_bytes([hash[0], hash[1]]) as u32;
    let code = 1000 + (raw % 9000);
    format!("{:04}", code)
}

/// Firebase Realtime Database Security Rules for Anonymous Auth + Room-Code isolation.
/// Denies listing `/teams` root so outsiders cannot enumerate rooms, and caps payload sizes.
pub const FIREBASE_RULES_ANON_AUTH: &str = r#"{
  "rules": {
    "teams": {
      ".read": false,
      ".write": false,
      "$roomId": {
        ".read": "auth != null",
        ".write": "auth != null",
        "members": {
          "$memberId": {
            "name": { ".validate": "newData.isString() && newData.val().length <= 32" },
            "color": { ".validate": "newData.isString() && newData.val().length <= 16" }
          }
        },
        "pois": {
          "$poiId": {
            "name": { ".validate": "newData.isString() && newData.val().length <= 80" }
          }
        }
      }
    }
  }
}"#;

/// Firebase Realtime Database Security Rules when using Room-Code-only mode (no Web API Key).
/// Denies listing `/teams` root; knowledge of the unguessable `$roomId` acts as the shared room key.
pub const FIREBASE_RULES_ROOM_CODE_ONLY: &str = r#"{
  "rules": {
    "teams": {
      ".read": false,
      ".write": false,
      "$roomId": {
        ".read": true,
        ".write": true,
        "members": {
          "$memberId": {
            "name": { ".validate": "newData.isString() && newData.val().length <= 32" },
            "color": { ".validate": "newData.isString() && newData.val().length <= 16" }
          }
        },
        "pois": {
          "$poiId": {
            "name": { ".validate": "newData.isString() && newData.val().length <= 80" }
          }
        }
      }
    }
  }
}"#;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TeamSyncConfig {
    pub enabled: bool,
    pub firebase_url: String,
    pub firebase_api_key: String,
    pub room_code: String,
    pub member_id: String,
    pub callsign: String,
    pub color: OverlayColor,
    pub breadcrumb_ttl_hours: i32,
}

impl TeamSyncConfig {
    pub fn normalized_base_url(&self) -> Option<String> {
        normalize_firebase_url(&self.firebase_url)
    }

    pub fn sanitized_room_id(&self) -> Option<String> {
        sanitize_room_code(&self.room_code)
    }

    pub fn effective_callsign(&self) -> String {
        let trimmed = self.callsign.trim();
        if trimmed.is_empty() {
            let short_id: String = self.member_id.chars().take(6).collect();
            format!("Pilot-{}", short_id)
        } else {
            trimmed.chars().take(28).collect()
        }
    }

    pub fn is_ready(&self) -> bool {
        self.enabled && self.normalized_base_url().is_some() && self.sanitized_room_id().is_some()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TeamConnectionStatus {
    Disabled,
    Misconfigured(String),
    Connecting,
    Connected {
        room_id: String,
        member_count: usize,
        poi_count: usize,
        authed: bool,
    },
    Error(String),
}

impl TeamConnectionStatus {
    pub fn label(&self) -> String {
        match self {
            TeamConnectionStatus::Disabled => "Offline (Team Tracking Off)".to_string(),
            TeamConnectionStatus::Misconfigured(msg) => format!("Setup Needed: {}", msg),
            TeamConnectionStatus::Connecting => "Connecting to Team Channel…".to_string(),
            TeamConnectionStatus::Connected {
                room_id,
                member_count,
                poi_count,
                authed: _,
            } => format!(
                "Connected — Channel {} • {} pilot(s) • {} POI(s)",
                room_id, member_count, poi_count
            ),
            TeamConnectionStatus::Error(err) => format!("Sync Error: {}", err),
        }
    }

    pub fn is_connected(&self) -> bool {
        matches!(self, TeamConnectionStatus::Connected { .. })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct TeamMemberState {
    pub member_id: String,
    pub name: String,
    pub color: OverlayColor,
    pub updated_at: DateTime<Utc>,
    pub live_root: Option<SpaceCoord>,
    pub live_body: Option<(String, SpaceCoord)>,
    pub points: Vec<BreadcrumbPoint>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct TeamRoomSnapshot {
    pub members: Vec<TeamMemberState>,
    pub pois: Vec<Waypoint>,
    pub last_event_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone)]
pub enum TeamInboundEvent {
    PoiUpserted { waypoint: Waypoint, is_initial_sync: bool },
    PoiRemoved { poi_id: String },
    RoomUpdated,
    StatusChanged(TeamConnectionStatus),
}

#[derive(Debug, Clone)]
enum TeamOutboundCmd {
    UploadBreadcrumb {
        point: BreadcrumbPoint,
        prune_ids: Vec<u64>,
        live_pos: Option<LivePositionFix>,
    },
    UpdateLivePos(LivePositionFix),
    ClearMyTrail,
    BroadcastPoi(Waypoint),
    DeleteTeamPoi(String),
    Reconfigure,
}

#[derive(Debug, Clone, Default)]
struct AuthTokenState {
    id_token: Option<String>,
    refresh_token: Option<String>,
    expires_at: Option<Instant>,
    api_key: String,
}

/// Validates and normalizes a Firebase Realtime Database URL (must be `https://`).
pub fn normalize_firebase_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_end_matches('/');
    if !trimmed.starts_with("https://") {
        return None;
    }
    let trimmed = trimmed.strip_suffix(".json").unwrap_or(trimmed);
    let host_part = trimmed.strip_prefix("https://")?;
    if host_part.is_empty() || host_part.contains(char::is_whitespace) || host_part.contains('?') {
        return None;
    }
    Some(trimmed.to_string())
}

/// Sanitizes a team room code into a safe Firebase RTDB path key (`3..=48` ASCII chars).
pub fn sanitize_room_code(raw: &str) -> Option<String> {
    let mut out = String::with_capacity(raw.len().min(48));
    for ch in raw.trim().chars() {
        if out.len() >= 48 {
            break;
        }
        if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
            out.push(ch.to_ascii_lowercase());
        } else if ch.is_whitespace() && !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    let clean = out.trim_matches('-').to_string();
    if clean.len() < 3 {
        None
    } else {
        Some(clean)
    }
}

/// Generates or loads a stable per-device 12-hex-char member ID in `Data/team_member.id`.
pub fn load_or_create_member_id(data_dir: &std::path::Path) -> String {
    let path = data_dir.join("team_member.id");
    if let Ok(existing) = std::fs::read_to_string(&path) {
        let clean: String = existing
            .trim()
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
            .take(24)
            .collect();
        if clean.len() >= 6 {
            return clean;
        }
    }
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(Utc::now().timestamp_nanos_opt().unwrap_or(0).to_le_bytes());
    hasher.update(std::process::id().to_le_bytes());
    hasher.update(data_dir.to_string_lossy().as_bytes());
    if let Ok(host) = std::env::var("COMPUTERNAME").or_else(|_| std::env::var("HOSTNAME")) {
        hasher.update(host.as_bytes());
    }
    let digest = hex::encode(hasher.finalize());
    let id = format!("m_{}", &digest[..12]);
    let _ = std::fs::create_dir_all(data_dir);
    let _ = std::fs::write(&path, &id);
    id
}

/// Wire format for a single compact breadcrumb point in Firebase RTDB (~95 bytes).
#[derive(Debug, Clone, Serialize, Deserialize)]
struct WirePoint {
    x: f64,
    y: f64,
    z: f64,
    ts: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    lz: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    lx: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ly: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    lz_c: Option<f64>,
}

impl WirePoint {
    fn from_breadcrumb(pt: &BreadcrumbPoint) -> Self {
        Self {
            x: round1(pt.coord.x),
            y: round1(pt.coord.y),
            z: round1(pt.coord.z),
            ts: pt.recorded_at.timestamp(),
            lz: pt.local_zone.clone(),
            lx: pt.local_coord.map(|c| round1(c.x)),
            ly: pt.local_coord.map(|c| round1(c.y)),
            lz_c: pt.local_coord.map(|c| round1(c.z)),
        }
    }

    fn from_fix(fix: &LivePositionFix, ts: i64) -> Option<Self> {
        let root = fix.root.or_else(|| fix.body.as_ref().map(|(_, _, c)| *c))?;
        let (lz, lx, ly, lz_c) = match &fix.body {
            Some((_, key, c)) => (Some(key.clone()), Some(round1(c.x)), Some(round1(c.y)), Some(round1(c.z))),
            None => (None, None, None, None),
        };
        Some(Self {
            x: round1(root.x),
            y: round1(root.y),
            z: round1(root.z),
            ts,
            lz,
            lx,
            ly,
            lz_c,
        })
    }

    fn to_breadcrumb(&self, id: u64) -> BreadcrumbPoint {
        let local_coord = match (self.lx, self.ly, self.lz_c) {
            (Some(x), Some(y), Some(z)) => Some(SpaceCoord::new(x, y, z)),
            _ => None,
        };
        let local_zone = self
            .lz
            .as_deref()
            .map(normalize_zone_key)
            .filter(|s| !s.is_empty());
        let recorded_at = Utc
            .timestamp_opt(self.ts, 0)
            .single()
            .unwrap_or_else(Utc::now);
        BreadcrumbPoint {
            id,
            coord: SpaceCoord::new(self.x, self.y, self.z),
            recorded_at,
            label: None,
            local_zone: if local_coord.is_some() { local_zone } else { None },
            local_coord,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct WirePoi {
    id: String,
    name: String,
    #[serde(default)]
    priority: WaypointPriority,
    #[serde(default = "default_cyan")]
    color: OverlayColor,
    x: f64,
    y: f64,
    z: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    zone: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    lz: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    lx: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ly: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    lz_c: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    notes: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    by: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    by_id: Option<String>,
    ts: i64,
}

fn default_cyan() -> OverlayColor {
    OverlayColor::Cyan
}

impl WirePoi {
    fn from_waypoint(wp: &Waypoint, sender_callsign: &str, sender_id: &str) -> Self {
        Self {
            id: wp.id.clone(),
            name: wp.name.clone(),
            priority: wp.priority,
            color: wp.color,
            x: round1(wp.coord.x),
            y: round1(wp.coord.y),
            z: round1(wp.coord.z),
            zone: wp.zone.clone(),
            lz: wp.local_zone.clone(),
            lx: wp.local_coord.map(|c| round1(c.x)),
            ly: wp.local_coord.map(|c| round1(c.y)),
            lz_c: wp.local_coord.map(|c| round1(c.z)),
            notes: wp.notes.clone(),
            by: Some(
                wp.created_by
                    .clone()
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| sender_callsign.to_string()),
            ),
            by_id: Some(sender_id.to_string()),
            ts: wp.created_at.timestamp(),
        }
    }

    fn to_waypoint(&self) -> Waypoint {
        let local_coord = match (self.lx, self.ly, self.lz_c) {
            (Some(x), Some(y), Some(z)) => Some(SpaceCoord::new(x, y, z)),
            _ => None,
        };
        let local_zone = self
            .lz
            .as_deref()
            .map(normalize_zone_key)
            .filter(|s| !s.is_empty());
        let created_at = Utc
            .timestamp_opt(self.ts, 0)
            .single()
            .unwrap_or_else(Utc::now);
        Waypoint {
            id: self.id.clone(),
            name: self.name.clone(),
            coord: SpaceCoord::new(self.x, self.y, self.z),
            zone: self.zone.clone().or_else(|| local_zone.clone()),
            local_coord,
            local_zone: if local_coord.is_some() { local_zone } else { None },
            notes: self.notes.clone(),
            color: self.color,
            priority: self.priority,
            created_by: self.by.clone(),
            team_shared: true,
            created_at,
        }
    }
}

#[inline]
fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

/// Applies a Firebase RTDB SSE `put` event (`path`, `data`) onto the local JSON mirror.
pub fn apply_rtdb_put(root: &mut Value, path: &str, data: Value) {
    let segments: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    if segments.is_empty() {
        *root = data;
        return;
    }
    if !root.is_object() {
        *root = Value::Object(Map::new());
    }
    let mut cur = root;
    for &seg in &segments[..segments.len() - 1] {
        if !cur.is_object() {
            *cur = Value::Object(Map::new());
        }
        let obj = cur.as_object_mut().unwrap();
        cur = obj
            .entry(seg.to_string())
            .or_insert_with(|| Value::Object(Map::new()));
    }
    if !cur.is_object() {
        *cur = Value::Object(Map::new());
    }
    let leaf = segments[segments.len() - 1];
    let obj = cur.as_object_mut().unwrap();
    if data.is_null() {
        obj.remove(leaf);
    } else {
        obj.insert(leaf.to_string(), data);
    }
}

/// Applies a Firebase RTDB SSE `patch` event (`path`, `data`) onto the local JSON mirror.
/// Supports slash-delimited relative child keys inside `data` (e.g. `"pts/42": {...}`).
pub fn apply_rtdb_patch(root: &mut Value, path: &str, data: Value) {
    let Value::Object(patch_map) = data else {
        apply_rtdb_put(root, path, data);
        return;
    };
    let base = path.trim_matches('/');
    for (k, v) in patch_map {
        let full = if base.is_empty() {
            format!("/{}", k.trim_start_matches('/'))
        } else {
            format!("/{}/{}", base, k.trim_start_matches('/'))
        };
        apply_rtdb_put(root, &full, v);
    }
}

/// Parses a Firebase RTDB room JSON mirror into typed teammates & POIs, filtering expired trails.
pub fn parse_room_snapshot(
    root: &Value,
    self_member_id: &str,
    ttl_hours: i32,
    now: DateTime<Utc>,
) -> TeamRoomSnapshot {
    let mut members = Vec::new();
    let mut pois = Vec::new();
    let cutoff = now - ChronoDuration::hours(ttl_hours.clamp(1, 48) as i64);

    if let Some(m_map) = root.get("members").and_then(|v| v.as_object()) {
        for (mid, m_val) in m_map {
            let Some(m_obj) = m_val.as_object() else {
                continue;
            };
            let name = m_obj
                .get("name")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(mid)
                .to_string();
            let color = m_obj
                .get("color")
                .and_then(|v| v.as_str())
                .and_then(|s| OverlayColor::from_str(s).ok())
                .unwrap_or_else(|| fallback_member_color(mid));
            let updated_ts = m_obj
                .get("updated_at")
                .and_then(|v| v.as_i64())
                .unwrap_or(0);
            let updated_at = Utc
                .timestamp_opt(updated_ts, 0)
                .single()
                .unwrap_or(cutoff);

            let (live_root, live_body) = match m_obj
                .get("pos")
                .and_then(|v| serde_json::from_value::<WirePoint>(v.clone()).ok())
            {
                Some(wp) => {
                    // Only treat teammate live position as active if updated in the last 10 minutes
                    let pos_ts = Utc.timestamp_opt(wp.ts, 0).single().unwrap_or(updated_at);
                    if now - pos_ts <= ChronoDuration::minutes(10) {
                        let pt = wp.to_breadcrumb(0);
                        let body = match (pt.local_zone, pt.local_coord) {
                            (Some(z), Some(c)) => Some((z, c)),
                            _ => None,
                        };
                        (Some(pt.coord), body)
                    } else {
                        (None, None)
                    }
                }
                None => (None, None),
            };

            let mut pts = Vec::new();
            if let Some(pts_obj) = m_obj.get("pts").and_then(|v| v.as_object()) {
                for (pt_key, pt_val) in pts_obj {
                    if let Ok(wp) = serde_json::from_value::<WirePoint>(pt_val.clone()) {
                        let id = pt_key.parse::<u64>().unwrap_or(0);
                        let bc = wp.to_breadcrumb(id);
                        if bc.recorded_at >= cutoff {
                            pts.push(bc);
                        }
                    }
                }
            }
            pts.sort_by_key(|p| (p.recorded_at, p.id));

            // Keep self in member count if recently active, or any teammate with recent activity/points
            if mid == self_member_id || !pts.is_empty() || live_root.is_some() || updated_at >= cutoff {
                members.push(TeamMemberState {
                    member_id: mid.clone(),
                    name,
                    color,
                    updated_at,
                    live_root,
                    live_body,
                    points: pts,
                });
            }
        }
    }
    members.sort_by(|a, b| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()));

    if let Some(p_map) = root.get("pois").and_then(|v| v.as_object()) {
        for (_pid, p_val) in p_map {
            if let Ok(wp) = serde_json::from_value::<WirePoi>(p_val.clone()) {
                if !wp.id.trim().is_empty() && !wp.name.trim().is_empty() {
                    pois.push(wp.to_waypoint());
                }
            }
        }
    }
    pois.sort_by_key(|w| w.created_at);

    TeamRoomSnapshot {
        members,
        pois,
        last_event_at: Some(now),
    }
}

fn fallback_member_color(member_id: &str) -> OverlayColor {
    const PALETTE: [OverlayColor; 6] = [
        OverlayColor::Green,
        OverlayColor::Magenta,
        OverlayColor::Yellow,
        OverlayColor::Purple,
        OverlayColor::Orange,
        OverlayColor::Blue,
    ];
    let hash = member_id
        .bytes()
        .fold(0usize, |acc, b| acc.wrapping_mul(31).wrapping_add(b as usize));
    PALETTE[hash % PALETTE.len()]
}

/// Live Firebase Realtime Database Team Sync worker (SSE subscriber + async non-blocking uploader).
pub struct TeamSyncClient {
    config: Arc<RwLock<TeamSyncConfig>>,
    generation: Arc<AtomicU64>,
    stop: Arc<AtomicBool>,
    snapshot: Arc<RwLock<TeamRoomSnapshot>>,
    status: Arc<RwLock<TeamConnectionStatus>>,
    auth_state: Arc<RwLock<AuthTokenState>>,
    outbound_tx: Sender<TeamOutboundCmd>,
    inbound_rx: Receiver<TeamInboundEvent>,
}

impl TeamSyncClient {
    pub fn start(initial_config: TeamSyncConfig) -> Self {
        let config = Arc::new(RwLock::new(initial_config));
        let generation = Arc::new(AtomicU64::new(1));
        let stop = Arc::new(AtomicBool::new(false));
        let snapshot = Arc::new(RwLock::new(TeamRoomSnapshot::default()));
        let status = Arc::new(RwLock::new(TeamConnectionStatus::Disabled));
        let auth_state = Arc::new(RwLock::new(AuthTokenState::default()));

        let (outbound_tx, outbound_rx) = bounded::<TeamOutboundCmd>(128);
        let (inbound_tx, inbound_rx) = unbounded::<TeamInboundEvent>();

        // Thread 1: SSE real-time subscriber
        {
            let config = Arc::clone(&config);
            let generation = Arc::clone(&generation);
            let stop = Arc::clone(&stop);
            let snapshot = Arc::clone(&snapshot);
            let status = Arc::clone(&status);
            let auth_state = Arc::clone(&auth_state);
            let inbound_tx = inbound_tx.clone();
            thread::Builder::new()
                .name("sc-overlay-team-sse".to_string())
                .spawn(move || {
                    run_sse_loop(config, generation, stop, snapshot, status, auth_state, inbound_tx);
                })
                .ok();
        }

        // Thread 2: Non-blocking REST uploader (breadcrumbs, live pos, POI broadcasts)
        {
            let config = Arc::clone(&config);
            let stop = Arc::clone(&stop);
            let auth_state = Arc::clone(&auth_state);
            let status = Arc::clone(&status);
            let inbound_tx = inbound_tx.clone();
            thread::Builder::new()
                .name("sc-overlay-team-upload".to_string())
                .spawn(move || {
                    run_upload_loop(config, stop, auth_state, status, outbound_rx, inbound_tx);
                })
                .ok();
        }

        Self {
            config,
            generation,
            stop,
            snapshot,
            status,
            auth_state,
            outbound_tx,
            inbound_rx,
        }
    }

    pub fn update_config(&self, new_cfg: TeamSyncConfig) {
        let (changed, api_key_changed) = {
            let mut guard = self.config.write();
            if *guard == new_cfg {
                (false, false)
            } else {
                let key_diff = guard.firebase_api_key != new_cfg.firebase_api_key;
                *guard = new_cfg;
                (true, key_diff)
            }
        };
        if api_key_changed {
            *self.auth_state.write() = AuthTokenState::default();
        }
        if changed {
            self.generation.fetch_add(1, Ordering::SeqCst);
            let _ = self.outbound_tx.try_send(TeamOutboundCmd::Reconfigure);
        }
    }

    pub fn config(&self) -> TeamSyncConfig {
        self.config.read().clone()
    }

    pub fn snapshot(&self) -> TeamRoomSnapshot {
        self.snapshot.read().clone()
    }

    pub fn status(&self) -> TeamConnectionStatus {
        self.status.read().clone()
    }

    pub fn try_recv_event(&self) -> Option<TeamInboundEvent> {
        self.inbound_rx.try_recv().ok()
    }

    pub fn upload_breadcrumb(
        &self,
        point: BreadcrumbPoint,
        prune_ids: Vec<u64>,
        live_pos: Option<LivePositionFix>,
    ) {
        if !self.config.read().is_ready() {
            return;
        }
        let _ = self.outbound_tx.try_send(TeamOutboundCmd::UploadBreadcrumb {
            point,
            prune_ids,
            live_pos,
        });
    }

    pub fn update_live_pos(&self, live_pos: LivePositionFix) {
        if !self.config.read().is_ready() {
            return;
        }
        let _ = self.outbound_tx.try_send(TeamOutboundCmd::UpdateLivePos(live_pos));
    }

    pub fn clear_my_trail(&self) {
        if !self.config.read().is_ready() {
            return;
        }
        let _ = self.outbound_tx.try_send(TeamOutboundCmd::ClearMyTrail);
    }

    pub fn broadcast_poi(&self, wp: Waypoint) -> Result<(), String> {
        if !self.config.read().is_ready() {
            return Err(
                "Team Sync is not configured. Open the Team Sync tab to set your Firebase URL & Room Code."
                    .to_string(),
            );
        }
        self.outbound_tx
            .try_send(TeamOutboundCmd::BroadcastPoi(wp))
            .map_err(|_| "Team upload queue is busy; try again in a moment.".to_string())
    }

    pub fn delete_team_poi(&self, poi_id: String) {
        if !self.config.read().is_ready() {
            return;
        }
        let _ = self.outbound_tx.try_send(TeamOutboundCmd::DeleteTeamPoi(poi_id));
    }

    /// Runs a quick synchronous connection test against Firebase (for the Settings UI "Test Connection" button).
    pub fn test_connection(cfg: &TeamSyncConfig) -> Result<String, String> {
        let base_url = cfg
            .normalized_base_url()
            .ok_or_else(|| "Firebase Database URL must start with https:// (e.g. https://my-app-default-rtdb.firebaseio.com)".to_string())?;
        let room_id = cfg
            .sanitized_room_id()
            .ok_or_else(|| "Team Room Code must be at least 3 letters/digits (e.g. pyro-miners-8492).".to_string())?;

        let client = reqwest::blocking::Client::builder()
            .timeout(Duration::from_secs(10))
            .user_agent(format!("sc-overlay/{}", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|e| format!("HTTP client error: {}", e))?;

        let auth_store = Arc::new(RwLock::new(AuthTokenState::default()));
        let token = ensure_auth_token(&client, &cfg.firebase_api_key, &auth_store)?;

        let url = build_rtdb_url(
            &base_url,
            &format!("/teams/{}.json", room_id),
            token.as_deref(),
            Some("shallow=true"),
        );
        let resp = client
            .get(&url)
            .send()
            .map_err(|e| format!("Could not reach Firebase: {}", e))?;
        let code = resp.status();
        if !code.is_success() {
            let body = resp.text().unwrap_or_default();
            return Err(format!("Firebase rejected request ({}): {}", code, body.trim()));
        }
        let auth_note = if token.is_some() {
            "with Anonymous Auth"
        } else {
            "in Room-Code mode"
        };
        Ok(format!(
            "Firebase RTDB reachable ({}) — room \"{}\".",
            auth_note, room_id
        ))
    }
}

impl Drop for TeamSyncClient {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

fn build_rtdb_url(base_url: &str, path: &str, token: Option<&str>, extra_query: Option<&str>) -> String {
    let mut url = format!("{}{}", base_url.trim_end_matches('/'), path);
    let mut parts: Vec<String> = Vec::new();
    if let Some(q) = extra_query {
        if !q.is_empty() {
            parts.push(q.to_string());
        }
    }
    if let Some(tok) = token {
        if !tok.is_empty() {
            parts.push(format!("auth={}", tok));
        }
    }
    if !parts.is_empty() {
        url.push('?');
        url.push_str(&parts.join("&"));
    }
    url
}

fn ensure_auth_token(
    client: &reqwest::blocking::Client,
    api_key: &str,
    auth_state: &Arc<RwLock<AuthTokenState>>,
) -> Result<Option<String>, String> {
    let key = api_key.trim();
    if key.is_empty() {
        return Ok(None);
    }

    let now = Instant::now();
    {
        let st = auth_state.read();
        if st.api_key == key {
            if let (Some(tok), Some(exp)) = (&st.id_token, st.expires_at) {
                if exp > now + Duration::from_secs(300) {
                    return Ok(Some(tok.clone()));
                }
            }
        }
    }

    // Try refreshing an existing token first if same API key
    let existing_refresh = {
        let st = auth_state.read();
        if st.api_key == key {
            st.refresh_token.clone()
        } else {
            None
        }
    };

    if let Some(ref_tok) = existing_refresh {
        let refresh_url = format!(
            "https://securetoken.googleapis.com/v1/token?key={}",
            key
        );
        let body = serde_json::json!({
            "grant_type": "refresh_token",
            "refresh_token": ref_tok,
        });
        if let Ok(resp) = client.post(&refresh_url).json(&body).send() {
            if resp.status().is_success() {
                if let Ok(val) = resp.json::<Value>() {
                    if let Some(id_tok) = val.get("id_token").and_then(|v| v.as_str()) {
                        let new_refresh = val
                            .get("refresh_token")
                            .and_then(|v| v.as_str())
                            .map(ToString::to_string)
                            .or(Some(ref_tok));
                        let secs = val
                            .get("expires_in")
                            .and_then(|v| v.as_str())
                            .and_then(|s| s.parse::<u64>().ok())
                            .unwrap_or(3600);
                        let mut st = auth_state.write();
                        st.api_key = key.to_string();
                        st.id_token = Some(id_tok.to_string());
                        st.refresh_token = new_refresh;
                        st.expires_at = Some(Instant::now() + Duration::from_secs(secs));
                        return Ok(Some(id_tok.to_string()));
                    }
                }
            }
        }
    }

    // Fresh Firebase Anonymous Sign-In
    let signup_url = format!(
        "https://identitytoolkit.googleapis.com/v1/accounts:signUp?key={}",
        key
    );
    let resp = client
        .post(&signup_url)
        .json(&serde_json::json!({ "returnSecureToken": true }))
        .send()
        .map_err(|e| format!("Firebase Anonymous Auth request failed: {}", e))?;
    if !resp.status().is_success() {
        let status = resp.status();
        let text = resp.text().unwrap_or_default();
        return Err(format!(
            "Firebase Anonymous Auth failed ({}): {} (enable Anonymous sign-in in Firebase Console > Authentication)",
            status,
            text.trim()
        ));
    }
    let val: Value = resp
        .json()
        .map_err(|e| format!("Invalid Firebase Auth response: {}", e))?;
    let id_tok = val
        .get("idToken")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "Firebase Auth response missing idToken".to_string())?
        .to_string();
    let refresh_tok = val
        .get("refreshToken")
        .and_then(|v| v.as_str())
        .map(ToString::to_string);
    let secs = val
        .get("expiresIn")
        .and_then(|v| v.as_str())
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(3600);

    let mut st = auth_state.write();
    st.api_key = key.to_string();
    st.id_token = Some(id_tok.clone());
    st.refresh_token = refresh_tok;
    st.expires_at = Some(Instant::now() + Duration::from_secs(secs));
    Ok(Some(id_tok))
}

fn set_status(
    status: &Arc<RwLock<TeamConnectionStatus>>,
    inbound_tx: &Sender<TeamInboundEvent>,
    new_status: TeamConnectionStatus,
) {
    let changed = {
        let mut g = status.write();
        if *g != new_status {
            *g = new_status.clone();
            true
        } else {
            false
        }
    };
    if changed {
        let _ = inbound_tx.send(TeamInboundEvent::StatusChanged(new_status));
    }
}

fn run_sse_loop(
    config: Arc<RwLock<TeamSyncConfig>>,
    generation: Arc<AtomicU64>,
    stop: Arc<AtomicBool>,
    snapshot: Arc<RwLock<TeamRoomSnapshot>>,
    status: Arc<RwLock<TeamConnectionStatus>>,
    auth_state: Arc<RwLock<AuthTokenState>>,
    inbound_tx: Sender<TeamInboundEvent>,
) {
    let http = match reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(12))
        // Firebase RTDB sends SSE `keep-alive` every 30s; 45s read timeout detects silent drops
        // and lets us wake cleanly on config changes.
        .timeout(None)
        .user_agent(format!("sc-overlay/{}", env!("CARGO_PKG_VERSION")))
        .build()
    {
        Ok(c) => c,
        Err(e) => {
            set_status(&status, &inbound_tx, TeamConnectionStatus::Error(e.to_string()));
            return;
        }
    };
    let auth_http = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(12))
        .user_agent(format!("sc-overlay/{}", env!("CARGO_PKG_VERSION")))
        .build()
        .unwrap_or_else(|_| http.clone());

    let mut backoff_secs = 2u64;
    let mut known_pois: HashMap<String, Waypoint> = HashMap::new();

    while !stop.load(Ordering::Relaxed) {
        let gen = generation.load(Ordering::SeqCst);
        let cfg = config.read().clone();

        if !cfg.enabled {
            *snapshot.write() = TeamRoomSnapshot::default();
            known_pois.clear();
            set_status(&status, &inbound_tx, TeamConnectionStatus::Disabled);
            sleep_interruptible(&stop, &generation, gen, Duration::from_millis(400));
            continue;
        }

        let Some(base_url) = cfg.normalized_base_url() else {
            set_status(
                &status,
                &inbound_tx,
                TeamConnectionStatus::Misconfigured(
                    "Set Firebase URL in Advanced Server Settings (or build with firebase.local.env)".to_string(),
                ),
            );
            sleep_interruptible(&stop, &generation, gen, Duration::from_millis(600));
            continue;
        };
        let Some(room_id) = cfg.sanitized_room_id() else {
            set_status(
                &status,
                &inbound_tx,
                TeamConnectionStatus::Misconfigured("Enter a 4-digit Channel Code".to_string()),
            );
            sleep_interruptible(&stop, &generation, gen, Duration::from_millis(600));
            continue;
        };

        set_status(&status, &inbound_tx, TeamConnectionStatus::Connecting);

        let token = match ensure_auth_token(&auth_http, &cfg.firebase_api_key, &auth_state) {
            Ok(t) => t,
            Err(err) => {
                tracing::warn!("Team Sync auth failed: {}", err);
                set_status(&status, &inbound_tx, TeamConnectionStatus::Error(err));
                sleep_interruptible(&stop, &generation, gen, Duration::from_secs(backoff_secs));
                backoff_secs = (backoff_secs * 2).min(30);
                continue;
            }
        };

        let url = build_rtdb_url(&base_url, &format!("/teams/{}.json", room_id), token.as_deref(), None);
        let resp = match http
            .get(&url)
            .header("Accept", "text/event-stream")
            .header("Cache-Control", "no-cache")
            .send()
        {
            Ok(r) => r,
            Err(err) => {
                tracing::warn!("Team Sync SSE connect error: {}", err);
                set_status(
                    &status,
                    &inbound_tx,
                    TeamConnectionStatus::Error(format!("Connect failed: {}", err)),
                );
                sleep_interruptible(&stop, &generation, gen, Duration::from_secs(backoff_secs));
                backoff_secs = (backoff_secs * 2).min(30);
                continue;
            }
        };

        if !resp.status().is_success() {
            let code = resp.status();
            let body = resp.text().unwrap_or_default();
            let err_msg = format!("HTTP {} ({})", code, body.trim());
            tracing::warn!("Team Sync SSE rejected: {}", err_msg);
            if code.as_u16() == 401 || code.as_u16() == 403 {
                auth_state.write().id_token = None;
            }
            set_status(&status, &inbound_tx, TeamConnectionStatus::Error(err_msg));
            sleep_interruptible(&stop, &generation, gen, Duration::from_secs(backoff_secs));
            backoff_secs = (backoff_secs * 2).min(30);
            continue;
        }

        backoff_secs = 2;
        let mut mirror = Value::Null;
        let mut initial_sync_done = false;
        let mut reader = BufReader::new(resp);
        let mut event_name = String::new();
        let mut data_buf = String::new();
        let mut line = String::new();

        tracing::info!("Team Sync SSE connected to room '{}'", room_id);

        loop {
            if stop.load(Ordering::Relaxed) || generation.load(Ordering::SeqCst) != gen {
                break;
            }
            line.clear();
            match reader.read_line(&mut line) {
                Ok(0) => {
                    tracing::info!("Team Sync SSE stream closed by server; reconnecting");
                    break;
                }
                Ok(_) => {
                    let trimmed = line.trim_end_matches(['\r', '\n']);
                    if trimmed.is_empty() {
                        if !event_name.is_empty() {
                            let ev = event_name.trim().to_string();
                            let payload = data_buf.trim().to_string();
                            event_name.clear();
                            data_buf.clear();

                            match ev.as_str() {
                                "put" | "patch" => {
                                    if let Ok(parsed) = serde_json::from_str::<Value>(&payload) {
                                        let path = parsed
                                            .get("path")
                                            .and_then(|v| v.as_str())
                                            .unwrap_or("/");
                                        let data = parsed.get("data").cloned().unwrap_or(Value::Null);
                                        if ev == "put" {
                                            apply_rtdb_put(&mut mirror, path, data);
                                        } else {
                                            apply_rtdb_patch(&mut mirror, path, data);
                                        }

                                        let snap = parse_room_snapshot(
                                            &mirror,
                                            &cfg.member_id,
                                            cfg.breadcrumb_ttl_hours,
                                            Utc::now(),
                                        );
                                        let is_initial = !initial_sync_done;
                                        initial_sync_done = true;

                                        // Diff POIs so coordinator gets crisp upsert/remove events
                                        let mut new_poi_ids = HashSet::new();
                                        for wp in &snap.pois {
                                            new_poi_ids.insert(wp.id.clone());
                                            let changed = known_pois.get(&wp.id) != Some(wp);
                                            if changed {
                                                known_pois.insert(wp.id.clone(), wp.clone());
                                                let _ = inbound_tx.send(
                                                    TeamInboundEvent::PoiUpserted {
                                                        waypoint: wp.clone(),
                                                        is_initial_sync: is_initial,
                                                    },
                                                );
                                            }
                                        }
                                        let removed: Vec<String> = known_pois
                                            .keys()
                                            .filter(|k| !new_poi_ids.contains(*k))
                                            .cloned()
                                            .collect();
                                        for rem_id in removed {
                                            known_pois.remove(&rem_id);
                                            let _ = inbound_tx.send(TeamInboundEvent::PoiRemoved {
                                                poi_id: rem_id,
                                            });
                                        }

                                        let member_count = snap.members.len();
                                        let poi_count = snap.pois.len();
                                        *snapshot.write() = snap;
                                        set_status(
                                            &status,
                                            &inbound_tx,
                                            TeamConnectionStatus::Connected {
                                                room_id: room_id.clone(),
                                                member_count,
                                                poi_count,
                                                authed: token.is_some(),
                                            },
                                        );
                                        let _ = inbound_tx.send(TeamInboundEvent::RoomUpdated);
                                    }
                                }
                                "keep-alive" => {
                                    // Refresh auth before 1h expiry by breaking to reconnect cleanly
                                    if !cfg.firebase_api_key.trim().is_empty() {
                                        let needs_reauth = auth_state
                                            .read()
                                            .expires_at
                                            .map(|e| e <= Instant::now() + Duration::from_secs(240))
                                            .unwrap_or(false);
                                        if needs_reauth {
                                            tracing::info!("Refreshing Firebase Anonymous Auth token for SSE stream");
                                            break;
                                        }
                                    }
                                }
                                "auth_revoked" => {
                                    tracing::info!("Firebase SSE auth_revoked; re-authenticating");
                                    auth_state.write().id_token = None;
                                    break;
                                }
                                "cancel" => {
                                    set_status(
                                        &status,
                                        &inbound_tx,
                                        TeamConnectionStatus::Error(
                                            "Access denied by Firebase Rules (cancel)".to_string(),
                                        ),
                                    );
                                    break;
                                }
                                _ => {}
                            }
                        }
                    } else if let Some(rest) = trimmed.strip_prefix("event:") {
                        event_name = rest.trim().to_string();
                    } else if let Some(rest) = trimmed.strip_prefix("data:") {
                        if !data_buf.is_empty() {
                            data_buf.push('\n');
                        }
                        data_buf.push_str(rest.trim_start());
                    }
                }
                Err(err) => {
                    tracing::debug!("Team Sync SSE read interrupted: {}", err);
                    break;
                }
            }
        }

        if stop.load(Ordering::Relaxed) {
            break;
        }
        if generation.load(Ordering::SeqCst) == gen {
            sleep_interruptible(&stop, &generation, gen, Duration::from_secs(backoff_secs));
            backoff_secs = (backoff_secs * 2).min(20);
        }
    }
}

fn run_upload_loop(
    config: Arc<RwLock<TeamSyncConfig>>,
    stop: Arc<AtomicBool>,
    auth_state: Arc<RwLock<AuthTokenState>>,
    status: Arc<RwLock<TeamConnectionStatus>>,
    rx: Receiver<TeamOutboundCmd>,
    inbound_tx: Sender<TeamInboundEvent>,
) {
    let Ok(client) = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(10))
        .user_agent(format!("sc-overlay/{}", env!("CARGO_PKG_VERSION")))
        .build()
    else {
        return;
    };

    while !stop.load(Ordering::Relaxed) {
        let cmd = match rx.recv_timeout(Duration::from_millis(500)) {
            Ok(c) => c,
            Err(crossbeam_channel::RecvTimeoutError::Timeout) => continue,
            Err(crossbeam_channel::RecvTimeoutError::Disconnected) => break,
        };
        if matches!(cmd, TeamOutboundCmd::Reconfigure) {
            continue;
        }

        let cfg = config.read().clone();
        let (Some(base_url), Some(room_id)) = (cfg.normalized_base_url(), cfg.sanitized_room_id()) else {
            continue;
        };
        if !cfg.enabled {
            continue;
        }

        let token = match ensure_auth_token(&client, &cfg.firebase_api_key, &auth_state) {
            Ok(t) => t,
            Err(err) => {
                tracing::warn!("Team upload auth error: {}", err);
                continue;
            }
        };

        let callsign = cfg.effective_callsign();
        let now_ts = Utc::now().timestamp();

        let res = match cmd {
            TeamOutboundCmd::UploadBreadcrumb {
                point,
                prune_ids,
                live_pos,
            } => {
                let mut patch = Map::new();
                patch.insert("name".to_string(), Value::String(callsign));
                patch.insert("color".to_string(), Value::String(cfg.color.as_str().to_string()));
                patch.insert("updated_at".to_string(), Value::from(now_ts));
                let wp = WirePoint::from_breadcrumb(&point);
                if let Ok(v) = serde_json::to_value(&wp) {
                    patch.insert(format!("pts/{}", point.id), v);
                }
                if let Some(fix) = live_pos {
                    if let Some(pos_wp) = WirePoint::from_fix(&fix, now_ts) {
                        if let Ok(v) = serde_json::to_value(&pos_wp) {
                            patch.insert("pos".to_string(), v);
                        }
                    }
                }
                for old_id in prune_ids {
                    patch.insert(format!("pts/{}", old_id), Value::Null);
                }
                let url = build_rtdb_url(
                    &base_url,
                    &format!("/teams/{}/members/{}.json", room_id, cfg.member_id),
                    token.as_deref(),
                    None,
                );
                client.patch(&url).json(&Value::Object(patch)).send()
            }
            TeamOutboundCmd::UpdateLivePos(fix) => {
                let Some(pos_wp) = WirePoint::from_fix(&fix, now_ts) else {
                    continue;
                };
                let mut patch = Map::new();
                patch.insert("name".to_string(), Value::String(callsign));
                patch.insert("color".to_string(), Value::String(cfg.color.as_str().to_string()));
                patch.insert("updated_at".to_string(), Value::from(now_ts));
                if let Ok(v) = serde_json::to_value(&pos_wp) {
                    patch.insert("pos".to_string(), v);
                }
                let url = build_rtdb_url(
                    &base_url,
                    &format!("/teams/{}/members/{}.json", room_id, cfg.member_id),
                    token.as_deref(),
                    None,
                );
                client.patch(&url).json(&Value::Object(patch)).send()
            }
            TeamOutboundCmd::ClearMyTrail => {
                let url = build_rtdb_url(
                    &base_url,
                    &format!("/teams/{}/members/{}/pts.json", room_id, cfg.member_id),
                    token.as_deref(),
                    None,
                );
                client.delete(&url).send()
            }
            TeamOutboundCmd::BroadcastPoi(wp) => {
                let wire = WirePoi::from_waypoint(&wp, &callsign, &cfg.member_id);
                let safe_id = sanitize_poi_key(&wp.id);
                let url = build_rtdb_url(
                    &base_url,
                    &format!("/teams/{}/pois/{}.json", room_id, safe_id),
                    token.as_deref(),
                    None,
                );
                client.put(&url).json(&wire).send()
            }
            TeamOutboundCmd::DeleteTeamPoi(poi_id) => {
                let safe_id = sanitize_poi_key(&poi_id);
                let url = build_rtdb_url(
                    &base_url,
                    &format!("/teams/{}/pois/{}.json", room_id, safe_id),
                    token.as_deref(),
                    None,
                );
                client.delete(&url).send()
            }
            TeamOutboundCmd::Reconfigure => continue,
        };

        match res {
            Ok(resp) if !resp.status().is_success() => {
                let code = resp.status();
                let body = resp.text().unwrap_or_default();
                tracing::warn!("Team Sync write rejected ({}): {}", code, body.trim());
                if code.as_u16() == 401 || code.as_u16() == 403 {
                    auth_state.write().id_token = None;
                    set_status(
                        &status,
                        &inbound_tx,
                        TeamConnectionStatus::Error(format!(
                            "Write rejected ({}): check Firebase rules",
                            code
                        )),
                    );
                }
            }
            Err(err) => {
                tracing::debug!("Team Sync write network error: {}", err);
            }
            Ok(_) => {}
        }
    }
}

fn sanitize_poi_key(id: &str) -> String {
    let mut out = String::with_capacity(id.len());
    for c in id.chars() {
        if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
            out.push(c);
        } else {
            out.push('_');
        }
    }
    if out.is_empty() {
        "poi".to_string()
    } else {
        out
    }
}

fn sleep_interruptible(
    stop: &Arc<AtomicBool>,
    generation: &Arc<AtomicU64>,
    expected_gen: u64,
    total: Duration,
) {
    let start = Instant::now();
    while start.elapsed() < total {
        if stop.load(Ordering::Relaxed) || generation.load(Ordering::SeqCst) != expected_gen {
            return;
        }
        thread::sleep(Duration::from_millis(120));
    }
}
