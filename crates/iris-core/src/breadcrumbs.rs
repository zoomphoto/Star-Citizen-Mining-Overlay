use crate::config::AtomicFile;
use crate::models::{
    BreadcrumbOverlayInfo, BreadcrumbRenderPoint, OverlayColor, ProximityZone,
    TeamBreadcrumbRenderTrail,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

/// Parsed multi-frame telemetry from Star Citizen's top-right `r_DisplayInfo 2/3` HUD.
#[derive(Debug, Clone, PartialEq)]
pub struct DisplayInfoTelemetry {
    /// Solar-system global coordinates (`Zone: Root Pos:` / `Zone: solarsystem_... Pos:`)
    /// plus whether both lines agreed within 5 km.
    pub root: Option<(SpaceCoord, bool)>,
    /// Innermost rotating planet/moon container (`display_name`, `normalized_key`, `coord_m`),
    /// e.g. `("Hurston", "hurston", SpaceCoord)` or `("pyr06", "pyro6", SpaceCoord)` — stationary
    /// relative to that planet/moon & its orbital stations.
    pub body: Option<(String, String, SpaceCoord)>,
    /// Planetary-scale local coordinates whose zone label was truncated by OCR to a generic
    /// Object Container prefix (e.g. `"OOC"` or `"OOC Stanton"`). Used only to preserve continuity
    /// of an already-locked body or confirm a pending concrete body — never persisted as `"ooc"`.
    pub body_ambiguous: Option<SpaceCoord>,
    /// Most specific human-readable zone label seen (for display/tagging).
    pub display_zone: Option<String>,
}

/// Result of resolving a Star Citizen planetary/moon `Zone:` label into a canonical body key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BodyZoneResolution {
    /// Concrete celestial body (`display`, `key`), e.g. `("Hurston", "hurston")`.
    Concrete { display: String, key: String },
    /// Generic/truncated Object Container prefix (e.g. `"OOC"`, `"OOC Stanton"`).
    Ambiguous,
    /// Not a valid celestial body label.
    Invalid,
}

struct KnownCelestialBody {
    key: &'static str,
    display: &'static str,
    /// Distinctive >= 4-5 char body names and common OCR truncations/misreads.
    long_names: &'static [&'static str],
    /// Short body names matched only as exact whole tokens to prevent false substring hits.
    exact_tokens: &'static [&'static str],
    /// System + orbital index codes (e.g. `"stanton1"`, `"stanton2b"`, `"pyro6"`).
    codes: &'static [&'static str],
    /// When input is a single shorthand token without `"ooc"` (like `"pyr06"`), keep raw display.
    preserve_single_token_display: bool,
}

/// Known Star Citizen celestial bodies across Stanton, Pyro, and Nyx.
/// Moons MUST appear before their parent planets so codes like `stanton1a` / `pyro5a`
/// match before `stanton1` / `pyro5`.
const KNOWN_CELESTIAL_BODIES: &[KnownCelestialBody] = &[
    // Stanton I (Hurston) & moons
    KnownCelestialBody {
        key: "ariel",
        display: "Ariel",
        long_names: &["ariel"],
        exact_tokens: &["arie"],
        codes: &["stanton1a"],
        preserve_single_token_display: false,
    },
    KnownCelestialBody {
        key: "aberdeen",
        display: "Aberdeen",
        long_names: &["aberdeen", "aberdee", "aberden"],
        exact_tokens: &[],
        codes: &["stanton1b"],
        preserve_single_token_display: false,
    },
    KnownCelestialBody {
        key: "magda",
        display: "Magda",
        long_names: &["magda"],
        exact_tokens: &["magd"],
        codes: &["stanton1c"],
        preserve_single_token_display: false,
    },
    KnownCelestialBody {
        key: "ita",
        display: "Ita",
        long_names: &[],
        exact_tokens: &["ita"],
        codes: &["stanton1d"],
        preserve_single_token_display: false,
    },
    KnownCelestialBody {
        key: "hurston",
        display: "Hurston",
        long_names: &["hurston", "hursto", "hurstn", "hurstan", "hursion"],
        exact_tokens: &[],
        codes: &["stanton1"],
        preserve_single_token_display: false,
    },
    // Stanton II (Crusader) & moons
    KnownCelestialBody {
        key: "cellin",
        display: "Cellin",
        long_names: &["cellin", "celli", "celin"],
        exact_tokens: &[],
        codes: &["stanton2a"],
        preserve_single_token_display: false,
    },
    KnownCelestialBody {
        key: "daymar",
        display: "Daymar",
        long_names: &["daymar", "dayma", "daymer"],
        exact_tokens: &[],
        codes: &["stanton2b"],
        preserve_single_token_display: false,
    },
    KnownCelestialBody {
        key: "yela",
        display: "Yela",
        long_names: &[],
        exact_tokens: &["yela"],
        codes: &["stanton2c"],
        preserve_single_token_display: false,
    },
    KnownCelestialBody {
        key: "crusader",
        display: "Crusader",
        long_names: &["crusader", "crusade", "crusadr"],
        exact_tokens: &[],
        codes: &["stanton2"],
        preserve_single_token_display: false,
    },
    // Stanton III (ArcCorp) & moons
    KnownCelestialBody {
        key: "lyria",
        display: "Lyria",
        long_names: &["lyria", "lyri"],
        exact_tokens: &[],
        codes: &["stanton3a"],
        preserve_single_token_display: false,
    },
    KnownCelestialBody {
        key: "wala",
        display: "Wala",
        long_names: &[],
        exact_tokens: &["wala"],
        codes: &["stanton3b"],
        preserve_single_token_display: false,
    },
    KnownCelestialBody {
        key: "arccorp",
        display: "ArcCorp",
        long_names: &["arccorp", "arccor", "arcorp"],
        exact_tokens: &[],
        codes: &["stanton3"],
        preserve_single_token_display: false,
    },
    // Stanton IV (microTech) & moons
    KnownCelestialBody {
        key: "calliope",
        display: "Calliope",
        long_names: &["calliope", "calliop", "caliope"],
        exact_tokens: &[],
        codes: &["stanton4a"],
        preserve_single_token_display: false,
    },
    KnownCelestialBody {
        key: "clio",
        display: "Clio",
        long_names: &[],
        exact_tokens: &["clio"],
        codes: &["stanton4b"],
        preserve_single_token_display: false,
    },
    KnownCelestialBody {
        key: "euterpe",
        display: "Euterpe",
        long_names: &["euterpe", "euterp"],
        exact_tokens: &[],
        codes: &["stanton4c"],
        preserve_single_token_display: false,
    },
    KnownCelestialBody {
        key: "microtech",
        display: "microTech",
        long_names: &["microtech", "microtec", "mlcrotech", "mlcrotec"],
        exact_tokens: &[],
        codes: &["stanton4"],
        preserve_single_token_display: false,
    },
    // Pyro V moons (must precede Pyro V)
    KnownCelestialBody {
        key: "pyro5a",
        display: "Ignis",
        long_names: &["ignis"],
        exact_tokens: &[],
        codes: &["pyro5a"],
        preserve_single_token_display: true,
    },
    KnownCelestialBody {
        key: "pyro5b",
        display: "Vatra",
        long_names: &["vatra"],
        exact_tokens: &[],
        codes: &["pyro5b"],
        preserve_single_token_display: true,
    },
    KnownCelestialBody {
        key: "pyro5c",
        display: "Adir",
        long_names: &[],
        exact_tokens: &["adir"],
        codes: &["pyro5c"],
        preserve_single_token_display: true,
    },
    KnownCelestialBody {
        key: "pyro5d",
        display: "Fairo",
        long_names: &["fairo"],
        exact_tokens: &[],
        codes: &["pyro5d"],
        preserve_single_token_display: true,
    },
    KnownCelestialBody {
        key: "pyro5e",
        display: "Fuego",
        long_names: &["fuego"],
        exact_tokens: &[],
        codes: &["pyro5e"],
        preserve_single_token_display: true,
    },
    KnownCelestialBody {
        key: "pyro5f",
        display: "Vuur",
        long_names: &[],
        exact_tokens: &["vuur"],
        codes: &["pyro5f"],
        preserve_single_token_display: true,
    },
    // Pyro planets
    KnownCelestialBody {
        key: "pyro1",
        display: "Pyro I",
        long_names: &[],
        exact_tokens: &[],
        codes: &["pyro1"],
        preserve_single_token_display: true,
    },
    KnownCelestialBody {
        key: "pyro2",
        display: "Monox",
        long_names: &["monox"],
        exact_tokens: &[],
        codes: &["pyro2"],
        preserve_single_token_display: true,
    },
    KnownCelestialBody {
        key: "pyro3",
        display: "Bloom",
        long_names: &["bloom"],
        exact_tokens: &[],
        codes: &["pyro3"],
        preserve_single_token_display: true,
    },
    KnownCelestialBody {
        key: "pyro4",
        display: "Pyro IV",
        long_names: &["pyroiv"],
        exact_tokens: &[],
        codes: &["pyro4"],
        preserve_single_token_display: true,
    },
    KnownCelestialBody {
        key: "pyro5",
        display: "Pyro V",
        long_names: &["pyrov"],
        exact_tokens: &[],
        codes: &["pyro5"],
        preserve_single_token_display: true,
    },
    KnownCelestialBody {
        key: "pyro6",
        display: "Terminus",
        long_names: &["terminus", "terminu"],
        exact_tokens: &[],
        codes: &["pyro6"],
        preserve_single_token_display: true,
    },
    // Nyx system
    KnownCelestialBody {
        key: "delamar",
        display: "Delamar",
        long_names: &["delamar", "delama"],
        exact_tokens: &[],
        codes: &["nyxdelamar", "nyx1delamar"],
        preserve_single_token_display: false,
    },
    KnownCelestialBody {
        key: "nyx1",
        display: "Nyx I",
        long_names: &[],
        exact_tokens: &[],
        codes: &["nyx1"],
        preserve_single_token_display: true,
    },
    KnownCelestialBody {
        key: "nyx2",
        display: "Nyx II",
        long_names: &[],
        exact_tokens: &[],
        codes: &["nyx2"],
        preserve_single_token_display: true,
    },
    KnownCelestialBody {
        key: "nyx3",
        display: "Nyx III",
        long_names: &[],
        exact_tokens: &[],
        codes: &["nyx3"],
        preserve_single_token_display: true,
    },
];

