use serde::Deserialize;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

#[derive(Debug, Clone)]
pub struct GcloudPaths {
    pub config_dir: PathBuf,
    pub adc_file: PathBuf,
    pub active_config_name: String,
    pub active_config_file: PathBuf,
    pub cache_dir: PathBuf,
    pub cache_file: PathBuf,
}

impl GcloudPaths {
    pub fn resolve() -> Result<Self, String> {
        let config_dir = match env::var_os("CLOUDSDK_CONFIG") {
            Some(dir) if !dir.is_empty() => PathBuf::from(dir),
            _ => default_gcloud_config_dir()?,
        };

        let adc_file = match env::var_os("GOOGLE_APPLICATION_CREDENTIALS") {
            Some(path) if !path.is_empty() => PathBuf::from(path),
            _ => config_dir.join("application_default_credentials.json"),
        };

        let active_config_name = match env::var("CLOUDSDK_ACTIVE_CONFIG_NAME") {
            Ok(val) if !val.trim().is_empty() => val.trim().to_string(),
            _ => fs::read_to_string(config_dir.join("active_config"))
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "default".to_string()),
        };

        let active_config_file = config_dir
            .join("configurations")
            .join(format!("config_{active_config_name}"));

        let cache_dir = resolve_cache_dir()?;
        let cache_file = match env::var_os("GCLOUD_AUTH_WATCH_CACHE") {
            Some(p) if !p.is_empty() => PathBuf::from(p),
            _ => cache_dir.join("status.json"),
        };

        Ok(Self {
            config_dir,
            adc_file,
            active_config_name,
            active_config_file,
            cache_dir,
            cache_file,
        })
    }

    pub fn adc_mtime_unix(&self) -> Option<i64> {
        let meta = fs::metadata(&self.adc_file).ok()?;
        let modified = meta.modified().ok()?;
        let dur = modified.duration_since(UNIX_EPOCH).ok()?;
        Some(dur.as_secs() as i64)
    }
}

#[cfg(windows)]
fn default_gcloud_config_dir() -> Result<PathBuf, String> {
    if let Some(appdata) = env::var_os("APPDATA") {
        if !appdata.is_empty() {
            return Ok(PathBuf::from(appdata).join("gcloud"));
        }
    }
    let cfg = dirs::config_dir()
        .ok_or_else(|| "Could not determine Windows APPDATA directory".to_string())?;
    Ok(cfg.join("gcloud"))
}

#[cfg(not(windows))]
fn default_gcloud_config_dir() -> Result<PathBuf, String> {
    let home =
        dirs::home_dir().ok_or_else(|| "Could not determine home directory".to_string())?;
    Ok(home.join(".config").join("gcloud"))
}

#[cfg(windows)]
fn resolve_cache_dir() -> Result<PathBuf, String> {
    let base = dirs::cache_dir()
        .or_else(dirs::config_dir)
        .ok_or_else(|| "Could not determine Windows LOCALAPPDATA cache directory".to_string())?;
    Ok(base.join("gcloud-auth-watch"))
}

#[cfg(not(windows))]
fn resolve_cache_dir() -> Result<PathBuf, String> {
    // Use $XDG_CACHE_HOME or ~/.cache uniformly across Linux and macOS so both
    // Zsh/Bash shells and GUI tray apps share the exact same cache path.
    if let Some(xdg) = env::var_os("XDG_CACHE_HOME") {
        if !xdg.is_empty() {
            return Ok(PathBuf::from(xdg).join("gcloud-auth-watch"));
        }
    }
    let home =
        dirs::home_dir().ok_or_else(|| "Could not determine home directory".to_string())?;
    Ok(home.join(".cache").join("gcloud-auth-watch"))
}

#[derive(Debug, Clone, Default)]
pub struct ActiveConfigInfo {
    pub account: Option<String>,
    pub project: Option<String>,
    pub region: Option<String>,
    pub impersonate_service_account: Option<String>,
}

