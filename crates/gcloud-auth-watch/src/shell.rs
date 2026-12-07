use crate::cache::{is_cache_stale, read_cache, trigger_background_refresh_if_needed};
use crate::config::{ActiveConfigInfo, GcloudPaths};
use crate::probe::{format_duration_hm, HealthState};
use clap::ValueEnum;

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum PromptFormat {
    Zsh,
    Bash,
    Plain,
    Starship,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum InitShell {
    Zsh,
    Bash,
    Starship,
}

pub struct PromptRenderOptions {
    pub format: PromptFormat,
    pub only_when_unhealthy: bool,
    pub no_color: bool,
    pub ttl_seconds: i64,
    pub session_hours: u64,
    pub warn_minutes: u64,
}

/// Renders a prompt segment in <2ms using only local files (`status.json` + `active_config`),
/// spawning a detached background refresh when the cache is missing or stale.
pub fn render_prompt(paths: &GcloudPaths, opts: &PromptRenderOptions) -> Option<String> {
    let cached = read_cache(paths);

    let needs_refresh = match &cached {
        Some(c) => is_cache_stale(c, paths, opts.ttl_seconds),
        None => true,
    };

    if needs_refresh {
        trigger_background_refresh_if_needed(paths, opts.session_hours, opts.warn_minutes);
    }

    // Live project name from ~/.config/gcloud/configurations/config_* so `gcloud config set project`
    // reflects instantaneously even before the next OAuth refresh!
    let live_cfg = ActiveConfigInfo::load(paths);

    let Some(cached) = cached else {
        if opts.only_when_unhealthy {
            return None;
        }
        let proj = live_cfg.project.as_deref().unwrap_or("gcloud");
        return Some(style_segment(
            &format!("☁ {proj} (…)"),
            AnsiColor::Dim,
            opts.format,
            opts.no_color,
        ));
    };

    let report = &cached.report;
    if opts.only_when_unhealthy && report.status == HealthState::Valid {
        return None;
    }

    let proj = live_cfg
        .project
        .as_deref()
        .or(report.project.as_deref())
        .unwrap_or("gcloud");

    let (text, color) = match report.status {
        HealthState::Valid => {
            if let Some(rem) = report.estimated_remaining_seconds {
                if rem > 0 {
                    (
                        format!("☁ {proj} ✓ {}", format_duration_hm(rem)),
                        AnsiColor::Green,
                    )
                } else {
                    (format!("☁ {proj} ✓"), AnsiColor::Green)
                }
            } else {
                (format!("☁ {proj} ✓"), AnsiColor::Green)
            }
        }
        HealthState::ExpiringSoon => {
            let rem = report.estimated_remaining_seconds.unwrap_or(0);
            (
                format!("☁ {proj} ⚠ {}", format_duration_hm(rem)),
                AnsiColor::Yellow,
            )
        }
        HealthState::Expired => (format!("☁ {proj} ✗ ADC期限切れ"), AnsiColor::Red),
        HealthState::Missing => (format!("☁ {proj} ∅ ADC未設定"), AnsiColor::Yellow),
        HealthState::Error => (format!("☁ {proj} ?"), AnsiColor::Dim),
    };

    Some(style_segment(&text, color, opts.format, opts.no_color))
}

#[derive(Debug, Clone, Copy)]
enum AnsiColor {
    Green,
    Yellow,
    Red,
    Dim,
}

impl AnsiColor {
    fn code(self) -> &'static str {
        match self {
            AnsiColor::Green => "\x1b[32m",
            AnsiColor::Yellow => "\x1b[33m",
            AnsiColor::Red => "\x1b[31;1m",
            AnsiColor::Dim => "\x1b[2m",
        }
    }
}

fn style_segment(text: &str, color: AnsiColor, format: PromptFormat, no_color: bool) -> String {
    if no_color {
        return text.to_string();
    }
    let start = color.code();
    let reset = "\x1b[0m";
    match format {
        // Zsh requires %{...%} around zero-width ANSI sequences so RPROMPT/PROMPT width is exact
        PromptFormat::Zsh => format!("%{{{start}%}}{text}%{{{reset}%}}"),
        // Bash Readline requires \x01...\x02 around zero-width ANSI sequences in PS1
        PromptFormat::Bash => format!("\x01{start}\x02{text}\x01{reset}\x02"),
        PromptFormat::Plain | PromptFormat::Starship => format!("{start}{text}{reset}"),
    }
}

pub fn generate_init_script(shell: InitShell, only_when_unhealthy: bool) -> String {
    let extra_flag = if only_when_unhealthy {
        " --only-when-unhealthy"
    } else {
        ""
    };

    match shell {
        InitShell::Zsh => format!(
            r#"# gcloud-auth-watch Zsh integration
# Add to ~/.zshrc: eval "$(gcloud-auth-watch init zsh{extra_flag})"
gcloud_auth_prompt_info() {{
  command gcloud-auth-watch prompt --format zsh{extra_flag} 2>/dev/null
}}

setopt PROMPT_SUBST
if [[ "$RPROMPT" != *"gcloud_auth_prompt_info"* ]]; then
  RPROMPT='$(gcloud_auth_prompt_info)'"${{RPROMPT:+ $RPROMPT}}"
fi
"#
        ),
        InitShell::Bash => format!(
            r#"# gcloud-auth-watch Bash integration
# Add to ~/.bashrc: eval "$(gcloud-auth-watch init bash{extra_flag})"
__gcloud_auth_watch_prompt() {{
  GCLOUD_AUTH_PROMPT="$(command gcloud-auth-watch prompt --format bash{extra_flag} 2>/dev/null)"
}}

if [[ ";${{PROMPT_COMMAND:-}};" != *";__gcloud_auth_watch_prompt;"* ]]; then
  PROMPT_COMMAND="__gcloud_auth_watch_prompt${{PROMPT_COMMAND:+;$PROMPT_COMMAND}}"
fi

if [[ "$PS1" != *"GCLOUD_AUTH_PROMPT"* ]]; then
  PS1='${{GCLOUD_AUTH_PROMPT:+${{GCLOUD_AUTH_PROMPT}} }}'"$PS1"
fi
"#
        ),
        InitShell::Starship => format!(
            r#"# Paste into ~/.config/starship.toml:
[custom.gcloud_auth]
command = "gcloud-auth-watch prompt --format starship --no-color{extra_flag}"
when = true
format = "[$output]($style) "
style = "bold blue"
description = "Google Cloud CLI & ADC session expiration status"
"#
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wraps_ansi_sequences_properly_for_zsh_and_bash() {
        let z = style_segment("test", AnsiColor::Red, PromptFormat::Zsh, false);
        assert!(z.starts_with("%{\x1b[31;1m%}"));
        assert!(z.ends_with("%{\x1b[0m%}"));

        let b = style_segment("test", AnsiColor::Green, PromptFormat::Bash, false);
        assert!(b.starts_with("\x01\x1b[32m\x02"));
        assert!(b.ends_with("\x01\x1b[0m\x02"));
    }
}
