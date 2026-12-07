use crate::config::GcloudPaths;
use crate::probe::StatusReport;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::env;
use std::fs;
use std::process::{Command, Stdio};

const REFRESH_LOCK_TTL_SECS: i64 = 20;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CachedStatus {
    pub report: StatusReport,
    pub checked_at_unix: i64,
    pub adc_mtime_unix: Option<i64>,
}

pub fn read_cache(paths: &GcloudPaths) -> Option<CachedStatus> {
    let raw = fs::read_to_string(&paths.cache_file).ok()?;
    serde_json::from_str(&raw).ok()
}

pub fn write_cache(paths: &GcloudPaths, report: &StatusReport) -> Result<(), String> {
    fs::create_dir_all(&paths.cache_dir).map_err(|e| {
        format!(
            "Failed to create cache dir {}: {e}",
            paths.cache_dir.display()
        )
    })?;

    let payload = CachedStatus {
        report: report.clone(),
        checked_at_unix: Utc::now().timestamp(),
        adc_mtime_unix: paths.adc_mtime_unix(),
    };

    let serialized = serde_json::to_string_pretty(&payload)
        .map_err(|e| format!("Failed to serialize cache JSON: {e}"))?;

    let tmp_file = paths
        .cache_dir
        .join(format!("status.json.{}.tmp", std::process::id()));

    fs::write(&tmp_file, serialized)
        .map_err(|e| format!("Failed to write temp cache {}: {e}", tmp_file.display()))?;

    fs::rename(&tmp_file, &paths.cache_file).map_err(|e| {
        let _ = fs::remove_file(&tmp_file);
        format!(
            "Failed to atomically replace cache {}: {e}",
            paths.cache_file.display()
        )
    })
}

pub fn is_cache_stale(cached: &CachedStatus, paths: &GcloudPaths, ttl_seconds: i64) -> bool {
    // Immediate invalidation if ADC file was updated or deleted since last probe
    if paths.adc_mtime_unix() != cached.adc_mtime_unix {
        return true;
    }
    let age = Utc::now().timestamp() - cached.checked_at_unix;
    age >= ttl_seconds
}

/// Spawns a non-blocking detached `gcloud-auth-watch refresh` process so Zsh/Bash prompts
/// return in <2ms while updating the cache in the background.
pub fn trigger_background_refresh_if_needed(
    paths: &GcloudPaths,
    session_hours: u64,
    warn_minutes: u64,
) {
    let _ = fs::create_dir_all(&paths.cache_dir);
    let lock_path = paths.cache_dir.join("refresh.lock");
    let now = Utc::now().timestamp();

    if let Ok(existing) = fs::read_to_string(&lock_path) {
        if let Ok(locked_at) = existing.trim().parse::<i64>() {
            if (now - locked_at).abs() < REFRESH_LOCK_TTL_SECS {
                return;
            }
        }
    }

    let _ = fs::write(&lock_path, now.to_string());

    let Ok(exe) = env::current_exe() else {
        return;
    };

    let mut cmd = Command::new(exe);
    cmd.args([
        "refresh",
        "--session-hours",
        &session_hours.to_string(),
        "--warn-minutes",
        &warn_minutes.to_string(),
    ])
    .stdin(Stdio::null())
    .stdout(Stdio::null())
    .stderr(Stdio::null());

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        cmd.creation_flags(CREATE_NO_WINDOW | DETACHED_PROCESS);
    }

    let _ = cmd.spawn();
}

pub fn clear_refresh_lock(paths: &GcloudPaths) {
    let lock_path = paths.cache_dir.join("refresh.lock");
    let _ = fs::remove_file(lock_path);
}