impl ActiveConfigInfo {
    pub fn load(paths: &GcloudPaths) -> Self {
        let mut info = fs::read_to_string(&paths.active_config_file)
            .ok()
            .map(|content| Self::parse_ini(&content))
            .unwrap_or_default();

        if let Ok(account) = env::var("CLOUDSDK_CORE_ACCOUNT") {
            if !account.trim().is_empty() {
                info.account = Some(account.trim().to_string());
            }
        }
        if let Ok(project) = env::var("CLOUDSDK_CORE_PROJECT") {
            if !project.trim().is_empty() {
                info.project = Some(project.trim().to_string());
            }
        }
        info
    }

    pub fn parse_ini(content: &str) -> Self {
        let mut info = Self::default();
        let mut current_section = String::new();

        for raw_line in content.lines() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
                continue;
            }
            if line.starts_with('[') && line.ends_with(']') {
                current_section = line[1..line.len() - 1].trim().to_ascii_lowercase();
                continue;
            }
            if let Some((key, value)) = line.split_once('=') {
                let k = key.trim().to_ascii_lowercase();
                let v = value.trim();
                if v.is_empty() {
                    continue;
                }
                match (current_section.as_str(), k.as_str()) {
                    ("core", "account") => info.account = Some(v.to_string()),
                    ("core", "project") => info.project = Some(v.to_string()),
                    ("compute", "region") => info.region = Some(v.to_string()),
                    ("auth", "impersonate_service_account") => {
                        info.impersonate_service_account = Some(v.to_string())
                    }
                    _ => {}
                }
            }
        }
        info
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct AdcFile {
    #[serde(rename = "type")]
    pub cred_type: Option<String>,
    pub client_id: Option<String>,
    pub client_secret: Option<String>,
    pub refresh_token: Option<String>,
    pub quota_project_id: Option<String>,
    pub client_email: Option<String>,
    pub service_account_impersonation_url: Option<String>,
    pub source_credentials: Option<Box<AdcFile>>,
}

impl AdcFile {
    pub fn load(path: &Path) -> Result<Self, String> {
        let raw = fs::read_to_string(path)
            .map_err(|e| format!("Failed to read ADC file {}: {e}", path.display()))?;
        serde_json::from_str(&raw)
            .map_err(|e| format!("Failed to parse ADC JSON {}: {e}", path.display()))
    }

    pub fn oauth_user_credentials(&self) -> Option<(&str, &str, &str)> {
        match self.cred_type.as_deref() {
            Some("authorized_user") => Some((
                self.client_id.as_deref()?,
                self.client_secret.as_deref()?,
                self.refresh_token.as_deref()?,
            )),
            Some("impersonated_service_account") => {
                self.source_credentials.as_deref()?.oauth_user_credentials()
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_gcloud_config_ini() {
        let ini = r#"
[core]
account = dev@example.com
project = my-gcp-project

[compute]
region = asia-northeast1
"#;
        let parsed = ActiveConfigInfo::parse_ini(ini);
        assert_eq!(parsed.account.as_deref(), Some("dev@example.com"));
        assert_eq!(parsed.project.as_deref(), Some("my-gcp-project"));
        assert_eq!(parsed.region.as_deref(), Some("asia-northeast1"));
    }

    #[test]
    fn extracts_authorized_user_and_impersonated_adc() {
        let direct_json = r#"{
            "client_id": "cid.apps.googleusercontent.com",
            "client_secret": "csecret",
            "quota_project_id": "my-quota-proj",
            "refresh_token": "1//refresh",
            "type": "authorized_user"
        }"#;
        let adc: AdcFile = serde_json::from_str(direct_json).unwrap();
        assert_eq!(
            adc.oauth_user_credentials(),
            Some(("cid.apps.googleusercontent.com", "csecret", "1//refresh"))
        );

        let impersonated_json = r#"{
            "type": "impersonated_service_account",
            "source_credentials": {
                "client_id": "cid2",
                "client_secret": "csecret2",
                "refresh_token": "1//refresh2",
                "type": "authorized_user"
            }
        }"#;
        let imp: AdcFile = serde_json::from_str(impersonated_json).unwrap();
        assert_eq!(
            imp.oauth_user_credentials(),
            Some(("cid2", "csecret2", "1//refresh2"))
        );
    }
}
