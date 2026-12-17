use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// User configuration.
///
/// Non-secret settings live in `~/Library/Application Support/ProxyOpenAIApp/config.json`.
/// Secrets (`OPENAI_API_KEY`, `PROXY_API_KEY`) live in `.env` next to it, or in
/// process environment variables, which take precedence. Secrets are never
/// written to `config.json`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Config {
    /// Upstream provider preset: "openai" or "openrouter". Sets the default base URL in the UI.
    pub provider: String,
    /// Upstream API key. Env/.env name: `OPENAI_API_KEY`.
    pub openai_api_key: String,
    /// Optional key clients must send to the proxy. Env/.env name: `PROXY_API_KEY`.
    pub anthropic_api_key: String,
    pub openai_base_url: String,
    pub port: u16,
    /// Model for opus requests.
    pub big_model: String,
    /// Model for sonnet requests.
    pub middle_model: String,
    /// Model for haiku requests.
    pub small_model: String,
    pub max_tokens_limit: u64,
    pub min_tokens_limit: u64,
    /// Read timeout for upstream responses, seconds.
    pub request_timeout_secs: u64,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            provider: "openai".into(),
            openai_api_key: String::new(),
            anthropic_api_key: String::new(),
            openai_base_url: "https://api.openai.com/v1".into(),
            port: 8082,
            big_model: "gpt-4o".into(),
            middle_model: "gpt-4o".into(),
            small_model: "gpt-4o-mini".into(),
            max_tokens_limit: 4096,
            min_tokens_limit: 100,
            request_timeout_secs: 90,
        }
    }
}

impl Config {
    /// Check values that would break the proxy. Does not require an API key.
    pub fn validate(&self) -> Result<(), String> {
        if provider_base_url(&self.provider).is_none() {
            return Err("provider must be openai or openrouter".into());
        }
        if self.port == 0 {
            return Err("port must be 1-65535".into());
        }
        if !(self.openai_base_url.starts_with("http://") || self.openai_base_url.starts_with("https://")) {
            return Err("OpenAI base URL must start with http:// or https://".into());
        }
        if self.max_tokens_limit == 0 || self.min_tokens_limit == 0 {
            return Err("token limits must be at least 1".into());
        }
        if self.min_tokens_limit > self.max_tokens_limit {
            return Err("min tokens limit cannot exceed max tokens limit".into());
        }
        if self.request_timeout_secs == 0 {
            return Err("timeout must be at least 1 second".into());
        }
        Ok(())
    }
}

/// Base URL for a known provider preset.
pub fn provider_base_url(provider: &str) -> Option<&'static str> {
    match provider {
        "openai" => Some("https://api.openai.com/v1"),
        "openrouter" => Some("https://openrouter.ai/api/v1"),
        _ => None,
    }
}

type EnvMap = BTreeMap<String, String>;

const OPENAI_KEY_ENV: &str = "OPENAI_API_KEY";
const PROXY_KEY_ENV: &str = "PROXY_API_KEY";

fn app_dir() -> Result<PathBuf, String> {
    let home = std::env::var("HOME").map_err(|_| "HOME not set".to_string())?;
    Ok(PathBuf::from(home).join("Library/Application Support/ProxyOpenAIApp"))
}

pub fn config_path() -> Result<PathBuf, String> {
    Ok(app_dir()?.join("config.json"))
}

/// Path of the secrets file (`.env`).
pub fn env_path() -> Result<PathBuf, String> {
    Ok(app_dir()?.join(".env"))
}

/// Parse `KEY=VALUE` lines. Supports `#` comments, blank lines, `export `, and quoted values.
fn parse_env(text: &str) -> EnvMap {
    let mut map = EnvMap::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = line.strip_prefix("export ").unwrap_or(line);
        if let Some((k, v)) = line.split_once('=') {
            let v = v.trim().trim_matches(|c| c == '"' || c == '\'');
            map.insert(k.trim().to_string(), v.to_string());
        }
    }
    map
}

fn read_env_file() -> Result<EnvMap, String> {
    let path = env_path()?;
    if !path.exists() {
        return Ok(EnvMap::new());
    }
    let text = fs::read_to_string(&path).map_err(|e| format!("read .env: {e}"))?;
    Ok(parse_env(&text))
}

