use crate::autostart::{is_autostart_enabled, set_autostart_enabled, LinuxTraySettings};
use crate::icon::render_tray_icon;
use gcloud_auth_watch::cache::write_cache;
use gcloud_auth_watch::config::GcloudPaths;
use gcloud_auth_watch::gcloud_bin::{augmented_path_env, run_login_update_adc};
use gcloud_auth_watch::probe::{
    format_duration_hm, run_probe, HealthState, ProbeOptions, StatusReport,
};
use gcloud_auth_watch::settings::SharedConfig;
use ksni::TrayMethods;
use notify::{RecursiveMode, Watcher};
use notify_rust::{Notification, Timeout};
use std::env;
use std::fs;
use std::io::Write;
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime};
use tokio::sync::mpsc::{unbounded_channel, UnboundedSender};

const SESSION_HOUR_OPTIONS: [u64; 5] = [8, 12, 16, 24, 0];
const POLL_MINUTE_OPTIONS: [u64; 4] = [1, 5, 10, 15];

#[derive(Debug, Clone)]
enum TrayAction {
    CheckNow,
    FsChanged,
    ReauthBrowser,
    ReauthTerminal,
    CopyCommand,
    SetSessionHoursIndex(usize),
    SetPollMinutesIndex(usize),
    ToggleNotifications,
    ToggleAutostart,
    Quit,
}

struct LinuxTray {
    report: Option<StatusReport>,
    settings: LinuxTraySettings,
    autostart_enabled: bool,
    is_checking: bool,
    is_authenticating: bool,
    last_error: Option<String>,
    tx: UnboundedSender<TrayAction>,
}

impl LinuxTray {
    fn state_label_ja(state: HealthState) -> &'static str {
        match state {
            HealthState::Valid => "有効",
            HealthState::ExpiringSoon => "まもなく期限切れ",
            HealthState::Expired => "期限切れ (要再認証)",
            HealthState::Missing => "未設定",
            HealthState::Error => "確認エラー",
        }
    }

    fn summary_line(&self) -> String {
        if self.is_authenticating {
            return "状態: ブラウザで認証待機中…".to_string();
        }
        let Some(ref rep) = self.report else {
            return if self.is_checking {
                "状態: 確認中…".to_string()
            } else {
                "状態: 未確認".to_string()
            };
        };

        let base = Self::state_label_ja(rep.status);
        if let Some(rem) = rep.estimated_remaining_seconds {
            if rep.session_hours > 0
                && matches!(rep.status, HealthState::Valid | HealthState::ExpiringSoon)
            {
                if rem > 0 {
                    return format!("状態: {base} (推定残り {})", format_duration_hm(rem));
                } else {
                    return format!("状態: {base} ({}h 経過)", rep.session_hours);
                }
            }
        }
        format!("状態: {base}")
    }

    fn tooltip_description(&self) -> String {
        let Some(ref rep) = self.report else {
            return self.summary_line();
        };
        let acc = rep.account.as_deref().unwrap_or("(未設定)");
        let proj = rep.project.as_deref().unwrap_or("(未設定)");
        format!("{}\nAccount: {acc}\nProject: {proj}", self.summary_line())
    }
}

impl ksni::Tray for LinuxTray {
    fn id(&self) -> String {
        "io.github.itok01.gcloud-auth-watch".to_owned()
    }

    fn title(&self) -> String {
        if let Some(ref rep) = self.report {
            let proj = rep.project.as_deref().unwrap_or("gcloud");
            return format!("GCloud ({proj}): {}", Self::state_label_ja(rep.status));
        }
        "GCloud Auth Watch".to_owned()
    }

    fn icon_name(&self) -> String {
        String::new()
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        let state = self.report.as_ref().map(|r| r.status);
        vec![render_tray_icon(
            state,
            self.is_checking || self.is_authenticating,
        )]
    }

    fn tool_tip(&self) -> ksni::ToolTip {
        ksni::ToolTip {
            title: "Google Cloud Auth / ADC".to_owned(),
            description: self.tooltip_description(),
            ..ksni::ToolTip::default()
        }
    }

    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        use ksni::menu::*;