fn fold_ocr_alnum(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() {
            let lower = ch.to_ascii_lowercase();
            if lower == '0' {
                out.push('o');
            } else {
                out.push(lower);
            }
        }
    }
    out
}

/// Checks whether `code` appears in `haystack` without being immediately followed by an ASCII
/// letter when `code` ends with a digit (so `"stanton1"` does not match inside `"stanton1a"`).
fn contains_body_code(haystack: &str, code: &str) -> bool {
    let ends_digit = code.as_bytes().last().is_some_and(|b| b.is_ascii_digit());
    let mut start = 0usize;
    while let Some(rel) = haystack[start..].find(code) {
        let idx = start + rel;
        let after = idx + code.len();
        if !ends_digit {
            return true;
        }
        // For parent planet codes like "stanton1" or "pyro5", reject if followed by a single moon
        // letter ("stanton1a" -> Ariel, "pyro5b" -> Vatra), while allowing "stanton1hurston".
        let rest = &haystack[after..];
        let next_is_moon_suffix = match rest.as_bytes() {
            [b] if b.is_ascii_lowercase() => true,
            [b, next, ..] if matches!(b, b'a'..=b'f') && !next.is_ascii_lowercase() => true,
            _ => false,
        };
        if !next_is_moon_suffix {
            return true;
        }
        start = idx + 1;
    }
    false
}

/// Resolves a Star Citizen planetary/moon `Zone:` string (including multi-token WinRT OCR output
/// like `"OOC Stanton 1 Hurston"`, `"OOC_Stanton_1_Hursto"`, `"pyr06"`, or clipped `"OOC"`) into
/// a stable canonical body key & display label.
pub fn canonicalize_body_zone(raw: &str) -> BodyZoneResolution {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return BodyZoneResolution::Invalid;
    }

    let raw_tokens: Vec<&str> = trimmed
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|t| !t.is_empty())
        .collect();
    if raw_tokens.is_empty() {
        return BodyZoneResolution::Invalid;
    }

    let folded_tokens: Vec<String> = raw_tokens.iter().map(|t| fold_ocr_alnum(t)).collect();
    let joined: String = folded_tokens.concat();
    if joined.len() < 3 {
        return BodyZoneResolution::Invalid;
    }

    if joined == "root"
        || joined == "zone"
        || joined == "one"
        || joined == "pos"
        || joined == "pas"
        || joined.starts_with("solarsystem")
    {
        return BodyZoneResolution::Invalid;
    }

    let has_ooc = folded_tokens.iter().any(|t| t == "ooc");
    let single_non_ooc = raw_tokens.len() == 1 && !has_ooc;

    // 1. Match known celestial body names (distinctive long names + exact short tokens)
    for body in KNOWN_CELESTIAL_BODIES {
        let name_hit = body.long_names.iter().any(|&alias| {
            folded_tokens.iter().any(|tok| tok == alias) || joined.contains(alias)
        }) || body
            .exact_tokens
            .iter()
            .any(|&exact| folded_tokens.iter().any(|tok| tok == exact));

        if name_hit {
            let display = if body.preserve_single_token_display && single_non_ooc {
                raw_tokens[0].to_string()
            } else {
                body.display.to_string()
            };
            return BodyZoneResolution::Concrete {
                display,
                key: body.key.to_string(),
            };
        }
    }

    // 2. Match known system+index codes (e.g. "OOC Stanton 1" -> Hurston, "pyr06" -> pyro6)
    for body in KNOWN_CELESTIAL_BODIES {
        if body
            .codes
            .iter()
            .any(|&code| contains_body_code(&joined, code))
        {
            let display = if body.preserve_single_token_display && single_non_ooc {
                raw_tokens[0].to_string()
            } else {
                body.display.to_string()
            };
            return BodyZoneResolution::Concrete {
                display,
                key: body.key.to_string(),
            };
        }
    }

    // 3. Detect ambiguous/truncated generic OOC or system-only prefixes (e.g. "OOC", "OOC Stanton")
    let meaningful: Vec<(&str, &str)> = raw_tokens
        .iter()
        .zip(folded_tokens.iter())
        .filter(|(_, f)| {
            !matches!(
                f.as_str(),
                "ooc" | "zone" | "z0ne" | "zane" | "2one" | "one" | "stanton" | "stant" | "pyro" | "nyx"
            )
        })
        .map(|(&r, f)| (r, f.as_str()))
        .collect();

    if meaningful.is_empty() {
        return BodyZoneResolution::Ambiguous;
    }

    // 4. Generic future/unknown celestial body (e.g. "OOC_Castra_2_Sherman" -> key "castra2sherman")
    let generic_tokens: Vec<(&str, &str)> = raw_tokens
        .iter()
        .zip(folded_tokens.iter())
        .filter(|(_, f)| !matches!(f.as_str(), "ooc" | "zone" | "zane" | "2one" | "one"))
        .map(|(&r, f)| (r, f.as_str()))
        .collect();

    let key: String = generic_tokens.iter().map(|(_, f)| *f).collect();
    if key.len() < 3 {
        return if has_ooc {
            BodyZoneResolution::Ambiguous
        } else {
            BodyZoneResolution::Invalid
        };
    }

    let display = if generic_tokens.len() == 1 {
        generic_tokens[0].0.to_string()
    } else {
        generic_tokens
            .iter()
            .map(|(r, _)| *r)
            .collect::<Vec<_>>()
            .join(" ")
    };

    BodyZoneResolution::Concrete { display, key }
}

/// Returns a clean human-readable display name for a canonical/raw body zone label
/// (e.g. `"hurston"` -> `"Hurston"`, `"OOC_Stanton_2b_Daymar"` -> `"Daymar"`).
pub fn canonical_zone_display(raw: &str) -> String {
    match canonicalize_body_zone(raw) {
        BodyZoneResolution::Concrete { display, key } => {
            if let Some(known) = KNOWN_CELESTIAL_BODIES.iter().find(|b| b.key == key) {
                known.display.to_string()
            } else {
                display
            }
        }
        _ => raw.trim().to_string(),
    }
}

/// Normalizes a Star Citizen body zone name for resilient OCR matching (e.g. `"pyr06"` == `"pyro6"`,
/// `"OOC_Stanton_1_Hurston"` == `"Hursto"` == `"hurston"`).
/// Returns an empty string for ambiguous/generic prefixes like `"OOC"` so they are never persisted.
pub fn normalize_zone_key(raw: &str) -> String {
    match canonicalize_body_zone(raw) {
        BodyZoneResolution::Concrete { key, .. } => key,
        BodyZoneResolution::Ambiguous | BodyZoneResolution::Invalid => String::new(),
    }
}

/// Returns `true` if two Star Citizen zone labels refer to the same astronomical body.
pub fn zones_match(a: &str, b: &str) -> bool {
    let na = normalize_zone_key(a);
    let nb = normalize_zone_key(b);
    !na.is_empty() && na == nb
}

/// Orthonormal local East-North-Up (ENU) tangent frame at `pos` on a spherical planet/moon
/// whose center is `(0, 0, 0)` and North Pole (OM-1) is `+Z = (0, 0, 1)`.
///
/// Projecting `delta` onto `(east, north)` gives true surface East/North coordinates at any latitude.
pub fn planetary_enu_basis(pos: SpaceCoord) -> Option<([f64; 3], [f64; 3], [f64; 3])> {
    let r = (pos.x * pos.x + pos.y * pos.y + pos.z * pos.z).sqrt();
    if r < 1_000.0 {
        return None;
    }
    let up = [pos.x / r, pos.y / r, pos.z / r];
    let raw_n = [-up[2] * up[0], -up[2] * up[1], 1.0 - up[2] * up[2]];
    let n_len = (raw_n[0] * raw_n[0] + raw_n[1] * raw_n[1] + raw_n[2] * raw_n[2]).sqrt();
    let north = if n_len > 1e-6 {
        [raw_n[0] / n_len, raw_n[1] / n_len, raw_n[2] / n_len]
    } else {
        [1.0, 0.0, 0.0]
    };
    let east = [
        north[1] * up[2] - north[2] * up[1],
        north[2] * up[0] - north[0] * up[2],
        north[0] * up[1] - north[1] * up[0],
    ];
    Some((east, north, up))
}

fn is_ship_or_interior_zone(zone_name: &str) -> bool {
    let lower = zone_name.to_ascii_lowercase();
    let trimmed = lower.trim();
    if trimmed.starts_with("rs_")
        || (trimmed.starts_with("rs")
            && (trimmed.contains("int")
                || trimmed.contains("refinery")
                || trimmed.contains("station")))
        || trimmed.starts_with("int_")
        || trimmed.starts_with("int ")
        || trimmed.starts_with("hangar")
        || trimmed.contains("hangar_")
        || trimmed.contains("hangar ")
        || trimmed.starts_with("hab_")
        || trimmed.starts_with("hab ")
        || trimmed.starts_with("shop_")
        || trimmed.starts_with("lobby")
        || trimmed.starts_with("elevator")
        || trimmed.starts_with("transit")
        || trimmed.starts_with("dock")
        || trimmed.contains("ruinstation")
        || trimmed.contains("spaceport")
    {
        return true;
    }

    const SHIP_PREFIXES: &[&str] = &[
        "misc", "drak", "anvl", "aegs", "orig", "rsi", "crus", "argo", "cnou", "gama", "espr",
        "mrai", "banu", "xian", "vncl", "tmbl", "krig", "grin", "tngs", "xnaa", "aopo", "gatc",
        "krug",
    ];
    let first_word = trimmed
        .split(|c: char| !c.is_ascii_alphanumeric())
        .next()
        .unwrap_or("");
    if SHIP_PREFIXES.contains(&first_word) {
        return true;
    }

    // Dynamic vehicle/entity containers carry a long numeric instance ID (>= 6 consecutive digits,
    // or >= 8 mostly-digit characters in the trailing token when WinRT misreads a digit as 'g'/'B'/'D')
    let mut run = 0usize;
    for ch in zone_name.chars() {
        if ch.is_ascii_digit() {
            run += 1;
            if run >= 6 {
                return true;
            }
        } else {
            run = 0;
        }
    }
    if let Some(last_tok) = trimmed
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|t| !t.is_empty())
        .next_back()
    {
        if last_tok.len() >= 8 {
            let digit_count = last_tok.chars().filter(|c| c.is_ascii_digit()).count();
            if digit_count * 2 >= last_tok.len() {
                return true;
            }
        }
    }
    false
}

