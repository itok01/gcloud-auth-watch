use clap::{Parser, Subcommand, ValueEnum};
use gcloud_auth_watch::cache::{clear_refresh_lock, write_cache};
use gcloud_auth_watch::config::GcloudPaths;
use gcloud_auth_watch::gcloud_bin::{find_gcloud_binary, run_login_update_adc};
use gcloud_auth_watch::probe::{
    format_duration_hm, run_probe, HealthState, ProbeOptions, StatusReport,
};
use gcloud_auth_watch::settings::{resolve_session_hours, resolve_warn_minutes, SharedConfig};
use gcloud_auth_watch::shell::{
    generate_init_script, render_prompt, InitShell, PromptFormat, PromptRenderOptions,
};
use std::process::ExitCode;

#[derive(Parser, Debug)]
#[command(
    name = "gcloud-auth-watch",
    version,
    about = "Cross-platform Google Cloud CLI & ADC session expiration monitor, shell prompt helper, and re-authenticator"
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// Probe ADC and gcloud CLI session health right now
    Status {
        /// Output machine-readable JSON (used by macOS / Windows / Linux tray apps)
        #[arg(long)]
        json: bool,

        /// Output compact single-line text
        #[arg(long)]
        short: bool,

        /// Also update the shared prompt cache (`status.json`)
        #[arg(long)]
        write_cache: bool,

        /// Expected Google Cloud session length in hours (0 to disable countdown).
        /// Defaults to `session_hours` in config.toml, or 16
        #[arg(long)]
        session_hours: Option<u64>,

        /// Warning threshold in minutes before expected session expiration.
        /// Defaults to `warn_minutes` in config.toml, or 30
        #[arg(long)]
        warn_minutes: Option<u64>,

        /// Skip checking `gcloud auth print-access-token` and check ADC only
        #[arg(long)]
        adc_only: bool,
    },

    /// Silently probe and update the shared cache file (used by background prompt hooks)
    Refresh {
        /// Defaults to `session_hours` in config.toml, or 16
        #[arg(long)]
        session_hours: Option<u64>,

        /// Defaults to `warn_minutes` in config.toml, or 30
        #[arg(long)]
        warn_minutes: Option<u64>,

        #[arg(long)]
        adc_only: bool,
    },

    /// Fast (<2ms) cached prompt segment for Zsh, Bash, Starship, or tmux
    Prompt {
        /// Target shell escaping format
        #[arg(long, value_enum, default_value_t = PromptFormat::Plain)]
        format: PromptFormat,

        /// Print output only when credentials are expiring soon, expired, or missing
        #[arg(long)]
        only_when_unhealthy: bool,

        /// Disable ANSI color codes
        #[arg(long)]
        no_color: bool,

        /// Cache TTL in seconds before spawning a background refresh
        #[arg(long, default_value_t = 300)]
        ttl_seconds: i64,

        /// Defaults to `session_hours` in config.toml, or 16
        #[arg(long)]
        session_hours: Option<u64>,

        /// Defaults to `warn_minutes` in config.toml, or 30
        #[arg(long)]
        warn_minutes: Option<u64>,
    },

    /// Print shell initialization snippet for ~/.zshrc, ~/.bashrc, or ~/.config/starship.toml
    Init {
        #[arg(value_enum)]
        shell: InitShell,

        /// Show prompt badge only when session is expiring soon or expired
        #[arg(long)]
        only_when_unhealthy: bool,
    },

    /// Run `gcloud auth login --update-adc --force` to start a fresh session for both gcloud CLI and ADC
    Login {
        /// Optional Google account email to pass as `--account`
        #[arg(long)]
        account: Option<String>,

        /// Keep interactive stdin prompts instead of passing `--quiet`
        #[arg(long)]
        interactive: bool,
    },

    /// Print resolved gcloud, ADC, and cache paths across macOS / Linux / Windows
    Paths,

    /// Show or change shared settings (config.toml) used by the CLI, prompt and tray apps
    Config {
        #[command(subcommand)]
        action: Option<ConfigAction>,
    },
}

#[derive(Subcommand, Debug)]
enum ConfigAction {
    /// Print effective settings (default when no action is given)
    Show {
        /// Output machine-readable JSON (used by tray apps)
        #[arg(long)]
        json: bool,
    },
    /// Persist a setting, e.g. `gcloud-auth-watch config set session-hours 16`
    Set {
        #[arg(value_enum)]
        key: ConfigKey,
        value: u64,
    },
    /// Print the config.toml path
    Path,
}

