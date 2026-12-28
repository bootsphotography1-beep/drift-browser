#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(any(windows, target_os = "macos"))]
mod desktop;

#[cfg(any(windows, target_os = "macos"))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    desktop::run().map_err(|_| "floe startup failed".into())
}

#[cfg(not(any(windows, target_os = "macos")))]
fn main() {
    eprintln!("floe v0 requires Windows with WebView2 or macOS with WebKit.");
}