/// Finds the byte span `(start, end)` of the `"Pos"` keyword (tolerant of WinRT OCR misreads like
/// `"Pas:"`, `"P0s:"`, `"Pcs:"`) right before coordinate values on a `r_DisplayInfo` line.
fn find_pos_keyword(line: &str) -> Option<(usize, usize)> {
    let bytes = line.as_bytes();
    if bytes.len() < 3 {
        return None;
    }
    let mut best: Option<(usize, usize, bool)> = None;
    for i in 0..=bytes.len() - 3 {
        if !line.is_char_boundary(i) || !line.is_char_boundary(i + 3) {
            continue;
        }
        let b0 = bytes[i].to_ascii_lowercase();
        let b1 = bytes[i + 1].to_ascii_lowercase();
        let b2 = bytes[i + 2].to_ascii_lowercase();
        if b0 != b'p' || b2 != b's' || !matches!(b1, b'o' | b'0' | b'a' | b'c') {
            continue;
        }
        let prev_ok = i == 0 || !bytes[i - 1].is_ascii_alphabetic();
        let next_ok = i + 3 == bytes.len()
            || matches!(bytes[i + 3], b':' | b';' | b'.' | b' ' | b'\t');
        if !prev_ok || !next_ok {
            continue;
        }
        let is_exact_pos = matches!(b1, b'o' | b'0');
        match best {
            None => best = Some((i, i + 3, is_exact_pos)),
            Some((_, _, prev_exact)) => {
                // Prefer exact Pos/P0s over Pas/Pcs, and otherwise prefer the rightmost occurrence
                // (closest to the 3 coordinates).
                if is_exact_pos || !prev_exact {
                    best = Some((i, i + 3, is_exact_pos));
                }
            }
        }
    }
    best.map(|(s, e, _)| (s, e))
}

/// Extracts the full zone label between `"Zone:"` (tolerant of OCR misreads like `"Zane:"`,
/// `"2one:"`, `"one:"`, or clipped left edge) and `"Pos:"`.
fn extract_zone_label_prefix(prefix: &str) -> &str {
    let lower = prefix.to_ascii_lowercase();
    for pat in ["zone", "z0ne", "zane", "2one"] {
        if let Some(z_idx) = lower.rfind(pat) {
            return prefix[z_idx + pat.len()..]
                .trim_matches(|c: char| matches!(c, ':' | ';' | '.' | ',' | '|' | ' ' | '\t'));
        }
    }
    if let Some(colon_idx) = prefix.rfind(':') {
        let after = prefix[colon_idx + 1..]
            .trim_matches(|c: char| matches!(c, ':' | ';' | '.' | ',' | '|' | ' ' | '\t'));
        if !after.is_empty() {
            return after;
        }
    }
    prefix.trim_matches(|c: char| matches!(c, ':' | ';' | '.' | ',' | '|' | ' ' | '\t'))
}

/// 3D coordinates in meters as reported by Star Citizen's `/showlocation` chat command.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SpaceCoord {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

impl SpaceCoord {
    pub const fn new(x: f64, y: f64, z: f64) -> Self {
        Self { x, y, z }
    }

    /// 3D Euclidean distance in meters (`f64` retains sub-millimeter precision at 10^11 m).
    pub fn distance_m(&self, other: &Self) -> f64 {
        let dx = self.x - other.x;
        let dy = self.y - other.y;
        let dz = self.z - other.z;
        (dx * dx + dy * dy + dz * dz).sqrt()
    }

    pub fn distance_km(&self, other: &Self) -> f64 {
        self.distance_m(other) / 1000.0
    }

    /// Parses Star Citizen's `/showlocation` clipboard output, e.g.:
    /// `Coordinates: x:-48118694104.272797 y:48503341985.968727 z:78519.184221`
    ///
    /// If multiple lines are present, returns the last valid coordinate line.
    pub fn parse_showlocation(text: &str) -> Option<Self> {
        let mut last = None;
        for line in text.lines() {
            if let Some(coord) = Self::parse_line(line) {
                last = Some(coord);
            }
        }
        last
    }

    /// Parses Star Citizen's `r_DisplayInfo 2`/`3` top-right HUD telemetry OCR text, e.g.:
    /// `Zone: solarsystem_4254651523815 Pos: -16111907.1877km 45541999.9767km -90.6115km`
    /// `Zone: Root Pos: -16111907.1877km 45541999.9767km -90.6115km`
    ///
    /// Returns `(coord, dual_line_confirmed)` where `dual_line_confirmed` is true when both
    /// `Root Pos:` and `solarsystem ... Pos:` parsed and agreed within 5 km.
    pub fn parse_display_info(text: &str) -> Option<(Self, bool)> {
        let mut root_coord: Option<Self> = None;
        let mut solar_coord: Option<Self> = None;
        let mut fallback_global: Option<Self> = None;

        for raw_line in text.lines() {
            let line = raw_line.trim();
            if line.is_empty() {
                continue;
            }
            let lower = line.to_ascii_lowercase();
            let has_pos = find_pos_keyword(line).is_some();
            let is_root = (lower.contains("root") || lower.contains("r00t")) && has_pos;
            let is_solar = (lower.contains("solarsystem")
                || lower.contains("solar")
                || lower.contains("501arsystem")
                || lower.contains("larsys"))
                && has_pos;

            if is_root || is_solar {
                if let Some(coord) = Self::parse_display_info_pos_line(line) {
                    // Reject ship-interior / local-container coordinates (e.g. MISC_Prospector 0.00m 0.05m 1.74m):
                    // Solar-system Root Pos is always > 100 km from origin.
                    if coord.x.abs() > 100_000.0 || coord.y.abs() > 100_000.0 {
                        if is_root {
                            root_coord = Some(coord);
                        } else {
                            solar_coord = Some(coord);
                        }
                        continue;
                    }
                }
            }

            // Fallback: if OCR mangled "Zone: Root Pos:" prefix on a solar-system coordinate row,
            // look for 3 km-suffixed numbers where |x| or |y| > 100,000 km (unique to Root/solarsystem).
            if let Some(coord) = Self::parse_three_km_anywhere(line) {
                if coord.x.abs() > 100_000_000.0 || coord.y.abs() > 100_000_000.0 {
                    if let Some(prev) = fallback_global {
                        if prev.distance_km(&coord) <= 5.0 {
                            return Some((coord, true));
                        }
                    }
                    fallback_global = Some(coord);
                }
            }
        }

        match (root_coord, solar_coord) {
            (Some(r), Some(s)) => {
                if r.distance_km(&s) <= 5.0 {
                    Some((r, true))
                } else {
                    Some((r, false))
                }
            }
            (Some(r), None) => Some((r, false)),
            (None, Some(s)) => Some((s, false)),
            (None, None) => fallback_global.map(|c| (c, false)),
        }
    }

    /// Parses both solar-system `Root Pos` AND the innermost planetary/moon rotating Object Container
    /// (e.g., `Zone: OOC_Stanton_1_Hurston Pos: ...` or `Zone: pyr06 Pos: ...`) from Star Citizen's
    /// `r_DisplayInfo 2/3` OCR.
    pub fn parse_display_info_telemetry(text: &str) -> DisplayInfoTelemetry {
        let root = Self::parse_display_info(text);
        let display_zone = Self::parse_display_info_zone(text);
        let mut body: Option<(String, String, SpaceCoord)> = None;
        let mut body_ambiguous: Option<SpaceCoord> = None;

        for raw_line in text.lines() {
            let line = raw_line.trim();
            if line.is_empty() {
                continue;
            }
            let Some((pos_idx, _)) = find_pos_keyword(line) else {
                continue;
            };
            let lower = line.to_ascii_lowercase();
            let is_root = lower.contains("root") || lower.contains("r00t");
            let is_solar = lower.contains("solarsystem")
                || lower.contains("solar")
                || lower.contains("501arsystem")
                || lower.contains("larsys");
            if is_root || is_solar {
                continue;
            }

            // Extract the full zone label between "Zone:" and "Pos:" so multi-token WinRT OCR
            // strings like "OOC Stanton 1 Hurston" are kept intact instead of truncated to "OOC".
            let prefix = &line[..pos_idx];
            let zone_raw = extract_zone_label_prefix(prefix);
            if zone_raw.len() < 3 {
                continue;
            }
            if is_ship_or_interior_zone(zone_raw) {
                continue;
            }

            if let Some(coord) = Self::parse_display_info_pos_line(line) {
                let dist_from_origin_m =
                    (coord.x * coord.x + coord.y * coord.y + coord.z * coord.z).sqrt();
                // Planetary/moon surface & orbital coordinates are always >= 10 km from body center
                // and < 5,000,000 km (rejecting ship/room interiors in meters & Root Pos in tens of Gm).
                if (10_000.0..=5_000_000_000.0).contains(&dist_from_origin_m) {
                    match canonicalize_body_zone(zone_raw) {
                        BodyZoneResolution::Concrete { display, key } => {
                            if body.is_none() {
                                body = Some((display, key, coord));
                            }
                        }
                        BodyZoneResolution::Ambiguous => {
                            if body_ambiguous.is_none() {
                                body_ambiguous = Some(coord);
                            }
                        }
                        BodyZoneResolution::Invalid => {}
                    }
                }
            }
        }

        let display_zone = body.as_ref().map(|(z, _, _)| z.clone()).or(display_zone);
        DisplayInfoTelemetry {
            root,
            body,
            body_ambiguous,
            display_zone,
        }
    }

