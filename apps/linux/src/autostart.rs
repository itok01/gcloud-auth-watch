use serde::{Deserialize, Serialize};
use std::env;
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LinuxTraySettings {
    pub session_hours: u64,
    pub poll_interval_minutes: u64,
    pub notifications_enabled: bool,
}

impl Default for LinuxTraySettings {
    fn default() -> Self {
        Self {
            session_hours: 16,
            poll_interval_minutes: 5,
            notifications_enabled: true,
        }
    }
}

impl LinuxTraySettings {
    fn config_path() -> Option<PathBuf> {
        let base = env::var_os("XDG_CONFIG_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .or_else(|| dirs::home_dir().map(|h| h.join(".config")))?;
        Some(base.join("gcloud-auth-watch").join("linux-tray.json"))
    }

    pub fn load() -> Self {
        let Some(path) = Self::config_path() else {
            return Self::default();
        };
        let Ok(raw) = fs::read_to_string(path) else {
            return Self::default();
        };
        let mut parsed: Self = serde_json::from_str(&raw).unwrap_or_default();
        if parsed.poll_interval_minutes == 0 {
            parsed.poll_interval_minutes = 5;
        }
        parsed
    }

    pub fn save(&self) {
        let Some(path) = Self::config_path() else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = fs::write(path, json);
        }
    }
}

fn autostart_desktop_path() -> Option<PathBuf> {
    let base = env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| dirs::home_dir().map(|h| h.join(".config")))?;
    Some(base.join("autostart").join("gcloud-auth-watch-tray.desktop"))
}

pub fn is_autostart_enabled() -> bool {
    autostart_desktop_path()
        .map(|p| p.is_file())
        .unwrap_or(false)
}

pub fn set_autostart_enabled(enabled: bool) -> Result<(), String> {
    let path = autostart_desktop_path()
        .ok_or_else(|| "Could not resolve XDG autostart directory".to_string())?;

    if enabled {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create {}: {e}", parent.display()))?;
        }
        let exe = env::current_exe()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|_| "gcloud-auth-watch-tray".to_string());

        let desktop_entry = format!(
            "[Desktop Entry]\n\
             Type=Application\n\
             Name=GCloud Auth Watch\n\
             Comment=Monitor Google Cloud CLI & ADC session expiration\n\
             Exec={exe}\n\
             Terminal=false\n\
             Categories=Utility;Development;\n\
             StartupNotify=false\n\
             X-GNOME-Autostart-enabled=true\n"
        );
        fs::write(&path, desktop_entry)
            .map_err(|e| format!("Failed to write {}: {e}", path.display()))
    } else {
        if path.exists() {
            fs::remove_file(&path)
                .map_err(|e| format!("Failed to remove {}: {e}", path.display()))?;
        }
        Ok(())
    }
}
