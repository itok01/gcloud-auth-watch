//! Estimates when the current Google Cloud session (session control / RAPT window) started.
//!
//! Nothing on disk records the server-side session expiry: refresh and access tokens are opaque,
//! and the id_token's `iat`/`exp` are re-issued on every refresh. The only reliable local signal
//! for "the user really re-authenticated" is that Google issued a **new refresh token**.
//!
//! The ADC file's mtime is *not* such a signal: `gcloud auth login --update-adc` without
//! `--force` re-uses the stored credential ("Re-using locally stored credentials") and merely
//! rewrites the ADC file, which would otherwise reset the countdown without extending the
//! real session.
//!
//! We therefore remember a SHA-256 fingerprint of the ADC refresh token together with the time it
//! was first seen (`<cache_dir>/session.json`), and only move the anchor when the token changes.

use crate::config::{AdcFile, GcloudPaths};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::Path;
use std::time::UNIX_EPOCH;

const STATE_FILE: &str = "session.json";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct SessionState {
    refresh_token_sha256: String,
    authenticated_at_unix: i64,
}

/// Returns the estimated session start for the active ADC.
///
/// - Authorized-user ADC (incl. impersonation sources): the time the current refresh token was
///   first issued, tracked via `session.json`.
/// - Anything else (service account keys, external accounts): the ADC file mtime, as before.
pub fn resolve_session_start(
    paths: &GcloudPaths,
    adc: Option<&AdcFile>,
    now: DateTime<Utc>,
) -> Option<DateTime<Utc>> {
    let adc_mtime = file_mtime_unix(&paths.adc_file);
    let Some(refresh_token) = adc
        .and_then(|a| a.oauth_user_credentials())
        .map(|(_, _, rt)| rt)
    else {
        return adc_mtime.and_then(from_unix);
    };

    let state_path = paths.cache_dir.join(STATE_FILE);
    let credentials_db = paths.config_dir.join("credentials.db");
    let previous = read_state(&state_path);

    let (started_at, changed) = anchor_for(
        previous.as_ref(),
        refresh_token,
        adc_mtime,
        || bootstrap_guess(&credentials_db, refresh_token, adc_mtime),
        now.timestamp(),
    );

    if changed {
        let _ = write_state(
            &paths.cache_dir,
            &state_path,
            &SessionState {
                refresh_token_sha256: fingerprint(refresh_token),
                authenticated_at_unix: started_at,
            },
        );
    }
    from_unix(started_at)
}

/// Pure decision logic. Returns `(anchor_unix, state_needs_write)`.
fn anchor_for(
    previous: Option<&SessionState>,
    refresh_token: &str,
    adc_mtime: Option<i64>,
    bootstrap: impl FnOnce() -> Option<i64>,
    now_unix: i64,
) -> (i64, bool) {
    let fp = fingerprint(refresh_token);
    match previous {
        // Same credential as before: the session has not been renewed, keep the original anchor
        // no matter how often the ADC file was rewritten.
        Some(prev) if prev.refresh_token_sha256 == fp => (prev.authenticated_at_unix, false),
        // A new refresh token means a real OAuth login happened; it was written to ADC then.
        Some(_) => (adc_mtime.unwrap_or(now_unix), true),
        // First run (or upgrade from v0.1.0): best-effort guess.
        None => (bootstrap().or(adc_mtime).unwrap_or(now_unix), true),
    }
}

/// On first run, the ADC file may have been rewritten after the real login (e.g. by a
/// non-`--force` `gcloud auth login --update-adc`). If the same refresh token is stored in
/// gcloud's `credentials.db`, that file's mtime is usually closer to the real login time.
fn bootstrap_guess(
    credentials_db: &Path,
    refresh_token: &str,
    adc_mtime: Option<i64>,
) -> Option<i64> {
    let db_mtime = file_mtime_unix(credentials_db)?;
    let bytes = fs::read(credentials_db).ok()?;
    if !contains(&bytes, refresh_token.as_bytes()) {
        return None;
    }
    Some(match adc_mtime {
        Some(adc) => adc.min(db_mtime),
        None => db_mtime,
    })
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty() && haystack.windows(needle.len()).any(|w| w == needle)
}

fn fingerprint(refresh_token: &str) -> String {
    let digest = Sha256::digest(refresh_token.as_bytes());
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

fn read_state(path: &Path) -> Option<SessionState> {
    serde_json::from_str(&fs::read_to_string(path).ok()?).ok()
}

fn write_state(dir: &Path, path: &Path, state: &SessionState) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let tmp = dir.join(format!("{STATE_FILE}.{}.tmp", std::process::id()));
    let body = serde_json::to_string_pretty(state).map_err(|e| e.to_string())?;
    fs::write(&tmp, body).map_err(|e| e.to_string())?;
    fs::rename(&tmp, path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        e.to_string()
    })
}

fn file_mtime_unix(path: &Path) -> Option<i64> {
    let modified = fs::metadata(path).ok()?.modified().ok()?;
    Some(modified.duration_since(UNIX_EPOCH).ok()?.as_secs() as i64)
}

fn from_unix(ts: i64) -> Option<DateTime<Utc>> {
    DateTime::<Utc>::from_timestamp(ts, 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(token: &str, at: i64) -> SessionState {
        SessionState {
            refresh_token_sha256: fingerprint(token),
            authenticated_at_unix: at,
        }
    }

    #[test]
    fn same_token_keeps_anchor_even_if_adc_rewritten() {
        let prev = state("1//abc", 1_000);
        let (at, changed) = anchor_for(Some(&prev), "1//abc", Some(9_000), || None, 10_000);
        assert_eq!((at, changed), (1_000, false));
    }

    #[test]
    fn new_token_moves_anchor_to_adc_mtime() {
        let prev = state("1//old", 1_000);
        let (at, changed) = anchor_for(Some(&prev), "1//new", Some(9_000), || None, 10_000);
        assert_eq!((at, changed), (9_000, true));
    }

    #[test]
    fn first_run_prefers_bootstrap_then_adc_mtime() {
        assert_eq!(
            anchor_for(None, "1//t", Some(9_000), || Some(5_000), 10_000),
            (5_000, true)
        );
        assert_eq!(
            anchor_for(None, "1//t", Some(9_000), || None, 10_000),
            (9_000, true)
        );
        assert_eq!(
            anchor_for(None, "1//t", None, || None, 10_000),
            (10_000, true)
        );
    }

    #[test]
    fn fingerprint_is_stable_and_not_the_token() {
        let fp = fingerprint("1//secret");
        assert_eq!(fp.len(), 64);
        assert_eq!(fp, fingerprint("1//secret"));
        assert!(!fp.contains("secret"));
    }

    #[test]
    fn bootstrap_uses_credentials_db_only_when_token_matches() {
        let dir = std::env::temp_dir().join(format!("gaw-session-test-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let db = dir.join("credentials.db");
        fs::write(&db, b"....{\"refresh_token\": \"1//match\"}....").unwrap();
        let db_mtime = file_mtime_unix(&db).unwrap();

        assert_eq!(
            bootstrap_guess(&db, "1//match", Some(db_mtime + 500)),
            Some(db_mtime)
        );
        assert_eq!(
            bootstrap_guess(&db, "1//match", Some(db_mtime - 500)),
            Some(db_mtime - 500)
        );
        assert_eq!(bootstrap_guess(&db, "1//other", Some(db_mtime + 500)), None);
        let _ = fs::remove_dir_all(&dir);
    }
}