    /// Extracts the most specific Star Citizen planetary/station `Zone: <name>` label from
    /// `r_DisplayInfo` OCR text (preferring planets/moons like `Hurston`, then non-interior/station
    /// zones like `rs_refinery_pyro`, falling back to `solarsystem_...`).
    pub fn parse_display_info_zone(text: &str) -> Option<String> {
        let mut planet_zone: Option<String> = None;
        let mut local_zone: Option<String> = None;
        let mut station_zone: Option<String> = None;
        let mut solar_zone: Option<String> = None;
        for raw_line in text.lines() {
            let line = raw_line.trim();
            if line.is_empty() {
                continue;
            }
            let prefix = match find_pos_keyword(line) {
                Some((pos_idx, _)) => &line[..pos_idx],
                None => line,
            };
            let lower_p = prefix.to_ascii_lowercase();
            if !lower_p.contains("zone")
                && !lower_p.contains("z0ne")
                && !lower_p.contains("zane")
                && !lower_p.contains("2one")
            {
                continue;
            }
            let zone_raw = extract_zone_label_prefix(prefix);
            if zone_raw.len() < 3 {
                continue;
            }
            let cl = zone_raw.to_ascii_lowercase();
            if cl == "root" || cl == "r00t" || cl == "pos" || cl == "pas" {
                continue;
            }
            if cl.starts_with("solarsystem") || cl.starts_with("solar") {
                if let Some(tok) = zone_raw.split_whitespace().next() {
                    solar_zone = Some(tok.to_string());
                }
                continue;
            }
            if is_ship_or_interior_zone(zone_raw) {
                // Keep static station/refinery labels (e.g. rs_refinery_pyro) as a fallback below
                // planets, while skipping dynamic ships/hangars with numeric instance IDs.
                let is_static_station = cl.starts_with("rs_") || cl.contains("refinery");
                if is_static_station && station_zone.is_none() {
                    if let Some(tok) = zone_raw.split_whitespace().next() {
                        station_zone = Some(tok.to_string());
                    }
                }
                continue;
            }
            match canonicalize_body_zone(zone_raw) {
                BodyZoneResolution::Concrete { display, .. } => {
                    if planet_zone.is_none() {
                        planet_zone = Some(display);
                    }
                }
                BodyZoneResolution::Ambiguous | BodyZoneResolution::Invalid => {
                    if local_zone.is_none() && !cl.starts_with("ooc") {
                        if let Some(tok) = zone_raw.split_whitespace().next() {
                            if tok.len() >= 3 {
                                local_zone = Some(tok.to_string());
                            }
                        }
                    }
                }
            }
        }
        planet_zone.or(local_zone).or(station_zone).or(solar_zone)
    }

    fn parse_three_km_anywhere(line: &str) -> Option<Self> {
        let mut norm = String::with_capacity(line.len());
        let chars: Vec<char> = line.chars().collect();
        for (i, &c) in chars.iter().enumerate() {
            let prev_digit = i > 0 && chars[i - 1].is_ascii_digit();
            let next_digit = i + 1 < chars.len() && chars[i + 1].is_ascii_digit();
            match c {
                '−' | '–' | '—' => norm.push('-'),
                ',' if prev_digit && next_digit => norm.push('.'),
                'O' | 'o' if prev_digit || next_digit => norm.push('0'),
                'l' | 'I' | '|' if prev_digit || next_digit => norm.push('1'),
                _ => norm.push(c),
            }
        }
        let mut vals_m: Vec<f64> = Vec::new();
        for raw_tok in norm.split_whitespace() {
            let t = raw_tok.trim_matches(|c: char| c == ',' || c == ';' || c == ':');
            if let Some(m) = Self::parse_distance_token(t) {
                vals_m.push(m);
            }
        }
        if vals_m.len() >= 3 {
            let n = vals_m.len();
            Some(Self::new(vals_m[n - 3], vals_m[n - 2], vals_m[n - 1]))
        } else {
            None
        }
    }

    fn parse_display_info_pos_line(line: &str) -> Option<Self> {
        let (_, pos_end) = find_pos_keyword(line)?;
        let after = &line[pos_end..];
        let after = after
            .trim_start_matches(|c: char| c == ':' || c == ';' || c == '.' || c.is_whitespace());

        // Normalize common OCR confusions in numeric coordinate triplets
        let mut norm = String::with_capacity(after.len());
        let chars: Vec<char> = after.chars().collect();
        for (i, &c) in chars.iter().enumerate() {
            let prev_digit = i > 0 && chars[i - 1].is_ascii_digit();
            let next_digit = i + 1 < chars.len() && chars[i + 1].is_ascii_digit();
            let prev_sign_or_dot = i > 0 && matches!(chars[i - 1], '-' | '.');
            let next_dot = i + 1 < chars.len() && chars[i + 1] == '.';
            match c {
                '−' | '–' | '—' => norm.push('-'),
                ',' if prev_digit && next_digit => norm.push('.'),
                'O' | 'o' if prev_digit || next_digit || prev_sign_or_dot || next_dot => {
                    norm.push('0')
                }
                'l' | 'I' | '|' if prev_digit || next_digit => norm.push('1'),
                _ => norm.push(c),
            }
        }

        // Collapse spaces immediately after a leading minus sign (e.g. "- 16111.5km") or decimal
        // point (e.g. "-0. 99m" / "566. 3444km").
        let mut tokens: Vec<String> = Vec::new();
        let mut pending_minus = false;
        for raw_tok in norm.split_whitespace() {
            if raw_tok == "-" {
                pending_minus = true;
                continue;
            }
            let tok = if pending_minus {
                pending_minus = false;
                format!("-{}", raw_tok)
            } else {
                raw_tok.to_string()
            };
            if let Some(prev) = tokens.last_mut() {
                if prev.ends_with('.')
                    && tok.chars().next().is_some_and(|ch| ch.is_ascii_digit())
                {
                    prev.push_str(&tok);
                    continue;
                }
            }
            tokens.push(tok);
        }

        let mut vals_m: Vec<(f64, f64)> = Vec::with_capacity(3);
        let mut idx = 0usize;
        while idx < tokens.len() && vals_m.len() < 3 {
            let t = tokens[idx].trim_matches(|c: char| c == ',' || c == ';');
            // Check if unit is attached or in the next token
            if let Some((m, scale)) = Self::parse_distance_token_with_scale(t) {
                vals_m.push((m, scale));
                idx += 1;
            } else if idx + 1 < tokens.len() {
                let combined = format!("{}{}", t, tokens[idx + 1]);
                if let Some((m, scale)) = Self::parse_distance_token_with_scale(&combined) {
                    vals_m.push((m, scale));
                    idx += 2;
                    continue;
                }
                // Right-edge-clipped 3rd coordinate: if X & Y both parsed with explicit units,
                // allow a clean decimal Z value whose trailing "km"/"m" was clipped by the screen edge.
                if vals_m.len() == 2 && t.contains('.') {
                    if let Ok(v) = t.parse::<f64>() {
                        if v.is_finite() {
                            let inferred_scale = vals_m[1].1;
                            vals_m.push((v * inferred_scale, inferred_scale));
                            idx += 1;
                            continue;
                        }
                    }
                }
                idx += 1;
            } else {
                if vals_m.len() == 2 && t.contains('.') {
                    if let Ok(v) = t.parse::<f64>() {
                        if v.is_finite() {
                            let inferred_scale = vals_m[1].1;
                            vals_m.push((v * inferred_scale, inferred_scale));
                            idx += 1;
                            continue;
                        }
                    }
                }
                idx += 1;
            }
        }

        if vals_m.len() == 3 {
            Some(Self::new(vals_m[0].0, vals_m[1].0, vals_m[2].0))
        } else {
            None
        }
    }

    fn parse_distance_token(tok: &str) -> Option<f64> {
        Self::parse_distance_token_with_scale(tok).map(|(m, _)| m)
    }

    fn parse_distance_token_with_scale(tok: &str) -> Option<(f64, f64)> {
        let lower = tok.to_ascii_lowercase();
        let (num_str, scale) = if let Some(s) = lower
            .strip_suffix("km")
            .or_else(|| lower.strip_suffix("kn"))
            .or_else(|| lower.strip_suffix("krn"))
            .or_else(|| lower.strip_suffix("kin"))
            .or_else(|| lower.strip_suffix("hm"))
        {
            (s, 1_000.0)
        } else if let Some(s) = tok.strip_suffix("Mm") {
            (s, 1_000_000.0)
        } else if let Some(s) = lower.strip_suffix("rn") {
            (s, 1.0)
        } else if let Some(s) = lower.strip_suffix('m') {
            (s, 1.0)
        } else if let Some(s) = lower.strip_suffix('k') {
            // Clipped "km" -> "k" at right edge of screen (require decimal point to avoid noise)
            if !s.contains('.') {
                return None;
            }
            (s, 1_000.0)
        } else {
            return None;
        };
        let v = num_str.trim().parse::<f64>().ok()?;
        if !v.is_finite() {
            return None;
        }
        Some((v * scale, scale))
    }

    fn parse_line(line: &str) -> Option<Self> {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            return None;
        }
        let lower = trimmed.to_ascii_lowercase();
        let after_prefix = if let Some(idx) = lower.find("coordinates:") {
            &trimmed[idx + "coordinates:".len()..]
        } else if lower.contains("x:") && lower.contains("y:") && lower.contains("z:") {
            trimmed
        } else {
            return None;
        };

