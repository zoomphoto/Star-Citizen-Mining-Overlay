use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

/// Embeds optional Firebase Realtime Database defaults at compile time from either:
/// 1. Environment variables (`SC_OVERLAY_FIREBASE_URL`, `SC_OVERLAY_FIREBASE_API_KEY`) — ideal for CI/GitHub Secrets
/// 2. A gitignored workspace-root file `firebase.local.env` — ideal for local release builds
///
/// Nothing sensitive is ever committed to the repository; if neither is provided, the app
/// compiles cleanly with empty defaults and allows custom configuration in the Advanced panel.
fn main() {
    println!("cargo:rerun-if-env-changed=SC_OVERLAY_FIREBASE_URL");
    println!("cargo:rerun-if-env-changed=SC_OVERLAY_FIREBASE_API_KEY");

    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap_or_default());
    let local_env_path = manifest_dir.join("..").join("..").join("firebase.local.env");
    println!("cargo:rerun-if-changed={}", local_env_path.display());

    let file_vars = parse_dotenv(&local_env_path);

    let url = resolve_var("SC_OVERLAY_FIREBASE_URL", &file_vars);
    let api_key = resolve_var("SC_OVERLAY_FIREBASE_API_KEY", &file_vars);

    println!("cargo:rustc-env=SC_OVERLAY_EMBEDDED_FIREBASE_URL={}", url);
    println!(
        "cargo:rustc-env=SC_OVERLAY_EMBEDDED_FIREBASE_API_KEY={}",
        api_key
    );
}

fn resolve_var(key: &str, file_vars: &HashMap<String, String>) -> String {
    if let Ok(v) = std::env::var(key) {
        let trimmed = v.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    file_vars.get(key).cloned().unwrap_or_default()
}

fn parse_dotenv(path: &PathBuf) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let Ok(contents) = fs::read_to_string(path) else {
        return map;
    };
    for raw_line in contents.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let key = k.trim();
        let mut val = v.trim();
        if (val.starts_with('"') && val.ends_with('"') && val.len() >= 2)
            || (val.starts_with('\'') && val.ends_with('\'') && val.len() >= 2)
        {
            val = &val[1..val.len() - 1];
        }
        if !key.is_empty() && !val.is_empty() {
            map.insert(key.to_string(), val.to_string());
        }
    }
    map
}
