#[cfg(target_os = "linux")]
mod autostart;
#[cfg(target_os = "linux")]
mod icon;
#[cfg(target_os = "linux")]
mod tray;

#[cfg(target_os = "linux")]
#[tokio::main]
async fn main() -> std::process::ExitCode {
    match tray::run_linux_tray().await {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("Error: {err}");
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(not(target_os = "linux"))]
fn main() -> std::process::ExitCode {
    eprintln!(
        "gcloud-auth-watch-tray is the Linux StatusNotifierItem tray daemon. \
         Use GCloudAuthWatch.app on macOS or GCloudAuthWatch.Tray.exe on Windows."
    );
    std::process::ExitCode::FAILURE
}