        let mut items: Vec<MenuItem<Self>> = Vec::new();

        items.push(
            StandardItem {
                label: self.summary_line(),
                enabled: false,
                ..Default::default()
            }
            .into(),
        );

        if let Some(ref rep) = self.report {
            items.push(
                StandardItem {
                    label: format!("Account: {}", rep.account.as_deref().unwrap_or("(未設定)")),
                    enabled: false,
                    ..Default::default()
                }
                .into(),
            );
            items.push(
                StandardItem {
                    label: format!(
                        "Project: {} ({})",
                        rep.project.as_deref().unwrap_or("(未設定)"),
                        rep.active_config
                    ),
                    enabled: false,
                    ..Default::default()
                }
                .into(),
            );
            if let Some(ref qp) = rep.quota_project {
                items.push(
                    StandardItem {
                        label: format!("Quota Proj: {qp}"),
                        enabled: false,
                        ..Default::default()
                    }
                    .into(),
                );
            }

            let adc_detail = match rep.adc.error_code {
                Some(ref code) => {
                    format!("ADC: {} [{code}]", Self::state_label_ja(rep.adc.state))
                }
                None => format!("ADC: {}", Self::state_label_ja(rep.adc.state)),
            };
            items.push(
                StandardItem {
                    label: adc_detail,
                    enabled: false,
                    ..Default::default()
                }
                .into(),
            );

            if let Some(ref cli) = rep.cli {
                let cli_detail = match cli.error_code {
                    Some(ref code) => {
                        format!("gcloud CLI: {} [{code}]", Self::state_label_ja(cli.state))
                    }
                    None => format!("gcloud CLI: {}", Self::state_label_ja(cli.state)),
                };
                items.push(
                    StandardItem {
                        label: cli_detail,
                        enabled: false,
                        ..Default::default()
                    }
                    .into(),
                );
            }
        }

        if let Some(ref err) = self.last_error {
            items.push(
                StandardItem {
                    label: format!("エラー: {err}"),
                    enabled: false,
                    ..Default::default()
                }
                .into(),
            );
        }

        items.push(MenuItem::Separator);

        items.push(
            StandardItem {
                label: if self.is_authenticating {
                    "ブラウザで認証待機中…".to_owned()
                } else {
                    "再認証 (gcloud auth login --update-adc --force)".to_owned()
                },
                enabled: !self.is_authenticating,
                activate: Box::new(|this: &mut Self| {
                    let _ = this.tx.send(TrayAction::ReauthBrowser);
                }),
                ..Default::default()
            }
            .into(),
        );

        items.push(
            StandardItem {
                label: "Terminalで再認証を開く".to_owned(),
                activate: Box::new(|this: &mut Self| {
                    let _ = this.tx.send(TrayAction::ReauthTerminal);
                }),
                ..Default::default()
            }
            .into(),
        );

        items.push(
            StandardItem {
                label: "コマンドをコピー".to_owned(),
                activate: Box::new(|this: &mut Self| {
                    let _ = this.tx.send(TrayAction::CopyCommand);
                }),
                ..Default::default()
            }
            .into(),
        );

        items.push(
            StandardItem {
                label: if self.is_checking {
                    "確認中…".to_owned()
                } else {
                    "今すぐ状態を再確認".to_owned()
                },
                enabled: !self.is_checking,
                activate: Box::new(|this: &mut Self| {
                    let _ = this.tx.send(TrayAction::CheckNow);
                }),
                ..Default::default()
            }
            .into(),
        );

        items.push(MenuItem::Separator);

        let selected_session_idx = SESSION_HOUR_OPTIONS
            .iter()
            .position(|&h| h == self.settings.session_hours)
            .unwrap_or(2);
        let selected_poll_idx = POLL_MINUTE_OPTIONS
            .iter()
            .position(|&m| m == self.settings.poll_interval_minutes)
            .unwrap_or(1);

