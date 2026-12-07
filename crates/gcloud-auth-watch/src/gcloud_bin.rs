use std::env;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub fn candidate_bin_dirs() -> Vec<PathBuf> {
    let mut dirs_out = Vec::new();

    if let Some(path_os) = env::var_os("PATH") {
        dirs_out.extend(env::split_paths(&path_os));
    }

    #[cfg(windows)]
    let extra: Vec<PathBuf> = {
        let mut v = Vec::new();
        if let Some(local) = env::var_os("LOCALAPPDATA") {
            v.push(PathBuf::from(local).join(r"Google\Cloud SDK\google-cloud-sdk\bin"));
        }
        if let Some(pf86) = env::var_os("ProgramFiles(x86)") {
            v.push(PathBuf::from(pf86).join(r"Google\Cloud SDK\google-cloud-sdk\bin"));
        }
        if let Some(pf) = env::var_os("ProgramFiles") {
            v.push(PathBuf::from(pf).join(r"Google\Cloud SDK\google-cloud-sdk\bin"));
        }
        if let Some(home) = dirs::home_dir() {
            v.push(home.join(r"scoop\shims"));
        }
        v
    };

    #[cfg(not(windows))]
    let extra: Vec<PathBuf> = {
        let mut v = vec![
            PathBuf::from("/opt/homebrew/bin"),
            PathBuf::from("/opt/homebrew/share/google-cloud-sdk/bin"),
            PathBuf::from("/usr/local/bin"),
            PathBuf::from("/usr/local/share/google-cloud-sdk/bin"),
            PathBuf::from("/snap/bin"),
            PathBuf::from("/usr/bin"),
            PathBuf::from("/bin"),
        ];
        if let Some(home) = dirs::home_dir() {
            v.push(home.join("google-cloud-sdk/bin"));
            v.push(home.join(".local/share/mise/shims"));
            v.push(home.join(".asdf/shims"));
            v.push(home.join(".local/bin"));
        }
        v
    };

    for d in extra {
        if !dirs_out.iter().any(|existing| existing == &d) {
            dirs_out.push(d);
        }
    }

    dirs_out
}

pub fn augmented_path_env() -> OsString {
    env::join_paths(candidate_bin_dirs())
        .unwrap_or_else(|_| env::var_os("PATH").unwrap_or_default())
}

pub fn find_gcloud_binary() -> Option<PathBuf> {
    for env_key in ["GCLOUD_BIN", "CLOUDSDK_BIN"] {
        if let Some(val) = env::var_os(env_key) {
            let p = PathBuf::from(val);
            if is_executable_file(&p) {
                return Some(p);
            }
        }
    }

    #[cfg(windows)]
    let binary_names = ["gcloud.cmd", "gcloud.exe", "gcloud.bat"];
    #[cfg(not(windows))]
    let binary_names = ["gcloud"];

    for dir in candidate_bin_dirs() {
        for name in binary_names {
            let candidate = dir.join(name);
            if is_executable_file(&candidate) {
                return Some(candidate);
            }
        }
    }

    None
}

fn is_executable_file(path: &Path) -> bool {
    if !path.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = path.metadata() {
            return meta.permissions().mode() & 0o111 != 0;
        }
        false
    }
    #[cfg(not(unix))]
    {
        true
    }
}

pub fn gcloud_command(gcloud_bin: &Path) -> Command {
    let mut cmd = Command::new(gcloud_bin);
    cmd.env("PATH", augmented_path_env());
    cmd.env("CLOUDSDK_CORE_DISABLE_PROMPTS", "1");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

pub fn run_login_update_adc(account: Option<&str>, interactive_tty: bool) -> Result<(), String> {
    let gcloud = find_gcloud_binary().ok_or_else(|| {
        "gcloud CLI was not found in PATH or standard Google Cloud SDK installation directories"
            .to_string()
    })?;

    let mut cmd = Command::new(&gcloud);
    cmd.env("PATH", augmented_path_env());
    // `--force` is essential: without it gcloud re-uses the stored credential ("Re-using locally
    // stored credentials") and the Google Cloud session is NOT renewed.
    cmd.args(["auth", "login", "--update-adc", "--force"]);

    if let Some(acc) = account {
        if !acc.trim().is_empty() {
            cmd.arg(format!("--account={}", acc.trim()));
        }
    }

    if !interactive_tty {
        cmd.arg("--quiet");
        cmd.stdin(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
    }

    let status = cmd
        .status()
        .map_err(|e| format!("Failed to launch {}: {e}", gcloud.display()))?;

    if status.success() {
        Ok(())
    } else {
        Err(format!(
            "`gcloud auth login --update-adc --force` exited with status {status}"
        ))
    }
}
