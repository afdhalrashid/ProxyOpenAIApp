//! Writes this app's proxy settings into `~/.claude/settings.json` (the `env` block).
//!
//! Safety rules:
//! - Every top-level key and every other `env` key is kept as is.
//! - Only the proxy keys below are set. Their values are replaced, so a value left
//!   by another proxy (e.g. Copilot Proxy) cannot keep taking precedence.
//! - Invalid JSON is never overwritten.
//! - The original file is copied to `settings.json.bak-<unix-time>` before the first write.

use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{json, Map, Value};

/// Env keys this app owns.
const BASE_URL: &str = "ANTHROPIC_BASE_URL";
const AUTH_TOKEN: &str = "ANTHROPIC_AUTH_TOKEN";

/// Result of applying settings, for display in the UI.
#[derive(Debug)]
pub struct Applied {
    pub path: PathBuf,
    /// Whether the file content actually changed.
    pub changed: bool,
}

fn settings_path() -> Result<PathBuf, String> {
    let home = std::env::var("HOME").map_err(|_| "HOME is not set".to_string())?;
    Ok(PathBuf::from(home).join(".claude").join("settings.json"))
}

/// Set `ANTHROPIC_BASE_URL` and `ANTHROPIC_AUTH_TOKEN` in the Claude Code env block.
pub fn apply(base_url: &str, auth_token: &str) -> Result<Applied, String> {
    apply_at(&settings_path()?, base_url, auth_token)
}

fn apply_at(path: &PathBuf, base_url: &str, auth_token: &str) -> Result<Applied, String> {
    let (mut root, existed) = read_root(path)?;

    let env = root
        .entry("env")
        .or_insert_with(|| Value::Object(Map::new()));
    let env = env
        .as_object_mut()
        .ok_or_else(|| format!("{}: \"env\" is not an object; not changed", path.display()))?;

    let before = env.clone();
    env.insert(BASE_URL.into(), json!(base_url));
    env.insert(AUTH_TOKEN.into(), json!(auth_token));
    let changed = *env != before;

    if !changed && existed {
        return Ok(Applied {
            path: path.clone(),
            changed: false,
        });
    }

    if existed {
        backup(path)?;
    }
    write_atomic(path, &Value::Object(root))?;
    Ok(Applied {
        path: path.clone(),
        changed: true,
    })
}

/// Remove this app's keys from the `env` block. The original has neither key.
/// Every other key is kept. The current file is backed up first.
pub fn restore() -> Result<Applied, String> {
    let path = settings_path()?;
    let (mut root, existed) = read_root(&path)?;
    if !existed {
        return Err("no settings.json found; nothing to restore".into());
    }
    let mut changed = false;
    if let Some(env) = root.get_mut("env").and_then(Value::as_object_mut) {
        changed |= env.remove(BASE_URL).is_some();
        changed |= env.remove(AUTH_TOKEN).is_some();
        if env.is_empty() {
            root.remove("env");
        }
    }
    if changed {
        backup(&path)?;
        write_atomic(&path, &Value::Object(root))?;
    }
    Ok(Applied {
        path,
        changed,
    })
}

/// Returns the parsed root object, or an empty one if the file is missing.
fn read_root(path: &PathBuf) -> Result<(Map<String, Value>, bool), String> {
    match fs::read_to_string(path) {
        Ok(text) => {
            let v: Value = serde_json::from_str(&text)
                .map_err(|e| format!("{} is not valid JSON ({e}); not changed", path.display()))?;
            match v {
                Value::Object(map) => Ok((map, true)),
                _ => Err(format!("{} is not a JSON object; not changed", path.display())),
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok((Map::new(), false)),
        Err(e) => Err(format!("read {}: {e}", path.display())),
    }
}

fn backup(path: &PathBuf) -> Result<(), String> {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let name = format!(
        "{}.bak-{secs}",
        path.file_name().and_then(|n| n.to_str()).unwrap_or("settings.json")
    );
    let dest = path.with_file_name(name);
    fs::copy(path, &dest).map_err(|e| format!("backup to {}: {e}", dest.display()))?;
    Ok(())
}

fn write_atomic(path: &PathBuf, value: &Value) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| format!("create {}: {e}", dir.display()))?;
    }
    let text = serde_json::to_string_pretty(value).map_err(|e| e.to_string())? + "\n";
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, text).map_err(|e| format!("write {}: {e}", tmp.display()))?;
    fs::rename(&tmp, path).map_err(|e| format!("replace {}: {e}", path.display()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("pxy-claude-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn replaces_proxy_keys_and_keeps_everything_else() {
        let dir = temp_dir("merge");
        let path = dir.join("settings.json");
        fs::write(&path, r#"{"model":"opus","env":{"ANTHROPIC_BASE_URL":"http://127.0.0.1:4141","ANTHROPIC_AUTH_TOKEN":"old","KEEP_ME":"1"}}"#).unwrap();

        let a = apply_at(&path, "http://127.0.0.1:8082", "newtoken").unwrap();
        assert!(a.changed);

        let v: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(v["model"], "opus");
        assert_eq!(v["env"]["ANTHROPIC_BASE_URL"], "http://127.0.0.1:8082");
        assert_eq!(v["env"]["ANTHROPIC_AUTH_TOKEN"], "newtoken");
        assert_eq!(v["env"]["KEEP_ME"], "1");
        assert!(fs::read_dir(&dir).unwrap().any(|e| e.unwrap().file_name().to_string_lossy().contains(".bak-")));
    }

    #[test]
    fn second_apply_is_noop() {
        let dir = temp_dir("noop");
        let path = dir.join("settings.json");
        apply_at(&path, "http://127.0.0.1:8082", "dummy").unwrap();
        let again = apply_at(&path, "http://127.0.0.1:8082", "dummy").unwrap();
        assert!(!again.changed);
    }

    #[test]
    fn invalid_json_is_not_touched() {
        let dir = temp_dir("bad");
        let path = dir.join("settings.json");
        fs::write(&path, "{ not json").unwrap();
        assert!(apply_at(&path, "http://x", "dummy").is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "{ not json");
    }
}