        let settings_submenu = SubMenu {
            label: "設定".to_owned(),
            submenu: vec![
                SubMenu {
                    label: "セッション長".to_owned(),
                    submenu: vec![RadioGroup {
                        selected: selected_session_idx,
                        select: Box::new(|this: &mut Self, idx| {
                            let _ = this.tx.send(TrayAction::SetSessionHoursIndex(idx));
                        }),
                        options: vec![
                            RadioItem {
                                label: "8時間".to_owned(),
                                ..Default::default()
                            },
                            RadioItem {
                                label: "12時間".to_owned(),
                                ..Default::default()
                            },
                            RadioItem {
                                label: "16時間 (GCP標準)".to_owned(),
                                ..Default::default()
                            },
                            RadioItem {
                                label: "24時間".to_owned(),
                                ..Default::default()
                            },
                            RadioItem {
                                label: "無期限 (カウント対象外)".to_owned(),
                                ..Default::default()
                            },
                        ],
                    }
                    .into()],
                    ..Default::default()
                }
                .into(),
                SubMenu {
                    label: "確認間隔".to_owned(),
                    submenu: vec![RadioGroup {
                        selected: selected_poll_idx,
                        select: Box::new(|this: &mut Self, idx| {
                            let _ = this.tx.send(TrayAction::SetPollMinutesIndex(idx));
                        }),
                        options: vec![
                            RadioItem {
                                label: "1分".to_owned(),
                                ..Default::default()
                            },
                            RadioItem {
                                label: "5分".to_owned(),
                                ..Default::default()
                            },
                            RadioItem {
                                label: "10分".to_owned(),
                                ..Default::default()
                            },
                            RadioItem {
                                label: "15分".to_owned(),
                                ..Default::default()
                            },
                        ],
                    }
                    .into()],
                    ..Default::default()
                }
                .into(),
                MenuItem::Separator,
                CheckmarkItem {
                    label: "期限切れ時にデスクトップ通知を送る".to_owned(),
                    checked: self.settings.notifications_enabled,
                    activate: Box::new(|this: &mut Self| {
                        let _ = this.tx.send(TrayAction::ToggleNotifications);
                    }),
                    ..Default::default()
                }
                .into(),
                CheckmarkItem {
                    label: "ログイン時に自動起動 (XDG Autostart)".to_owned(),
                    checked: self.autostart_enabled,
                    activate: Box::new(|this: &mut Self| {
                        let _ = this.tx.send(TrayAction::ToggleAutostart);
                    }),
                    ..Default::default()
                }
                .into(),
            ],
            ..Default::default()
        };
        items.push(settings_submenu.into());

        items.push(
            StandardItem {
                label: "終了".to_owned(),
                activate: Box::new(|this: &mut Self| {
                    let _ = this.tx.send(TrayAction::Quit);
                }),
                ..Default::default()
            }
            .into(),
        );

        items
    }
}