        let mut x = None;
        let mut y = None;
        let mut z = None;
        for token in after_prefix.split_whitespace() {
            let clean = token.trim_matches(|c: char| c == ',' || c == ';' || c == ')');
            if let Some(rest) = clean
                .strip_prefix("x:")
                .or_else(|| clean.strip_prefix("X:"))
            {
                x = rest.parse::<f64>().ok().filter(|v| v.is_finite());
            } else if let Some(rest) = clean
                .strip_prefix("y:")
                .or_else(|| clean.strip_prefix("Y:"))
            {
                y = rest.parse::<f64>().ok().filter(|v| v.is_finite());
            } else if let Some(rest) = clean
                .strip_prefix("z:")
                .or_else(|| clean.strip_prefix("Z:"))
            {
                z = rest.parse::<f64>().ok().filter(|v| v.is_finite());
            }
        }
        Some(Self {
            x: x?,
            y: y?,
            z: z?,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BreadcrumbPoint {
    pub id: u64,
    pub coord: SpaceCoord,
    pub recorded_at: DateTime<Utc>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Local planetary/moon body key (e.g. `"pyro6"`) when dropped near/on a rotating body.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local_zone: Option<String>,
    /// Local coordinates inside `local_zone` (zero rotation drift on planets/moons).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local_coord: Option<SpaceCoord>,
}

#[derive(Debug, Clone)]
pub struct TeamTrailInput<'a> {
    pub member_id: &'a str,
    pub name: &'a str,
    pub color: OverlayColor,
    pub live_root: Option<SpaceCoord>,
    pub live_body: Option<(&'a str, SpaceCoord)>,
    pub points: &'a [BreadcrumbPoint],
}

#[derive(Debug, Clone, PartialEq)]
pub struct BreadcrumbProximity {
    pub zone: ProximityZone,
    pub nearest_id: Option<u64>,
    pub nearest_distance_km: Option<f64>,
    pub nearest_age_secs: Option<i64>,
    pub nearby_count: usize,
    pub heading_rad: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum RecordOutcome {
    /// Identical to the most recent recorded location (< 1 m away); ignored.
    Duplicate,
    Recorded {
        point: BreadcrumbPoint,
        proximity: BreadcrumbProximity,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BreadcrumbTrail {
    pub points: Vec<BreadcrumbPoint>,
    pub next_id: u64,
}

impl Default for BreadcrumbTrail {
    fn default() -> Self {
        Self {
            points: Vec::new(),
            next_id: 1,
        }
    }
}

impl BreadcrumbTrail {
    pub const MAX_POINTS: usize = 500;
    pub const APPROACHING_MULTIPLIER: f64 = 1.6;
    const DUPLICATE_EPSILON_M: f64 = 1.0;

    pub fn load(path: &Path) -> Self {
        let Ok(text) = fs::read_to_string(path) else {
            return Self::default();
        };
        let Ok(mut trail) = serde_json::from_str::<Self>(&text) else {
            return Self::default();
        };
        let max_id = trail.points.iter().map(|p| p.id).max().unwrap_or(0);
        if trail.next_id <= max_id {
            trail.next_id = max_id + 1;
        }
        trail
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| format!("Failed to serialize breadcrumbs: {}", e))?;
        AtomicFile::write_text(path, &json, false)
            .map_err(|e| format!("Failed to save breadcrumbs: {}", e))
    }

    pub fn clear(&mut self) {
        self.points.clear();
        self.next_id = 1;
    }

    pub fn is_empty(&self) -> bool {
        self.points.is_empty()
    }

    pub fn len(&self) -> usize {
        self.points.len()
    }

    /// Evaluates proximity of `coord` against existing points, optionally ignoring the immediate
    /// recent wake (points recorded within `ignore_recent_secs` of `now`) so flying forward never
    /// triggers "VISITED CLOUD - 0.0 km" on the breadcrumb you literally just dropped behind you.
    pub fn evaluate_proximity_excluding_recent(
        &self,
        coord: SpaceCoord,
        visited_radius_km: f64,
        now: DateTime<Utc>,
        ignore_recent_secs: i64,
    ) -> BreadcrumbProximity {
        let radius = visited_radius_km.max(0.5);
        let approach_radius = radius * Self::APPROACHING_MULTIPLIER;

        let mut nearest: Option<(&BreadcrumbPoint, f64)> = None;
        let mut nearby_count = 0usize;

        for pt in &self.points {
            let age_secs = (now - pt.recorded_at).num_seconds().max(0);
            if ignore_recent_secs > 0 && age_secs < ignore_recent_secs {
                continue;
            }
            let d_km = coord.distance_km(&pt.coord);
            if d_km <= radius {
                nearby_count += 1;
            }
            if nearest.map(|(_, best)| d_km < best).unwrap_or(true) {
                nearest = Some((pt, d_km));
            }
        }

        let heading_rad = self.points.last().and_then(|prev| {
            let dx = coord.x - prev.coord.x;
            let dy = coord.y - prev.coord.y;
            if dx * dx + dy * dy >= 100.0 {
                Some(dy.atan2(dx))
            } else {
                None
            }
        });

        match nearest {
            Some((pt, d_km)) => {
                let zone = if d_km <= radius {
                    ProximityZone::Visited
                } else if d_km <= approach_radius {
                    ProximityZone::Approaching
                } else {
                    ProximityZone::Clear
                };
                let age_secs = (now - pt.recorded_at).num_seconds().max(0);
                BreadcrumbProximity {
                    zone,
                    nearest_id: Some(pt.id),
                    nearest_distance_km: Some(d_km),
                    nearest_age_secs: Some(age_secs),
                    nearby_count,
                    heading_rad,
                }
            }
            None => BreadcrumbProximity {
                zone: ProximityZone::Clear,
                nearest_id: None,
                nearest_distance_km: None,
                nearest_age_secs: None,
                nearby_count: 0,
                heading_rad,
            },
        }
    }

    /// Evaluates proximity of `coord` against all existing points in the trail.
    pub fn evaluate_proximity(
        &self,
        coord: SpaceCoord,
        visited_radius_km: f64,
        now: DateTime<Utc>,
    ) -> BreadcrumbProximity {
        self.evaluate_proximity_excluding_recent(coord, visited_radius_km, now, 0)
    }

    /// Records a new breadcrumb with optional planetary local-body coordinates so breadcrumbs on
    /// rotating planets/moons never drift away when backtracking.
    pub fn record_with_local(
        &mut self,
        coord: SpaceCoord,
        local_body: Option<(String, SpaceCoord)>,
        visited_radius_km: f64,
        label: Option<String>,
        now: DateTime<Utc>,
    ) -> RecordOutcome {
        let (local_zone, local_coord) = match local_body {
            Some((z, c)) => {
                let norm = normalize_zone_key(&z);
                if norm.is_empty() {
                    (None, None)
                } else {
                    (Some(norm), Some(c))
                }
            }
            None => (None, None),
        };

        if let Some(last) = self.points.last() {
            let is_dup = match (&local_zone, local_coord, &last.local_zone, last.local_coord) {
                (Some(lz), Some(lc), Some(prev_lz), Some(prev_lc)) if zones_match(lz, prev_lz) => {
                    prev_lc.distance_m(&lc) < Self::DUPLICATE_EPSILON_M
                }
                _ => last.coord.distance_m(&coord) < Self::DUPLICATE_EPSILON_M,
            };
            if is_dup {
                return RecordOutcome::Duplicate;
            }
        }

        let proximity = if let (Some(lz), Some(lc)) = (local_zone.as_deref(), local_coord) {
            self.evaluate_local_proximity_excluding_recent(lz, lc, visited_radius_km, now, 30)
        } else {
            self.evaluate_proximity(coord, visited_radius_km, now)
        };

        let point = BreadcrumbPoint {
            id: self.next_id,
            coord,
            recorded_at: now,
            label,
            local_zone,
            local_coord,
        };
        self.next_id += 1;
        self.points.push(point.clone());
        if self.points.len() > Self::MAX_POINTS {
            let excess = self.points.len() - Self::MAX_POINTS;
            self.points.drain(0..excess);
        }
        RecordOutcome::Recorded { point, proximity }
    }

    /// Evaluates proximity of `local_pos` inside a rotating planet/moon container (`zone_key`)
    /// against prior breadcrumbs recorded in the same body container (zero rotation drift!).
    pub fn evaluate_local_proximity_excluding_recent(
        &self,
        zone_key: &str,
        local_pos: SpaceCoord,
        visited_radius_km: f64,
        now: DateTime<Utc>,
        ignore_recent_secs: i64,
    ) -> BreadcrumbProximity {
        let radius = visited_radius_km.max(0.5);
        let approach_radius = radius * Self::APPROACHING_MULTIPLIER;

        let mut nearest: Option<(&BreadcrumbPoint, f64)> = None;
        let mut nearby_count = 0usize;
        let mut last_same_zone: Option<SpaceCoord> = None;

        for pt in &self.points {
            let (Some(pz), Some(pc)) = (pt.local_zone.as_deref(), pt.local_coord) else {
                continue;
            };
            if !zones_match(pz, zone_key) {
                continue;
            }
            last_same_zone = Some(pc);
            let age_secs = (now - pt.recorded_at).num_seconds().max(0);
            if ignore_recent_secs > 0 && age_secs < ignore_recent_secs {
                continue;
            }
            let d_km = local_pos.distance_km(&pc);
            if d_km <= radius {
                nearby_count += 1;
            }
            if nearest.map(|(_, best)| d_km < best).unwrap_or(true) {
                nearest = Some((pt, d_km));
            }
        }

        // Heading on 2D North-Up ENU radar (`atan2(d_north, d_east)`)
        let heading_rad = last_same_zone.and_then(|prev| {
            let d = [
                local_pos.x - prev.x,
                local_pos.y - prev.y,
                local_pos.z - prev.z,
            ];
            if let Some((east, north, _)) = planetary_enu_basis(local_pos) {
                let de = d[0] * east[0] + d[1] * east[1] + d[2] * east[2];
                let dn = d[0] * north[0] + d[1] * north[1] + d[2] * north[2];
                if de * de + dn * dn >= 64.0 {
                    Some(dn.atan2(de))
                } else {
                    None
                }
            } else {
                None
            }
        });

        match nearest {
            Some((pt, d_km)) => {
                let zone = if d_km <= radius {
                    ProximityZone::Visited
                } else if d_km <= approach_radius {
                    ProximityZone::Approaching
                } else {
                    ProximityZone::Clear
                };
                let age_secs = (now - pt.recorded_at).num_seconds().max(0);
                BreadcrumbProximity {
                    zone,
                    nearest_id: Some(pt.id),
                    nearest_distance_km: Some(d_km),
                    nearest_age_secs: Some(age_secs),
                    nearby_count,
                    heading_rad,
                }
            }
            None => BreadcrumbProximity {
                zone: ProximityZone::Clear,
                nearest_id: None,
                nearest_distance_km: None,
                nearest_age_secs: None,
                nearby_count: 0,
                heading_rad,
            },
        }
    }

    /// Records a new `/showlocation` coordinate and returns its proximity to prior points.
    pub fn record(
        &mut self,
        coord: SpaceCoord,
        visited_radius_km: f64,
        label: Option<String>,
        now: DateTime<Utc>,
    ) -> RecordOutcome {
        self.record_with_local(coord, None, visited_radius_km, label, now)
    }

    /// Evaluates the latest recorded point against all earlier points in the trail.
    pub fn current_proximity(
        &self,
        visited_radius_km: f64,
        now: DateTime<Utc>,
    ) -> Option<BreadcrumbProximity> {
        let current = self.points.last()?;
        let prior = &self.points[..self.points.len() - 1];
        let radius = visited_radius_km.max(0.5);
        let approach_radius = radius * Self::APPROACHING_MULTIPLIER;

        let mut nearest: Option<(&BreadcrumbPoint, f64)> = None;
        let mut nearby_count = 0usize;
        for pt in prior {
            let d_km = current.coord.distance_km(&pt.coord);
            if d_km <= radius {
                nearby_count += 1;
            }
            if nearest.map(|(_, best)| d_km < best).unwrap_or(true) {
                nearest = Some((pt, d_km));
            }
        }

        let heading_rad = prior.last().and_then(|prev| {
            let dx = current.coord.x - prev.coord.x;
            let dy = current.coord.y - prev.coord.y;
            if dx * dx + dy * dy >= 100.0 {
                Some(dy.atan2(dx))
            } else {
                None
            }
        });

        Some(match nearest {
            Some((pt, d_km)) => {
                let zone = if d_km <= radius {
                    ProximityZone::Visited
                } else if d_km <= approach_radius {
                    ProximityZone::Approaching
                } else {
                    ProximityZone::Clear
                };
                BreadcrumbProximity {
                    zone,
                    nearest_id: Some(pt.id),
                    nearest_distance_km: Some(d_km),
                    nearest_age_secs: Some((now - pt.recorded_at).num_seconds().max(0)),
                    nearby_count,
                    heading_rad,
                }
            }
            None => BreadcrumbProximity {
                zone: ProximityZone::Clear,
                nearest_id: None,
                nearest_distance_km: None,
                nearest_age_secs: None,
                nearby_count: 0,
                heading_rad: None,
            },
        })
    }

    /// Builds the render-ready overlay state for the breadcrumb cloud & mini-map, automatically
    /// using zero-drift planetary local coordinates + North-Up ENU radar projection when inside
    /// a rotating planet/moon container (`live_body`), and falling back to solar-system `Root Pos`
    /// in deep space / asteroid belts.
    pub fn build_overlay_info_dual(
        &self,
        visited_radius_km: f64,
        radar_range_km: f64,
        show_screen_cloud: bool,
        live_root: Option<SpaceCoord>,
        live_body: Option<(&str, SpaceCoord)>,
        now: DateTime<Utc>,
    ) -> Option<BreadcrumbOverlayInfo> {
        let Some((zone_key, body_pos)) = live_body else {
            return self.build_overlay_info(
                visited_radius_km,
                radar_range_km,
                show_screen_cloud,
                live_root,
                now,
            );
        };

        let radius = visited_radius_km.max(0.5);
        let eff_radar_km = if radar_range_km > 0.0 {
            radar_range_km.clamp(0.5, 5_000.0)
        } else {
            (radius * 3.0).max(10.0)
        };
        let max_planar_km = (eff_radar_km * 2.5).max(250.0);
        // Short 30-second wake filter prevents instant self-hit while flying straight,
        // yet immediately triggers AMBER/RED when you turn around and backtrack!
        let prox =
            self.evaluate_local_proximity_excluding_recent(zone_key, body_pos, radius, now, 30);
        let enu = planetary_enu_basis(body_pos);

        let mut render_points = Vec::with_capacity(self.points.len() + 1);
        let mut zone_pt_count = 0usize;
        let mut last_zone_pt: Option<SpaceCoord> = None;

        for pt in &self.points {
            let (Some(pz), Some(pc)) = (pt.local_zone.as_deref(), pt.local_coord) else {
                continue;
            };
            if !zones_match(pz, zone_key) {
                continue;
            }
            zone_pt_count += 1;
            last_zone_pt = Some(pc);

            let d_m = [pc.x - body_pos.x, pc.y - body_pos.y, pc.z - body_pos.z];
            let (dx_km, dy_km, dz_km) = if let Some((east, north, up)) = enu {
                let de = (d_m[0] * east[0] + d_m[1] * east[1] + d_m[2] * east[2]) / 1000.0;
                let dn = (d_m[0] * north[0] + d_m[1] * north[1] + d_m[2] * north[2]) / 1000.0;
                let du = (d_m[0] * up[0] + d_m[1] * up[1] + d_m[2] * up[2]) / 1000.0;
                (de, dn, du)
            } else {
                (d_m[0] / 1000.0, d_m[1] / 1000.0, d_m[2] / 1000.0)
            };

            let planar_km = (dx_km * dx_km + dy_km * dy_km).sqrt();
            if planar_km <= max_planar_km {
                let age_mins = ((now - pt.recorded_at).num_seconds().max(0) / 60) as u32;
                render_points.push(BreadcrumbRenderPoint {
                    id: pt.id,
                    dx_km,
                    dy_km,
                    dz_km,
                    age_mins,
                    is_current: false,
                });
            }
        }

        render_points.push(BreadcrumbRenderPoint {
            id: self.next_id,
            dx_km: 0.0,
            dy_km: 0.0,
            dz_km: 0.0,
            age_mins: 0,
            is_current: true,
        });

        let headline = match (prox.zone, prox.nearest_id, prox.nearest_distance_km) {
            (ProximityZone::Visited, Some(id), Some(dist)) => {
                let age = format_age(prox.nearest_age_secs.unwrap_or(0));
                format!("VISITED CLOUD - {:.1} km from #{} ({})", dist, id, age)
            }
            (ProximityZone::Approaching, Some(id), Some(dist)) => {
                let age = format_age(prox.nearest_age_secs.unwrap_or(0));
                format!("ENTERING VISITED - {:.1} km from #{} ({})", dist, id, age)
            }
            (_, Some(id), Some(dist)) => {
                format!("FRESH GROUND - {:.1} km from #{}", dist, id)
            }
            _ => format!("ZONE LOCK {} - Tracking", zone_key.to_ascii_uppercase()),
        };

        let dalt_txt = last_zone_pt
            .map(|last| {
                let r_cur =
                    (body_pos.x * body_pos.x + body_pos.y * body_pos.y + body_pos.z * body_pos.z)
                        .sqrt();
                let r_last = (last.x * last.x + last.y * last.y + last.z * last.z).sqrt();
                format!("  |  dAlt {:+.1} km", (r_cur - r_last) / 1000.0)
            })
            .unwrap_or_default();

        let subline = format!(
            "{} pts ({})  |  Cloud {:.0} km{}",
            zone_pt_count,
            zone_key.to_ascii_uppercase(),
            radius,
            dalt_txt
        );

        Some(BreadcrumbOverlayInfo {
            zone: prox.zone,
            headline,
            subline,
            visited_radius_km: radius,
            radar_range_km: eff_radar_km,
            heading_rad: prox.heading_rad,
            show_screen_cloud,
            points: render_points,
            team_trails: Vec::new(),
            active_waypoint: None,
            waypoint_pins: Vec::new(),
            team_badge: None,
            visited_by: None,
        })
    }

    /// Builds the render-ready overlay state for the breadcrumb cloud & mini-map.
    ///
    /// If `live_pos` is provided (from `r_DisplayInfo` OCR), the radar centers on `live_pos`
    /// and evaluates proximity against the entire recorded trail so the color cloud glows the
    /// moment you enter a visited zone—even between 30-second breadcrumb drops.
    pub fn build_overlay_info(
        &self,
        visited_radius_km: f64,
        radar_range_km: f64,
        show_screen_cloud: bool,
        live_pos: Option<SpaceCoord>,
        now: DateTime<Utc>,
    ) -> Option<BreadcrumbOverlayInfo> {
        let radius = visited_radius_km.max(0.5);
        let eff_radar_km = if radar_range_km > 0.0 {
            radar_range_km.clamp(0.5, 5_000.0)
        } else {
            (radius * 3.0).max(10.0)
        };
        let max_planar_km = (eff_radar_km * 2.5).max(250.0);
        let (center_coord, prox, center_id, use_live) = if let Some(live) = live_pos {
            if self.points.is_empty() {
                (
                    live,
                    BreadcrumbProximity {
                        zone: ProximityZone::Clear,
                        nearest_id: None,
                        nearest_distance_km: None,
                        nearest_age_secs: None,
                        nearby_count: 0,
                        heading_rad: None,
                    },
                    0,
                    true,
                )
            } else {
                // Ignore breadcrumbs dropped within the last 30 seconds so flying straight forward
                // doesn't self-trigger, while turning around & backtracking alerts promptly.
                let p = self.evaluate_proximity_excluding_recent(live, radius, now, 30);
                (live, p, self.next_id, true)
            }
        } else {
            let current = self.points.last()?;
            let p = self.current_proximity(radius, now)?;
            (current.coord, p, current.id, false)
        };

        let mut render_points = Vec::with_capacity(self.points.len() + 1);
        let last_idx = self.points.len().saturating_sub(1);
        for (idx, pt) in self.points.iter().enumerate() {
            let dx_km = (pt.coord.x - center_coord.x) / 1000.0;
            let dy_km = (pt.coord.y - center_coord.y) / 1000.0;
            let dz_km = (pt.coord.z - center_coord.z) / 1000.0;
            let planar_km = (dx_km * dx_km + dy_km * dy_km).sqrt();
            let is_current = !use_live && idx == last_idx;
            if is_current || planar_km <= max_planar_km {
                let age_mins = ((now - pt.recorded_at).num_seconds().max(0) / 60) as u32;
                render_points.push(BreadcrumbRenderPoint {
                    id: pt.id,
                    dx_km,
                    dy_km,
                    dz_km,
                    age_mins,
                    is_current,
                });
            }
        }
        if use_live {
            render_points.push(BreadcrumbRenderPoint {
                id: center_id,
                dx_km: 0.0,
                dy_km: 0.0,
                dz_km: 0.0,
                age_mins: 0,
                is_current: true,
            });
        }

        let headline = match (prox.zone, prox.nearest_id, prox.nearest_distance_km) {
            (ProximityZone::Visited, Some(id), Some(dist)) => {
                let age = format_age(prox.nearest_age_secs.unwrap_or(0));
                format!("VISITED CLOUD - {:.1} km from #{} ({})", dist, id, age)
            }
            (ProximityZone::Approaching, Some(id), Some(dist)) => {
                let age = format_age(prox.nearest_age_secs.unwrap_or(0));
                format!("ENTERING VISITED - {:.1} km from #{} ({})", dist, id, age)
            }
            (_, Some(id), Some(dist)) => {
                if use_live {
                    format!("FRESH SPACE - LIVE ({:.1} km from #{})", dist, id)
                } else {
                    format!("FRESH SPACE - #{} ({:.1} km from #{})", center_id, dist, id)
                }
            }
            _ => {
                if use_live {
                    "LIVE TELEMETRY - Tracking".to_string()
                } else {
                    format!("TRAIL STARTED - Breadcrumb #{}", center_id)
                }
            }
        };

        let dz_txt = self
            .points
            .last()
            .and_then(|last| {
                if use_live {
                    Some((center_coord.z - last.coord.z) / 1000.0)
                } else {
                    self.points
                        .len()
                        .checked_sub(2)
                        .and_then(|i| self.points.get(i))
                        .map(|prev| (center_coord.z - prev.coord.z) / 1000.0)
                }
            })
            .map(|dz| format!("  |  dZ {:+.1} km", dz))
            .unwrap_or_default();

        let mode_tag = if use_live { "AUTO" } else { "MANUAL" };
        let subline = format!(
            "{} pts ({})  |  Cloud {:.0} km{}",
            self.points.len(),
            mode_tag,
            radius,
            dz_txt
        );

        Some(BreadcrumbOverlayInfo {
            zone: prox.zone,
            headline,
            subline,
            visited_radius_km: radius,
            radar_range_km: eff_radar_km,
            heading_rad: prox.heading_rad,
            show_screen_cloud,
            points: render_points,
            team_trails: Vec::new(),
            active_waypoint: None,
            waypoint_pins: Vec::new(),
            team_badge: None,
            visited_by: None,
        })
    }

    /// Builds the render-ready overlay state incorporating both our local trail AND all active
    /// teammates' trails (projected into the active planetary ENU or solar-system Root frame),
    /// plus optional overlap proximity warnings when entering an area swept by a teammate.
    #[allow(clippy::too_many_arguments)]
    pub fn build_overlay_info_with_team(
        &self,
        visited_radius_km: f64,
        radar_range_km: f64,
        show_screen_cloud: bool,
        live_root: Option<SpaceCoord>,
        live_body: Option<(&str, SpaceCoord)>,
        teammates: &[TeamTrailInput<'_>],
        warn_on_team_overlap: bool,
        team_member_total: usize,
        now: DateTime<Utc>,
    ) -> Option<BreadcrumbOverlayInfo> {
        let mut info = self.build_overlay_info_dual(
            visited_radius_km,
            radar_range_km,
            show_screen_cloud,
            live_root,
            live_body,
            now,
        )?;

        if team_member_total > 0 {
            info.team_badge = Some(format!("TEAM {}", team_member_total));
        }
        if teammates.is_empty() {
            return Some(info);
        }

        let radius = visited_radius_km.max(0.5);
        let approach_radius = radius * Self::APPROACHING_MULTIPLIER;
        let max_planar_km = (info.radar_range_km * 2.5).max(250.0);

        let center_root = live_root.or_else(|| self.points.last().map(|p| p.coord));
        let enu = live_body.and_then(|(_, bpos)| planetary_enu_basis(bpos));

        let mut best_team_hit: Option<(&str, f64, i64, ProximityZone)> = None;
        let mut total_team_pts = 0usize;

        for tm in teammates {
            let mut render_pts = Vec::new();

            if let Some((zone_key, body_pos)) = live_body {
                for pt in tm.points {
                    let (Some(pz), Some(pc)) = (pt.local_zone.as_deref(), pt.local_coord) else {
                        continue;
                    };
                    if !zones_match(pz, zone_key) {
                        continue;
                    }
                    total_team_pts += 1;
                    let d_km_3d = body_pos.distance_km(&pc);
                    if warn_on_team_overlap {
                        let z = if d_km_3d <= radius {
                            ProximityZone::Visited
                        } else if d_km_3d <= approach_radius {
                            ProximityZone::Approaching
                        } else {
                            ProximityZone::Clear
                        };
                        if z != ProximityZone::Clear
                            && best_team_hit
                                .map(|(_, best_d, _, _)| d_km_3d < best_d)
                                .unwrap_or(true)
                        {
                            let age_s = (now - pt.recorded_at).num_seconds().max(0);
                            best_team_hit = Some((tm.name, d_km_3d, age_s, z));
                        }
                    }

                    let d_m = [pc.x - body_pos.x, pc.y - body_pos.y, pc.z - body_pos.z];
                    let (dx_km, dy_km, dz_km) = if let Some((east, north, up)) = enu {
                        (
                            (d_m[0] * east[0] + d_m[1] * east[1] + d_m[2] * east[2]) / 1000.0,
                            (d_m[0] * north[0] + d_m[1] * north[1] + d_m[2] * north[2]) / 1000.0,
                            (d_m[0] * up[0] + d_m[1] * up[1] + d_m[2] * up[2]) / 1000.0,
                        )
                    } else {
                        (d_m[0] / 1000.0, d_m[1] / 1000.0, d_m[2] / 1000.0)
                    };
                    if (dx_km * dx_km + dy_km * dy_km).sqrt() <= max_planar_km {
                        let age_mins = ((now - pt.recorded_at).num_seconds().max(0) / 60) as u32;
                        render_pts.push(BreadcrumbRenderPoint {
                            id: pt.id,
                            dx_km,
                            dy_km,
                            dz_km,
                            age_mins,
                            is_current: false,
                        });
                    }
                }

                let live_pos_km = tm.live_body.and_then(|(tz, tc)| {
                    if !zones_match(tz, zone_key) {
                        return None;
                    }
                    let d_m = [tc.x - body_pos.x, tc.y - body_pos.y, tc.z - body_pos.z];
                    let (dx_km, dy_km) = if let Some((east, north, _)) = enu {
                        (
                            (d_m[0] * east[0] + d_m[1] * east[1] + d_m[2] * east[2]) / 1000.0,
                            (d_m[0] * north[0] + d_m[1] * north[1] + d_m[2] * north[2]) / 1000.0,
                        )
                    } else {
                        (d_m[0] / 1000.0, d_m[1] / 1000.0)
                    };
                    if (dx_km * dx_km + dy_km * dy_km).sqrt() <= max_planar_km {
                        Some((dx_km, dy_km))
                    } else {
                        None
                    }
                });

                if !render_pts.is_empty() || live_pos_km.is_some() {
                    info.team_trails.push(TeamBreadcrumbRenderTrail {
                        member_id: tm.member_id.to_string(),
                        name: tm.name.to_string(),
                        color: tm.color,
                        points: render_pts,
                        live_pos_km,
                    });
                }
            } else if let Some(c_root) = center_root {
                for pt in tm.points {
                    total_team_pts += 1;
                    let d_km_3d = c_root.distance_km(&pt.coord);
                    if warn_on_team_overlap {
                        let z = if d_km_3d <= radius {
                            ProximityZone::Visited
                        } else if d_km_3d <= approach_radius {
                            ProximityZone::Approaching
                        } else {
                            ProximityZone::Clear
                        };
                        if z != ProximityZone::Clear
                            && best_team_hit
                                .map(|(_, best_d, _, _)| d_km_3d < best_d)
                                .unwrap_or(true)
                        {
                            let age_s = (now - pt.recorded_at).num_seconds().max(0);
                            best_team_hit = Some((tm.name, d_km_3d, age_s, z));
                        }
                    }

                    let dx_km = (pt.coord.x - c_root.x) / 1000.0;
                    let dy_km = (pt.coord.y - c_root.y) / 1000.0;
                    let dz_km = (pt.coord.z - c_root.z) / 1000.0;
                    if (dx_km * dx_km + dy_km * dy_km).sqrt() <= max_planar_km {
                        let age_mins = ((now - pt.recorded_at).num_seconds().max(0) / 60) as u32;
                        render_pts.push(BreadcrumbRenderPoint {
                            id: pt.id,
                            dx_km,
                            dy_km,
                            dz_km,
                            age_mins,
                            is_current: false,
                        });
                    }
                }

                let live_pos_km = tm.live_root.and_then(|tr| {
                    let dx_km = (tr.x - c_root.x) / 1000.0;
                    let dy_km = (tr.y - c_root.y) / 1000.0;
                    if (dx_km * dx_km + dy_km * dy_km).sqrt() <= max_planar_km {
                        Some((dx_km, dy_km))
                    } else {
                        None
                    }
                });

                if !render_pts.is_empty() || live_pos_km.is_some() {
                    info.team_trails.push(TeamBreadcrumbRenderTrail {
                        member_id: tm.member_id.to_string(),
                        name: tm.name.to_string(),
                        color: tm.color,
                        points: render_pts,
                        live_pos_km,
                    });
                }
            }
        }

        if let Some((who, dist_km, age_s, tm_zone)) = best_team_hit {
            let should_take_over = match (info.zone, tm_zone) {
                (ProximityZone::Clear, ProximityZone::Approaching | ProximityZone::Visited) => true,
                (ProximityZone::Approaching, ProximityZone::Visited) => true,
                _ => false,
            };
            if should_take_over {
                info.zone = tm_zone;
                info.visited_by = Some(who.to_string());
                let age = format_age(age_s);
                info.headline = match tm_zone {
                    ProximityZone::Visited => {
                        format!(
                            "VISITED BY {} - {:.1} km ({})",
                            who.to_ascii_uppercase(),
                            dist_km,
                            age
                        )
                    }
                    ProximityZone::Approaching => {
                        format!(
                            "NEAR {} TRAIL - {:.1} km ({})",
                            who.to_ascii_uppercase(),
                            dist_km,
                            age
                        )
                    }
                    ProximityZone::Clear => info.headline,
                };
            }
        }

        if total_team_pts > 0 {
            info.subline = format!("{}  |  Team +{} pts", info.subline, total_team_pts);
        }

        Some(info)
    }

    pub fn toast_text(point: &BreadcrumbPoint, prox: &BreadcrumbProximity) -> String {
        match (prox.zone, prox.nearest_id, prox.nearest_distance_km) {
            (ProximityZone::Visited, Some(id), Some(dist)) => {
                format!(
                    "ALREADY VISITED ({:.1} km from #{}, {})",
                    dist,
                    id,
                    format_age(prox.nearest_age_secs.unwrap_or(0))
                )
            }
            (ProximityZone::Approaching, Some(id), Some(dist)) => {
                format!("ENTERING VISITED CLOUD ({:.1} km from #{})", dist, id)
            }
            (_, Some(_), Some(dist)) => {
                format!("Breadcrumb #{} logged (nearest {:.1} km)", point.id, dist)
            }
            _ => format!("Breadcrumb #{} logged", point.id),
        }
    }
}

pub fn format_age(secs: i64) -> String {
    if secs < 60 {
        format!("{}s ago", secs.max(0))
    } else if secs < 3600 {
        format!("{}m ago", secs / 60)
    } else {
        format!("{}h {}m ago", secs / 3600, (secs % 3600) / 60)
    }
}

/// Filters noisy low-contrast `r_DisplayInfo` OCR reads so single-frame misreads never pollute
/// the breadcrumb trail, while allowing smooth sub-quantum flight and Quantum Travel jumps.
#[derive(Debug, Default)]
pub struct DisplayInfoStabilizer {
    last_accepted: Option<(SpaceCoord, DateTime<Utc>)>,
    pending: Option<(SpaceCoord, DateTime<Utc>)>,
    last_drop: Option<(SpaceCoord, DateTime<Utc>)>,
}

impl DisplayInfoStabilizer {
    /// Minimum movement in meters required before an automatic timer tick drops a new breadcrumb.
    pub const MIN_AUTO_DROP_DISTANCE_M: f64 = 250.0;

    pub fn reset(&mut self) {
        self.last_accepted = None;
        self.pending = None;
        self.last_drop = None;
    }

    pub fn note_manual_drop(&mut self, coord: SpaceCoord, now: DateTime<Utc>) {
        self.last_accepted = Some((coord, now));
        self.last_drop = Some((coord, now));
        self.pending = None;
    }

    /// Validates an OCR coordinate candidate. Returns `Some(accepted_coord)` if trustworthy.
    pub fn ingest(
        &mut self,
        coord: SpaceCoord,
        dual_line_confirmed: bool,
        now: DateTime<Utc>,
    ) -> Option<SpaceCoord> {
        if let Some((prev, prev_ts)) = self.last_accepted {
            let dt = ((now - prev_ts).num_milliseconds().max(100) as f64) / 1000.0;
            let max_plausible_km = (dt * 2.5).clamp(1.5, 45.0);
            if coord.distance_km(&prev) <= max_plausible_km {
                self.last_accepted = Some((coord, now));
                self.pending = None;
                return Some(coord);
            }
            // Large jump (> max_plausible_km): even if dual_line_confirmed (both stacked lines
            // can clip the same leading digits over bright sky), require 2 consecutive consistent
            // frames before accepting so a single OCR glitch can never bounce by 40,000 Mm.
        } else if dual_line_confirmed {
            // Very first lock with dual-line confirmation: accept immediately.
            self.last_accepted = Some((coord, now));
            self.pending = None;
            return Some(coord);
        }

        // First reading or large jump (Quantum Travel vs OCR misread): require 2 consistent reads
        if let Some((pend, pend_ts)) = self.pending {
            let dt = ((now - pend_ts).num_milliseconds().max(100) as f64) / 1000.0;
            if dt <= 25.0 && coord.distance_km(&pend) <= (dt * 2.5).clamp(1.5, 25.0) {
                self.last_accepted = Some((coord, now));
                self.pending = None;
                return Some(coord);
            }
        }

        self.pending = Some((coord, now));
        None
    }

    /// Returns `true` if enough time has elapsed (and ship moved >= 250 m) to drop an automatic breadcrumb.
    pub fn should_auto_drop(
        &mut self,
        coord: SpaceCoord,
        interval_secs: i64,
        now: DateTime<Utc>,
    ) -> bool {
        let interval = interval_secs.clamp(5, 300);
        match self.last_drop {
            None => {
                self.last_drop = Some((coord, now));
                true
            }
            Some((prev, prev_ts)) => {
                let elapsed = (now - prev_ts).num_seconds();
                if elapsed >= interval && coord.distance_m(&prev) >= Self::MIN_AUTO_DROP_DISTANCE_M
                {
                    self.last_drop = Some((coord, now));
                    true
                } else {
                    false
                }
            }
        }
    }
}

/// Filters noisy single-frame OCR glitches on planetary/moon local body coordinates
/// (`Zone: OOC_Stanton_1_Hurston Pos: ...`, `Zone: pyr06 Pos: ...`) while accepting smooth
/// sub-quantum movement, OCR zone-label variations, and zone transitions.
#[derive(Debug, Default)]
pub struct LocalBodyStabilizer {
    last_accepted: Option<(String, String, SpaceCoord, DateTime<Utc>)>,
    pending: Option<(String, String, SpaceCoord, DateTime<Utc>)>,
    pending_ambiguous: Option<(SpaceCoord, DateTime<Utc>)>,
    last_drop: Option<(String, SpaceCoord, DateTime<Utc>)>,
}

impl LocalBodyStabilizer {
    pub const MIN_AUTO_DROP_DISTANCE_M: f64 = 250.0;

    pub fn reset(&mut self) {
        self.last_accepted = None;
        self.pending = None;
        self.pending_ambiguous = None;
        self.last_drop = None;
    }

    /// Returns `true` if a 1st planetary body reading is awaiting a 2nd confirming frame.
    pub fn has_pending(&self) -> bool {
        self.pending.is_some() || self.pending_ambiguous.is_some()
    }

    /// Returns a fresh (`<= 5s`) pending concrete body reading for immediate use if the user
    /// saves a POI right before the 2nd confirming OCR frame arrives.
    pub fn recent_pending(&self, now: DateTime<Utc>) -> Option<(String, String, SpaceCoord)> {
        let (disp, key, coord, ts) = self.pending.as_ref()?;
        let age_s = (now - *ts).num_milliseconds() as f64 / 1000.0;
        if (0.0..=5.0).contains(&age_s) && !key.is_empty() {
            Some((disp.clone(), key.clone(), *coord))
        } else {
            None
        }
    }

    pub fn should_auto_drop(
        &mut self,
        norm_key: &str,
        coord: SpaceCoord,
        interval_secs: i64,
        now: DateTime<Utc>,
    ) -> bool {
        let interval = interval_secs.clamp(5, 300);
        match &self.last_drop {
            None => {
                self.last_drop = Some((norm_key.to_string(), coord, now));
                true
            }
            Some((prev_key, prev_coord, prev_ts)) => {
                let same_zone = zones_match(prev_key, norm_key);
                let elapsed = (now - *prev_ts).num_seconds();
                if !same_zone
                    || (elapsed >= interval
                        && coord.distance_m(prev_coord) >= Self::MIN_AUTO_DROP_DISTANCE_M)
                {
                    self.last_drop = Some((norm_key.to_string(), coord, now));
                    true
                } else {
                    false
                }
            }
        }
    }

    /// Validates a concrete planetary/moon body OCR reading `(display_name, norm_key, coord)`.
    pub fn ingest(
        &mut self,
        display_name: String,
        norm_key: String,
        coord: SpaceCoord,
        now: DateTime<Utc>,
    ) -> Option<(String, String, SpaceCoord)> {
        let canon_key = normalize_zone_key(&norm_key);
        if canon_key.is_empty() {
            return self.ingest_ambiguous(coord, now);
        }

        if let Some((_, prev_key, prev_coord, prev_ts)) = &self.last_accepted {
            let dt_s = ((now - *prev_ts).num_milliseconds().max(100) as f64) / 1000.0;
            if zones_match(prev_key, &canon_key) && dt_s <= 60.0 {
                // Sub-quantum flight around/on a planet is <= ~1,500 m/s; reject single-digit
                // OCR teleports (e.g. 2-3 km jumps in 0.2 s) so heading never gets poisoned.
                let max_plausible_m = (dt_s * 1_600.0).clamp(350.0, 12_000.0);
                if coord.distance_m(prev_coord) <= max_plausible_m {
                    let out = (display_name, canon_key, coord);
                    self.last_accepted = Some((out.0.clone(), out.1.clone(), out.2, now));
                    self.pending = None;
                    self.pending_ambiguous = None;
                    return Some(out);
                }
            }
        }

        // First reading in a zone or large jump (e.g. orbital QT): confirm with 2 consistent frames
        if let Some((_, pend_key, pend_coord, pend_ts)) = &self.pending {
            let dt_s = ((now - *pend_ts).num_milliseconds().max(100) as f64) / 1000.0;
            let max_plausible_m = (dt_s * 1_600.0).clamp(350.0, 12_000.0);
            if zones_match(pend_key, &canon_key)
                && dt_s <= 20.0
                && coord.distance_m(pend_coord) <= max_plausible_m
            {
                let out = (display_name, canon_key, coord);
                self.last_accepted = Some((out.0.clone(), out.1.clone(), out.2, now));
                self.pending = None;
                self.pending_ambiguous = None;
                return Some(out);
            }
        }

        // If a prior frame saw an ambiguous "OOC" prefix at the exact same planetary local
        // coordinates, this concrete planet reading confirms the lock immediately!
        if let Some((amb_coord, amb_ts)) = self.pending_ambiguous {
            let dt_s = ((now - amb_ts).num_milliseconds().max(100) as f64) / 1000.0;
            let max_plausible_m = (dt_s * 1_600.0).clamp(350.0, 12_000.0);
            if dt_s <= 20.0 && coord.distance_m(&amb_coord) <= max_plausible_m {
                let out = (display_name, canon_key, coord);
                self.last_accepted = Some((out.0.clone(), out.1.clone(), out.2, now));
                self.pending = None;
                self.pending_ambiguous = None;
                return Some(out);
            }
        }

        self.pending = Some((display_name, canon_key, coord, now));
        None
    }

    /// Processes a planetary-scale local coordinate whose zone label was truncated by OCR to a
    /// generic prefix (e.g. `"OOC"`). Preserves continuity of an already-locked planet or confirms
    /// a pending concrete planet at the same 3D local coordinates — never locks `"ooc"` on its own.
    pub fn ingest_ambiguous(
        &mut self,
        coord: SpaceCoord,
        now: DateTime<Utc>,
    ) -> Option<(String, String, SpaceCoord)> {
        if let Some((prev_disp, prev_key, prev_coord, prev_ts)) = self.last_accepted.clone() {
            let dt_s = ((now - prev_ts).num_milliseconds().max(100) as f64) / 1000.0;
            let max_plausible_m = (dt_s * 1_600.0).clamp(350.0, 12_000.0);
            if dt_s <= 60.0 && coord.distance_m(&prev_coord) <= max_plausible_m {
                let out = (prev_disp, prev_key, coord);
                self.last_accepted = Some((out.0.clone(), out.1.clone(), out.2, now));
                self.pending_ambiguous = None;
                return Some(out);
            }
        }

        if let Some((pend_disp, pend_key, pend_coord, pend_ts)) = self.pending.clone() {
            let dt_s = ((now - pend_ts).num_milliseconds().max(100) as f64) / 1000.0;
            let max_plausible_m = (dt_s * 1_600.0).clamp(350.0, 12_000.0);
            if dt_s <= 20.0 && coord.distance_m(&pend_coord) <= max_plausible_m {
                let out = (pend_disp, pend_key, coord);
                self.last_accepted = Some((out.0.clone(), out.1.clone(), out.2, now));
                self.pending = None;
                self.pending_ambiguous = None;
                return Some(out);
            }
        }

        self.pending_ambiguous = Some((coord, now));
        None
    }
}