#[derive(Clone, Copy, Debug, ValueEnum)]
enum ConfigKey {
    /// Session control length in hours (0 disables the countdown)
    SessionHours,
    /// Minutes before estimated expiry to warn
    WarnMinutes,
}

fn print_human_report(report: &StatusReport) {
    let badge = match report.status {
        HealthState::Valid => "VALID",
        HealthState::ExpiringSoon => "EXPIRING SOON",
        HealthState::Expired => "EXPIRED",
        HealthState::Missing => "MISSING",
        HealthState::Error => "ERROR",
    };

    println!("Overall Status : {badge}");
    println!(
        "Account        : {}",
        report.account.as_deref().unwrap_or("(unset)")
    );
    println!(
        "Project        : {} (config: {})",
        report.project.as_deref().unwrap_or("(unset)"),
        report.active_config
    );
    if let Some(ref qp) = report.quota_project {
        println!("Quota Project  : {qp}");
    }
    println!(
        "ADC Status     : {:?} - {}",
        report.adc.state, report.adc.message
    );
    if let Some(ref cli) = report.cli {
        println!("gcloud Status  : {:?} - {}", cli.state, cli.message);
    }
    if let Some(ref auth_at) = report.last_authenticated_at {
        println!("Session Start  : {auth_at} (last real login, estimated)");
    }
    if let Some(rem) = report.estimated_remaining_seconds {
        if rem > 0 {
            println!(
                "Est. Remaining : ~{} (based on {}h session policy)",
                format_duration_hm(rem),
                report.session_hours
            );
        } else {
            println!(
                "Est. Remaining : Past {}h session window",
                report.session_hours
            );
        }
    }
    if matches!(report.status, HealthState::Expired | HealthState::Missing) {
        println!("\nRe-authenticate with:\n  gcloud auth login --update-adc --force");
    }
}