pub async fn run_linux_tray() -> Result<(), String> {
    let mut settings = LinuxTraySettings::load();
    sync_session_hours_with_shared_config(&mut settings);
    let (tx, mut rx) = unbounded_channel::<TrayAction>();

    let tray = LinuxTray {
        report: None,
        settings: settings.clone(),
        autostart_enabled: is_autostart_enabled(),
        is_checking: true,
        is_authenticating: false,
        last_error: None,
        tx: tx.clone(),
    };

    let handle = tray
        .spawn()
        .await
        .map_err(|e| format!("Failed to start StatusNotifierItem tray over D-Bus: {e}"))?;

    let _watcher = setup_gcloud_watcher(tx.clone());

    let _ = tx.send(TrayAction::CheckNow);

    let mut current_settings = settings;
    let mut last_notified_state: Option<HealthState> = None;
    let mut poll_interval = tokio::time::interval(Duration::from_secs(
        current_settings.poll_interval_minutes.max(1) * 60,
    ));
    poll_interval.tick().await;

    let mut resume_watchdog = tokio::time::interval(Duration::from_secs(15));
    resume_watchdog.tick().await;
    let mut last_wall_clock = SystemTime::now();

    let mut fs_debounce_deadline: Option<tokio::time::Instant> = None;

    loop {
        let debounce_sleep = async {
            if let Some(deadline) = fs_debounce_deadline {
                tokio::time::sleep_until(deadline).await;
            } else {
                std::future::pending::<()>().await;
            }
        };

        tokio::select! {
            _ = poll_interval.tick() => {
                let _ = tx.send(TrayAction::CheckNow);
            }
            _ = resume_watchdog.tick() => {
                let now = SystemTime::now();
                if let Ok(elapsed) = now.duration_since(last_wall_clock) {
                    if elapsed > Duration::from_secs(45) {
                        let tx_resume = tx.clone();
                        tokio::spawn(async move {
                            tokio::time::sleep(Duration::from_millis(2500)).await;
                            let _ = tx_resume.send(TrayAction::CheckNow);
                        });
                    }
                }
                last_wall_clock = now;
            }
            _ = debounce_sleep => {
                fs_debounce_deadline = None;
                let _ = tx.send(TrayAction::CheckNow);
            }
            Some(action) = rx.recv() => {
                match action {
                    TrayAction::FsChanged => {
                        fs_debounce_deadline = Some(tokio::time::Instant::now() + Duration::from_millis(1500));
                    }
                    TrayAction::CheckNow => {
                        let already_checking = handle
                            .update(|t: &mut LinuxTray| {
                                if t.is_checking {
                                    true
                                } else {
                                    t.is_checking = true;
                                    false
                                }
                            })
                            .await
                            .unwrap_or(true);

                        if already_checking {
                            continue;
                        }

                        let session_hours = current_settings.session_hours;
                        let notifications_on = current_settings.notifications_enabled;

                        let probe_res = tokio::task::spawn_blocking(move || {
                            let opts = ProbeOptions {
                                session_hours,
                                warn_minutes: SharedConfig::load().warn_minutes(),
                                check_cli: true,
                            };
                            let res = run_probe(&opts);
                            if let (Ok(ref report), Ok(paths)) = (&res, GcloudPaths::resolve()) {
                                let _ = write_cache(&paths, report);
                            }
                            res
                        })
                        .await
                        .map_err(|e| format!("Probe task panicked: {e}"))
                        .and_then(|r| r);

                        match probe_res {
                            Ok(report) => {
                                maybe_notify_transition(&report, notifications_on, &mut last_notified_state);
                                let _ = handle
                                    .update(|t: &mut LinuxTray| {
                                        t.is_checking = false;
                                        t.last_error = None;
                                        t.report = Some(report);
                                    })
                                    .await;
                            }
                            Err(err) => {
                                let _ = handle
                                    .update(|t: &mut LinuxTray| {
                                        t.is_checking = false;
                                        t.last_error = Some(err);
                                    })
                                    .await;
                            }
                        }
                    }
                    TrayAction::ReauthBrowser => {
                        let maybe_account = handle
                            .update(|t: &mut LinuxTray| {
                                if t.is_authenticating {
                                    None
                                } else {
                                    t.is_authenticating = true;
                                    t.last_error = None;
                                    Some(t.report.as_ref().and_then(|r| r.account.clone()))
                                }
                            })
                            .await
                            .flatten();

                        let Some(account_opt) = maybe_account else {
                            continue;
                        };

                        let handle_clone = handle.clone();
                        let tx_clone = tx.clone();
                        tokio::spawn(async move {
                            let login_res = tokio::task::spawn_blocking(move || {
                                run_login_update_adc(account_opt.as_deref(), false)
                            })
                            .await
                            .map_err(|e| format!("Login task panicked: {e}"))
                            .and_then(|r| r);

                            let _ = handle_clone
                                .update(|t: &mut LinuxTray| {
                                    t.is_authenticating = false;
                                    if let Err(err) = login_res {
                                        t.last_error = Some(err);
                                    }
                                })
                                .await;

                            let _ = tx_clone.send(TrayAction::CheckNow);
                        });
                    }
                    TrayAction::ReauthTerminal => {
                        if let Err(err) = open_login_in_terminal() {
                            let _ = handle
                                .update(|t: &mut LinuxTray| {
                                    t.last_error = Some(err);
                                })
                                .await;
                        }
                    }
                    TrayAction::CopyCommand => {
                        if let Err(err) = copy_login_command_to_clipboard() {
                            let _ = handle
                                .update(|t: &mut LinuxTray| {
                                    t.last_error = Some(err);
                                })
                                .await;
                        }
                    }
                    TrayAction::SetSessionHoursIndex(idx) => {
                        if let Some(&hours) = SESSION_HOUR_OPTIONS.get(idx) {
                            current_settings.session_hours = hours;
                            current_settings.save();
                            let mut shared = SharedConfig::load();
                            shared.session_hours = Some(hours);
                            if let Err(e) = shared.save() {
                                eprintln!("gcloud-auth-watch-tray: {e}");
                            }
                            let _ = handle
                                .update(|t: &mut LinuxTray| {
                                    t.settings.session_hours = hours;
                                })
                                .await;
                            let _ = tx.send(TrayAction::CheckNow);
                        }
                    }
                    TrayAction::SetPollMinutesIndex(idx) => {
                        if let Some(&mins) = POLL_MINUTE_OPTIONS.get(idx) {
                            current_settings.poll_interval_minutes = mins.max(1);
                            current_settings.save();
                            poll_interval = tokio::time::interval(Duration::from_secs(
                                current_settings.poll_interval_minutes * 60,
                            ));
                            poll_interval.tick().await;
                            let _ = handle
                                .update(|t: &mut LinuxTray| {
                                    t.settings.poll_interval_minutes = mins.max(1);
                                })
                                .await;
                        }
                    }
                    TrayAction::ToggleNotifications => {
                        current_settings.notifications_enabled = !current_settings.notifications_enabled;
                        current_settings.save();
                        let enabled = current_settings.notifications_enabled;
                        let _ = handle
                            .update(|t: &mut LinuxTray| {
                                t.settings.notifications_enabled = enabled;
                            })
                            .await;
                    }
                    TrayAction::ToggleAutostart => {
                        let target = !is_autostart_enabled();
                        let err_opt = set_autostart_enabled(target).err();
                        let actual = is_autostart_enabled();
                        let _ = handle
                            .update(|t: &mut LinuxTray| {
                                t.autostart_enabled = actual;
                                if let Some(err) = err_opt {
                                    t.last_error = Some(err);
                                }
                            })
                            .await;
                    }
                    TrayAction::Quit => {
                        let _ = handle.shutdown().await;
                        break;
                    }
                }
            }
        }
    }

    Ok(())
}

