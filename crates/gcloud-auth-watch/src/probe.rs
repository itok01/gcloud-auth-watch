use crate::config::{ActiveConfigInfo, AdcFile, GcloudPaths};
use crate::gcloud_bin::{find_gcloud_binary, gcloud_command};
use crate::session::resolve_session_start;
use crate::settings::SharedConfig;
use chrono::{DateTime, SecondsFormat, Utc};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::time::Duration;

const GOOGLE_TOKEN_ENDPOINT: &str = "https://oauth2.googleapis.com/token";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HealthState {
    Valid,
    ExpiringSoon,
    Expired,
    Missing,
    Error,
}

impl HealthState {
    pub fn is_healthy(self) -> bool {
        matches!(self, HealthState::Valid | HealthState::ExpiringSoon)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ComponentStatus {
    pub state: HealthState,
    pub error_code: Option<String>,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StatusReport {
    pub status: HealthState,
    pub adc: ComponentStatus,
    pub cli: Option<ComponentStatus>,
    pub adc_type: Option<String>,
    pub active_config: String,
    pub account: Option<String>,
    pub project: Option<String>,
    pub quota_project: Option<String>,
    pub adc_path: String,
    pub gcloud_path: Option<String>,
    pub last_authenticated_at: Option<String>,
    pub elapsed_seconds: Option<i64>,
    pub session_hours: u64,
    pub estimated_remaining_seconds: Option<i64>,
    pub checked_at: String,
}

#[derive(Debug, Clone)]
pub struct ProbeOptions {
    pub session_hours: u64,
    pub warn_minutes: u64,
    pub check_cli: bool,
}

impl Default for ProbeOptions {
    /// Session length and warning threshold come from the shared `config.toml`.
    fn default() -> Self {
        let cfg = SharedConfig::load();
        Self {
            session_hours: cfg.session_hours(),
            warn_minutes: cfg.warn_minutes(),
            check_cli: true,
        }
    }
}

pub fn format_duration_hm(seconds: i64) -> String {
    if seconds <= 0 {
        return "0m".to_string();
    }
    let total_mins = (seconds + 59) / 60;
    let hours = total_mins / 60;
    let mins = total_mins % 60;
    if hours > 0 {
        format!("{hours}h{mins:02}m")
    } else {
        format!("{mins}m")
    }
}

#[derive(Debug, Deserialize)]
struct OAuthTokenSuccess {
    #[allow(dead_code)]
    access_token: String,
    #[allow(dead_code)]
    expires_in: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct OAuthTokenError {
    error: Option<String>,
    error_description: Option<String>,
    error_subtype: Option<String>,
}

pub fn run_probe(options: &ProbeOptions) -> Result<StatusReport, String> {
    let paths = GcloudPaths::resolve()?;
    let active_cfg = ActiveConfigInfo::load(&paths);
    let gcloud_bin = find_gcloud_binary();
    let now = Utc::now();

    let adc_loaded = if paths.adc_file.exists() {
        Some(AdcFile::load(&paths.adc_file))
    } else {
        None
    };

    let session_start = resolve_session_start(
        &paths,
        adc_loaded.as_ref().and_then(|r| r.as_ref().ok()),
        now,
    );
    let (elapsed_seconds, estimated_remaining_seconds) =
        compute_session_timing(session_start, now, options.session_hours);

    let (adc_status, cli_status) = std::thread::scope(|s| {
        let adc_handle = s.spawn(|| {
            probe_adc(
                &paths.adc_file,
                adc_loaded.as_ref(),
                gcloud_bin.as_deref(),
                estimated_remaining_seconds,
                options,
            )
        });

        let cli_handle = if options.check_cli {
            Some(s.spawn(|| probe_gcloud_cli(gcloud_bin.as_deref(), active_cfg.account.as_deref())))
        } else {
            None
        };

        let adc_res = adc_handle.join().unwrap_or_else(|_| ComponentStatus {
            state: HealthState::Error,
            error_code: Some("internal_panic".to_string()),
            message: "ADC check thread panicked".to_string(),
        });
        let cli_res = cli_handle.and_then(|h| h.join().ok());
        (adc_res, cli_res)
    });

    let (adc_type, quota_project) = match adc_loaded {
        Some(Ok(ref adc)) => (adc.cred_type.clone(), adc.quota_project_id.clone()),
        _ => (None, None),
    };

    let is_static_sa = adc_type.as_deref() == Some("service_account");
    let effective_remaining = if is_static_sa || options.session_hours == 0 {
        None
    } else {
        estimated_remaining_seconds
    };

    let overall_status = combine_states(&adc_status, cli_status.as_ref());

    Ok(StatusReport {
        status: overall_status,
        adc: adc_status,
        cli: cli_status,
        adc_type,
        active_config: paths.active_config_name,
        account: active_cfg.account,
        project: active_cfg.project,
        quota_project,
        adc_path: paths.adc_file.display().to_string(),
        gcloud_path: gcloud_bin.map(|p| p.display().to_string()),
        last_authenticated_at: session_start
            .map(|dt| dt.to_rfc3339_opts(SecondsFormat::Secs, true)),
        elapsed_seconds,
        session_hours: options.session_hours,
        estimated_remaining_seconds: effective_remaining,
        checked_at: now.to_rfc3339_opts(SecondsFormat::Secs, true),
    })
}

fn compute_session_timing(
    session_start: Option<DateTime<Utc>>,
    now: DateTime<Utc>,
    session_hours: u64,
) -> (Option<i64>, Option<i64>) {
    let Some(start) = session_start else {
        return (None, None);
    };
    let elapsed = (now - start).num_seconds().max(0);
    let remaining = (session_hours > 0).then(|| (session_hours as i64 * 3600) - elapsed);
    (Some(elapsed), remaining)
}

fn probe_adc(
    adc_path: &Path,
    adc_loaded: Option<&Result<AdcFile, String>>,
    gcloud_bin: Option<&Path>,
    estimated_remaining_seconds: Option<i64>,
    options: &ProbeOptions,
) -> ComponentStatus {
    let Some(load_result) = adc_loaded else {
        return ComponentStatus {
            state: HealthState::Missing,
            error_code: Some("adc_not_found".to_string()),
            message: format!("ADC file not found at {}", adc_path.display()),
        };
    };

    let adc = match load_result {
        Ok(a) => a,
        Err(err) => {
            return ComponentStatus {
                state: HealthState::Error,
                error_code: Some("invalid_adc_json".to_string()),
                message: err.clone(),
            };
        }
    };

    if let Some((client_id, client_secret, refresh_token)) = adc.oauth_user_credentials() {
        let probe = exchange_refresh_token(client_id, client_secret, refresh_token);
        return apply_expiring_soon_threshold(probe, estimated_remaining_seconds, options);
    }

    if adc.cred_type.as_deref() == Some("service_account") {
        return ComponentStatus {
            state: HealthState::Valid,
            error_code: None,
            message: "Service account key file present".to_string(),
        };
    }

    let Some(gcloud) = gcloud_bin else {
        return ComponentStatus {
            state: HealthState::Error,
            error_code: Some("gcloud_not_found".to_string()),
            message: "gcloud CLI required to verify non-OAuth user ADC".to_string(),
        };
    };

    let out = gcloud_command(gcloud)
        .args([
            "auth",
            "application-default",
            "print-access-token",
            "--quiet",
        ])
        .output();

    let status = classify_gcloud_token_output(out, "ADC");
    apply_expiring_soon_threshold(status, estimated_remaining_seconds, options)
}

fn apply_expiring_soon_threshold(
    mut status: ComponentStatus,
    estimated_remaining_seconds: Option<i64>,
    options: &ProbeOptions,
) -> ComponentStatus {
    if status.state == HealthState::Valid && options.session_hours > 0 {
        if let Some(rem) = estimated_remaining_seconds {
            let warn_secs = (options.warn_minutes * 60) as i64;
            if rem <= warn_secs {
                status.state = HealthState::ExpiringSoon;
                status.message = if rem > 0 {
                    format!(
                        "Valid, but within {}m of {}h session limit",
                        (rem + 59) / 60,
                        options.session_hours
                    )
                } else {
                    format!(
                        "Token still refreshes, but {}h session window has elapsed",
                        options.session_hours
                    )
                };
            }
        }
    }
    status
}

fn exchange_refresh_token(
    client_id: &str,
    client_secret: &str,
    refresh_token: &str,
) -> ComponentStatus {
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(5))
        .timeout(Duration::from_secs(10))
        .build();

    let response = agent.post(GOOGLE_TOKEN_ENDPOINT).send_form(&[
        ("client_id", client_id),
        ("client_secret", client_secret),
        ("refresh_token", refresh_token),
        ("grant_type", "refresh_token"),
    ]);

    match response {
        Ok(resp) => match resp.into_json::<OAuthTokenSuccess>() {
            Ok(_) => ComponentStatus {
                state: HealthState::Valid,
                error_code: None,
                message: "ADC refresh token is active".to_string(),
            },
            Err(e) => ComponentStatus {
                state: HealthState::Error,
                error_code: Some("malformed_token_response".to_string()),
                message: format!("Unexpected response from Google OAuth endpoint: {e}"),
            },
        },
        Err(ureq::Error::Status(code, resp)) => {
            let raw = resp.into_string().unwrap_or_default();
            let parsed: Option<OAuthTokenError> = serde_json::from_str(&raw).ok();
            let err_code = parsed
                .as_ref()
                .and_then(|p| p.error_subtype.clone().or_else(|| p.error.clone()))
                .unwrap_or_else(|| format!("http_{code}"));
            let desc = parsed
                .as_ref()
                .and_then(|p| p.error_description.clone())
                .unwrap_or_else(|| format!("Token endpoint returned HTTP {code}"));

            let is_auth_expired = code == 400
                || code == 401
                || err_code.contains("invalid_rapt")
                || err_code.contains("invalid_grant");

            ComponentStatus {
                state: if is_auth_expired {
                    HealthState::Expired
                } else {
                    HealthState::Error
                },
                error_code: Some(err_code),
                message: desc,
            }
        }
        Err(ureq::Error::Transport(transport)) => ComponentStatus {
            state: HealthState::Error,
            error_code: Some("network_error".to_string()),
            message: format!("Network error contacting oauth2.googleapis.com: {transport}"),
        },
    }
}

fn probe_gcloud_cli(gcloud_bin: Option<&Path>, active_account: Option<&str>) -> ComponentStatus {
    let Some(gcloud) = gcloud_bin else {
        return ComponentStatus {
            state: HealthState::Error,
            error_code: Some("gcloud_not_found".to_string()),
            message: "gcloud CLI binary not found".to_string(),
        };
    };

    if active_account.is_none() {
        return ComponentStatus {
            state: HealthState::Missing,
            error_code: Some("no_active_account".to_string()),
            message: "No active account configured in gcloud".to_string(),
        };
    }

    let out = gcloud_command(gcloud)
        .args(["auth", "print-access-token", "--quiet"])
        .output();

    classify_gcloud_token_output(out, "gcloud CLI")
}

fn classify_gcloud_token_output(
    output: std::io::Result<std::process::Output>,
    label: &str,
) -> ComponentStatus {
    let out = match output {
        Ok(o) => o,
        Err(e) => {
            return ComponentStatus {
                state: HealthState::Error,
                error_code: Some("spawn_error".to_string()),
                message: format!("Failed to execute gcloud for {label}: {e}"),
            };
        }
    };

    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);

    if out.status.success() && !stdout.trim().is_empty() {
        return ComponentStatus {
            state: HealthState::Valid,
            error_code: None,
            message: format!("{label} session is active"),
        };
    }

    let lower = stderr.to_ascii_lowercase();
    if lower.contains("invalid_rapt") {
        ComponentStatus {
            state: HealthState::Expired,
            error_code: Some("invalid_rapt".to_string()),
            message: format!("{label} session expired (reauthentication required / invalid_rapt)"),
        }
    } else if lower.contains("reauthentication")
        || lower.contains("invalid_grant")
        || lower.contains("refresherror")
        || lower.contains("token has been expired or revoked")
        || lower.contains("gcloud auth login")
    {
        ComponentStatus {
            state: HealthState::Expired,
            error_code: Some("reauth_required".to_string()),
            message: format!("{label} credentials expired and require re-login"),
        }
    } else if lower.contains("do not currently have an active account")
        || lower.contains("application default credentials were not found")
    {
        ComponentStatus {
            state: HealthState::Missing,
            error_code: Some("credentials_missing".to_string()),
            message: format!("{label} credentials are not set up"),
        }
    } else if lower.contains("network")
        || lower.contains("unable to find the server")
        || lower.contains("nodename nor servname")
        || lower.contains("timed out")
    {
        ComponentStatus {
            state: HealthState::Error,
            error_code: Some("network_error".to_string()),
            message: format!("Network unavailable while checking {label}"),
        }
    } else {
        let first_line = stderr
            .lines()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("Unknown gcloud error")
            .trim();
        ComponentStatus {
            state: HealthState::Error,
            error_code: Some("gcloud_error".to_string()),
            message: format!("{label}: {first_line}"),
        }
    }
}

fn combine_states(adc: &ComponentStatus, cli: Option<&ComponentStatus>) -> HealthState {
    let cli_state = cli.map(|c| c.state);

    if adc.state == HealthState::Expired || cli_state == Some(HealthState::Expired) {
        return HealthState::Expired;
    }
    if adc.state == HealthState::Missing || cli_state == Some(HealthState::Missing) {
        return HealthState::Missing;
    }
    if adc.state == HealthState::ExpiringSoon || cli_state == Some(HealthState::ExpiringSoon) {
        return HealthState::ExpiringSoon;
    }
    if adc.state == HealthState::Error || cli_state == Some(HealthState::Error) {
        return HealthState::Error;
    }
    HealthState::Valid
}