fn write_env_file(map: &EnvMap) -> Result<(), String> {
    let path = env_path()?;
    ensure_dir(&path)?;
    let mut out = String::from("# ProxyOpenAIApp secrets. Keep private. Do not commit.\n");
    for (k, v) in map {
        out.push_str(&format!("{k}={v}\n"));
    }
    fs::write(&path, out).map_err(|e| format!("write .env: {e}"))?;
    restrict_permissions(&path);
    Ok(())
}

fn write_public_config(cfg: &Config) -> Result<(), String> {
    let path = config_path()?;
    ensure_dir(&path)?;
    let text = serde_json::to_string_pretty(cfg).map_err(|e| format!("serialize config: {e}"))?;
    fs::write(&path, text).map_err(|e| format!("write config: {e}"))?;
    restrict_permissions(&path);
    Ok(())
}

fn ensure_dir(path: &PathBuf) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| format!("create config dir: {e}"))?;
    }
    Ok(())
}

/// Fill secret fields from process env first, then `.env`. Empty values are ignored.
fn apply_secrets(cfg: &mut Config, env: &EnvMap) {
    let get = |name: &str| {
        std::env::var(name)
            .ok()
            .filter(|v| !v.is_empty())
            .or_else(|| env.get(name).cloned().filter(|v| !v.is_empty()))
    };
    if let Some(v) = get(OPENAI_KEY_ENV) {
        cfg.openai_api_key = v;
    }
    if let Some(v) = get(PROXY_KEY_ENV) {
        cfg.anthropic_api_key = v;
    }
}

/// Load config and secrets. Creates defaults on first run.
/// Keys found in an older `config.json` are moved to `.env`.
pub fn load_or_create() -> Result<Config, String> {
    let path = config_path()?;
    let mut cfg = if path.exists() {
        let text = fs::read_to_string(&path).map_err(|e| format!("read config: {e}"))?;
        serde_json::from_str::<Config>(&text).map_err(|e| format!("invalid config.json: {e}"))?
    } else {
        let c = Config::default();
        write_public_config(&c)?;
        c
    };

    let mut env = read_env_file()?;
    let mut migrated = false;
    if !cfg.openai_api_key.is_empty() {
        env.entry(OPENAI_KEY_ENV.into()).or_insert(cfg.openai_api_key.clone());
        cfg.openai_api_key.clear();
        migrated = true;
    }
    if !cfg.anthropic_api_key.is_empty() {
        env.entry(PROXY_KEY_ENV.into()).or_insert(cfg.anthropic_api_key.clone());
        cfg.anthropic_api_key.clear();
        migrated = true;
    }
    if migrated {
        write_env_file(&env)?;
        write_public_config(&cfg)?;
    }

    apply_secrets(&mut cfg, &env);
    Ok(cfg)
}

/// Save settings. Secrets go to `.env`; `config.json` keeps non-secret fields only.
pub fn save(cfg: &Config) -> Result<(), String> {
    let mut env = read_env_file()?;
    env.insert(OPENAI_KEY_ENV.into(), cfg.openai_api_key.clone());
    env.insert(PROXY_KEY_ENV.into(), cfg.anthropic_api_key.clone());
    write_env_file(&env)?;

    let mut public = cfg.clone();
    public.openai_api_key.clear();
    public.anthropic_api_key.clear();
    write_public_config(&public)
}

#[cfg(unix)]
fn restrict_permissions(path: &PathBuf) {
    use std::os::unix::fs::PermissionsExt;
    let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
}

#[cfg(not(unix))]
fn restrict_permissions(_path: &PathBuf) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_env_lines() {
        let m = parse_env("# c\n\nOPENAI_API_KEY=sk-test\nexport PROXY_API_KEY=\"abc\"\nBAD LINE\n");
        assert_eq!(m.get("OPENAI_API_KEY").map(String::as_str), Some("sk-test"));
        assert_eq!(m.get("PROXY_API_KEY").map(String::as_str), Some("abc"));
        assert_eq!(m.len(), 2);
    }
}