fn setup_gcloud_watcher(tx: UnboundedSender<TrayAction>) -> Option<notify::RecommendedWatcher> {
    let paths = GcloudPaths::resolve().ok()?;
    let _ = fs::create_dir_all(&paths.config_dir);

    let mut watcher =
        notify::recommended_watcher(move |res: Result<notify::Event, notify::Error>| {
            if res.is_ok() {
                let _ = tx.send(TrayAction::FsChanged);
            }
        })
        .ok()?;

    watcher
        .watch(&paths.config_dir, RecursiveMode::Recursive)
        .ok()?;
    Some(watcher)
}

fn maybe_notify_transition(
    report: &StatusReport,
    notifications_enabled: bool,
    last_notified: &mut Option<HealthState>,
) {
    if report.status == HealthState::Valid {
        *last_notified = Some(HealthState::Valid);
        return;
    }

    if !notifications_enabled || *last_notified == Some(report.status) {
        return;
    }

    let account = report.account.as_deref().unwrap_or("Google Cloud");
    match report.status {
        HealthState::Expired => {
            *last_notified = Some(HealthState::Expired);
            let _ = Notification::new()
                .appname("GCloud Auth Watch")
                .summary("gcloud / ADC の認証期限が切れました")
                .body(&format!(
                    "{account} のセッションが失効しました。トレイメニューから再認証 (--update-adc) を実行できます。"
                ))
                .icon("dialog-error")
                .timeout(Timeout::Milliseconds(6000))
                .show();
        }
        HealthState::ExpiringSoon => {
            *last_notified = Some(HealthState::ExpiringSoon);
            let rem = report
                .estimated_remaining_seconds
                .map(format_duration_hm)
                .unwrap_or_else(|| "残りわずか".to_string());
            let _ = Notification::new()
                .appname("GCloud Auth Watch")
                .summary(&format!("gcloud / ADC の期限が近づいています ({rem})"))
                .body(&format!("{account} のセッション有効期限が近づいています。"))
                .icon("dialog-warning")
                .timeout(Timeout::Milliseconds(5000))
                .show();
        }
        _ => {}
    }
}