fn print_short_report(report: &StatusReport) {
    let proj = report.project.as_deref().unwrap_or("no-project");
    match report.status {
        HealthState::Valid => {
            if let Some(rem) = report.estimated_remaining_seconds {
                if rem > 0 {
                    println!("☁ ✓ {proj} ({})", format_duration_hm(rem));
                    return;
                }
            }
            println!("☁ ✓ {proj}");
        }
        HealthState::ExpiringSoon => {
            let rem = report.estimated_remaining_seconds.unwrap_or(0);
            println!("☁ ⚠ {proj} ({})", format_duration_hm(rem));
        }
        HealthState::Expired => println!("☁ ✗ {proj} (ADC Expired)"),
        HealthState::Missing => println!("☁ ∅ {proj} (No ADC)"),
        HealthState::Error => println!("☁ ? {proj} (Check Error)"),
    }
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let command = cli.command.unwrap_or(Commands::Status {
        json: false,
        short: false,
        write_cache: true,
        session_hours: None,
        warn_minutes: None,
        adc_only: false,
    });

    match command {
        Commands::Status {
            json,
            short,
            write_cache: should_write_cache,
            session_hours,
            warn_minutes,
            adc_only,
        } => {
            let opts = ProbeOptions {
                session_hours: resolve_session_hours(session_hours),
                warn_minutes: resolve_warn_minutes(warn_minutes),
                check_cli: !adc_only,
            };
            match run_probe(&opts) {
                Ok(report) => {
                    if should_write_cache {
                        if let Ok(paths) = GcloudPaths::resolve() {
                            let _ = write_cache(&paths, &report);
                        }
                    }
                    if json {
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&report)
                                .expect("Failed to serialize StatusReport")
                        );
                    } else if short {
                        print_short_report(&report);
                    } else {
                        print_human_report(&report);
                    }

                    if report.status.is_healthy() {
                        ExitCode::SUCCESS
                    } else {
                        ExitCode::from(2)
                    }
                }
                Err(e) => {
                    eprintln!("Error: {e}");
                    ExitCode::FAILURE
                }
            }
        }
        Commands::Refresh {
            session_hours,
            warn_minutes,
            adc_only,
        } => {
            let paths = match GcloudPaths::resolve() {
                Ok(p) => p,
                Err(e) => {
                    eprintln!("Error: {e}");
                    return ExitCode::FAILURE;
                }
            };
            let opts = ProbeOptions {
                session_hours: resolve_session_hours(session_hours),
                warn_minutes: resolve_warn_minutes(warn_minutes),
                check_cli: !adc_only,
            };
            let code = match run_probe(&opts) {
                Ok(report) => match write_cache(&paths, &report) {
                    Ok(()) => ExitCode::SUCCESS,
                    Err(e) => {
                        eprintln!("Error: {e}");
                        ExitCode::FAILURE
                    }
                },
                Err(e) => {
                    eprintln!("Error: {e}");
                    ExitCode::FAILURE
                }
            };
            clear_refresh_lock(&paths);
            code
        }
        Commands::Prompt {
            format,
            only_when_unhealthy,
            no_color,
            ttl_seconds,
            session_hours,
            warn_minutes,
        } => {
            let Ok(paths) = GcloudPaths::resolve() else {
                return ExitCode::SUCCESS;
            };
            let opts = PromptRenderOptions {
                format,
                only_when_unhealthy,
                no_color,
                ttl_seconds,
                session_hours: resolve_session_hours(session_hours),
                warn_minutes: resolve_warn_minutes(warn_minutes),
            };
            if let Some(segment) = render_prompt(&paths, &opts) {
                print!("{segment}");
            }
            ExitCode::SUCCESS
        }
        Commands::Init {
            shell,
            only_when_unhealthy,
        } => {
            print!("{}", generate_init_script(shell, only_when_unhealthy));
            ExitCode::SUCCESS
        }
        Commands::Login {
            account,
            interactive,
        } => {
            match run_login_update_adc(account.as_deref(), interactive) {
                Ok(()) => {
                    // Refresh shared cache immediately after successful re-authentication
                    if let (Ok(paths), Ok(report)) =
                        (GcloudPaths::resolve(), run_probe(&ProbeOptions::default()))
                    {
                        let _ = write_cache(&paths, &report);
                    }
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("Error: {e}");
                    ExitCode::FAILURE
                }
            }
        }
        Commands::Config { action } => {
            run_config(action.unwrap_or(ConfigAction::Show { json: false }))
        }
        Commands::Paths => match GcloudPaths::resolve() {
            Ok(paths) => {
                println!("Config dir   : {}", paths.config_dir.display());
                println!(
                    "Active cfg   : {} ({})",
                    paths.active_config_name,
                    paths.active_config_file.display()
                );
                println!("ADC file     : {}", paths.adc_file.display());
                println!("Status cache : {}", paths.cache_file.display());
                println!(
                    "gcloud bin   : {}",
                    find_gcloud_binary()
                        .map(|p| p.display().to_string())
                        .unwrap_or_else(|| "(not found)".to_string())
                );
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("Error: {e}");
                ExitCode::FAILURE
            }
        },
    }
}

fn run_config(action: ConfigAction) -> ExitCode {
    match action {
        ConfigAction::Show { json } => {
            let cfg = SharedConfig::load();
            let path = SharedConfig::path().map(|p| p.display().to_string());
            if json {
                let out = serde_json::json!({
                    "path": path,
                    "file_exists": SharedConfig::exists(),
                    "session_hours": cfg.session_hours(),
                    "warn_minutes": cfg.warn_minutes(),
                });
                println!(
                    "{}",
                    serde_json::to_string_pretty(&out).expect("serialize config")
                );
            } else {
                println!("Config file   : {}", path.as_deref().unwrap_or("(unknown)"));
                println!("session_hours : {}", cfg.session_hours());
                println!("warn_minutes  : {}", cfg.warn_minutes());
            }
            ExitCode::SUCCESS
        }
        ConfigAction::Set { key, value } => {
            let mut cfg = SharedConfig::load();
            match key {
                ConfigKey::SessionHours => cfg.session_hours = Some(value),
                ConfigKey::WarnMinutes => cfg.warn_minutes = Some(value),
            }
            match cfg.save() {
                Ok(path) => {
                    // Recompute the shared prompt cache with the new values right away.
                    if let (Ok(paths), Ok(report)) =
                        (GcloudPaths::resolve(), run_probe(&ProbeOptions::default()))
                    {
                        let _ = write_cache(&paths, &report);
                    }
                    println!("Saved {}", path.display());
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("Error: {e}");
                    ExitCode::FAILURE
                }
            }
        }
        ConfigAction::Path => {
            match SharedConfig::path() {
                Some(p) => println!("{}", p.display()),
                None => return ExitCode::FAILURE,
            }
            ExitCode::SUCCESS
        }
    }
}
