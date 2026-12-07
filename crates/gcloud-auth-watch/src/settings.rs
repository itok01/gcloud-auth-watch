//! Shared user settings (`config.toml`) read by the CLI, the shell prompt and every tray app,
//! so that all of them agree on the session length used for the countdown.

use serde::{Deserialize, Serialize};
use std::env;
use std::fs;
use std::path::PathBuf;

pub const DEFAULT_SESSION_HOURS: u64 = 16;
pub const DEFAULT_WARN_MINUTES: u64 = 30;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SharedConfig {
    /// Google Cloud session control (reauthentication) length in hours. 0 disables the countdown.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_hours: Option<u64>,
    /// Minutes before the estimated expiry at which the status turns "expiring soon".
    #[serde(skip_serializing_if = "Option::is_none")]
    pub warn_minutes: Option<u64>,
}

impl SharedConfig {
    /// `$GCLOUD_AUTH_WATCH_CONFIG`, otherwise
    /// `~/.config/gcloud-auth-watch/config.toml` (`$XDG_CONFIG_HOME` honoured) on macOS / Linux and
    /// `%APPDATA%\gcloud-auth-watch\config.toml` on Windows.
    pub fn path() -> Option<PathBuf> {
        if let Some(p) = env::var_os("GCLOUD_AUTH_WATCH_CONFIG") {
            if !p.is_empty() {
                return Some(PathBuf::from(p));
            }
        }
        default_config_dir().map(|d| d.join("gcloud-auth-watch").join("config.toml"))
    }

    pub fn exists() -> bool {
        Self::path().is_some_and(|p| p.is_file())
    }

    /// Never fails: a missing or malformed file yields the built-in defaults.
    pub fn load() -> Self {
        Self::path()
            .and_then(|p| fs::read_to_string(p).ok())
            .and_then(|raw| toml::from_str(&raw).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) -> Result<PathBuf, String> {
        let path =
            Self::path().ok_or_else(|| "Could not determine config directory".to_string())?;
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)
                .map_err(|e| format!("Failed to create {}: {e}", dir.display()))?;
        }
        let body =
            toml::to_string_pretty(self).map_err(|e| format!("Failed to serialize config: {e}"))?;
        let contents = format!(
            "# gcloud-auth-watch shared settings (CLI, shell prompt and tray apps)\n{body}"
        );
        let tmp = path.with_extension(format!("toml.{}.tmp", std::process::id()));
        fs::write(&tmp, contents).map_err(|e| format!("Failed to write {}: {e}", tmp.display()))?;
        fs::rename(&tmp, &path).map_err(|e| {
            let _ = fs::remove_file(&tmp);
            format!("Failed to replace {}: {e}", path.display())
        })?;
        Ok(path)
    }

    pub fn session_hours(&self) -> u64 {
        self.session_hours.unwrap_or(DEFAULT_SESSION_HOURS)
    }

    pub fn warn_minutes(&self) -> u64 {
        self.warn_minutes.unwrap_or(DEFAULT_WARN_MINUTES)
    }
}

/// An explicit CLI flag wins; otherwise the shared config file; otherwise the built-in default.
pub fn resolve_session_hours(flag: Option<u64>) -> u64 {
    flag.unwrap_or_else(|| SharedConfig::load().session_hours())
}

pub fn resolve_warn_minutes(flag: Option<u64>) -> u64 {
    flag.unwrap_or_else(|| SharedConfig::load().warn_minutes())
}

#[cfg(windows)]
fn default_config_dir() -> Option<PathBuf> {
    dirs::config_dir()
}

#[cfg(not(windows))]
fn default_config_dir() -> Option<PathBuf> {
    env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| dirs::home_dir().map(|h| h.join(".config")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_when_empty() {
        let cfg: SharedConfig = toml::from_str("").unwrap();
        assert_eq!(cfg.session_hours(), 16);
        assert_eq!(cfg.warn_minutes(), 30);
    }

    #[test]
    fn parses_values_and_ignores_unknown_keys() {
        let cfg: SharedConfig = toml::from_str("session_hours = 12\nfuture_key = true\n").unwrap();
        assert_eq!(cfg.session_hours(), 12);
        assert_eq!(cfg.warn_minutes(), 30);
    }

    #[test]
    fn round_trips() {
        let cfg = SharedConfig {
            session_hours: Some(0),
            warn_minutes: Some(45),
        };
        let back: SharedConfig = toml::from_str(&toml::to_string_pretty(&cfg).unwrap()).unwrap();
        assert_eq!(back, cfg);
    }
}