fn open_login_in_terminal() -> Result<(), String> {
    let shell_script =
        "gcloud auth login --update-adc --force; echo ''; echo 'Press Enter to close...'; read _";

    let mut candidates: Vec<(String, Vec<&str>)> = Vec::new();
    if let Ok(term) = env::var("TERMINAL") {
        if !term.trim().is_empty() {
            candidates.push((term, vec!["-e", "sh", "-c", shell_script]));
        }
    }

    let fallbacks: &[(&str, &[&str])] = &[
        ("x-terminal-emulator", &["-e", "sh", "-c", shell_script]),
        ("ptyxis", &["--", "sh", "-c", shell_script]),
        ("kgx", &["--", "sh", "-c", shell_script]),
        ("gnome-terminal", &["--", "sh", "-c", shell_script]),
        ("konsole", &["-e", "sh", "-c", shell_script]),
        ("xfce4-terminal", &["-x", "sh", "-c", shell_script]),
        ("alacritty", &["-e", "sh", "-c", shell_script]),
        ("kitty", &["sh", "-c", shell_script]),
        ("wezterm", &["start", "--", "sh", "-c", shell_script]),
        ("foot", &["sh", "-c", shell_script]),
        ("xterm", &["-e", "sh", "-c", shell_script]),
    ];

    for (bin, args) in fallbacks {
        candidates.push(((*bin).to_string(), args.to_vec()));
    }

    let path_env = augmented_path_env();
    for (bin, args) in candidates {
        let spawn_res = Command::new(&bin)
            .env("PATH", &path_env)
            .args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        if spawn_res.is_ok() {
            return Ok(());
        }
    }

    Err("利用可能なターミナルエミュレータ ($TERMINAL / gnome-terminal / konsole / alacritty / kitty / foot 等) が見つかりませんでした".to_string())
}

fn copy_login_command_to_clipboard() -> Result<(), String> {
    let text = b"gcloud auth login --update-adc --force";

    let tools: &[(&str, &[&str])] = if env::var_os("WAYLAND_DISPLAY").is_some() {
        &[
            ("wl-copy", &[]),
            ("xclip", &["-selection", "clipboard"]),
            ("xsel", &["--clipboard", "--input"]),
        ]
    } else {
        &[
            ("xclip", &["-selection", "clipboard"]),
            ("xsel", &["--clipboard", "--input"]),
            ("wl-copy", &[]),
        ]
    };

    for (bin, args) in tools {
        if let Ok(mut child) = Command::new(bin)
            .args(*args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(text);
            }
            if let Ok(status) = child.wait() {
                if status.success() {
                    return Ok(());
                }
            }
        }
    }

    Err("クリップボードツール (wl-copy / xclip / xsel) が見つかりませんでした".to_string())
}

/// Session length lives in the shared config.toml so the tray, the shell prompt and the CLI agree.
/// On first launch after upgrading from v0.1.0, a value chosen in this tray is migrated into it.
fn sync_session_hours_with_shared_config(settings: &mut LinuxTraySettings) {
    let shared = SharedConfig::load();
    if !SharedConfig::exists() && settings.session_hours != shared.session_hours() {
        let migrated = SharedConfig {
            session_hours: Some(settings.session_hours),
            ..shared
        };
        let _ = migrated.save();
    } else {
        settings.session_hours = shared.session_hours();
        settings.save();
    }
}
