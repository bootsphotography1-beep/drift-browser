//! Read-only detection of Wield's automatic window tiling on macOS.
//!
//! [`enabled`] is true only when all of the following hold:
//!
//! - WieldMac.app is installed at `/Applications/WieldMac.app`,
//! - the WieldMac process is running, matched by exact executable path in
//!   `ps` output (no shell, no `NSRunningApplication`), excluding the
//!   `--wield-calculator-worker` helper process, and
//! - `~/Library/Application Support/Wield/config.json` exists and sets
//!   `windowManagementEnabled` to `true`.
//!
//! This module never writes to Wield's app bundle, process list, or config;
//! detection is strictly read-only. Any missing, unreadable, or ambiguous
//! piece fails safe and reports `false`, so Drift never assumes tiling is
//! active unless Wield explicitly says so. On non-macOS platforms
//! [`enabled`] always returns `false`.

#[cfg(any(target_os = "macos", test))]
use std::path::{Path, PathBuf};

#[cfg(target_os = "macos")]
use std::process::Command;

/// Installed location of the Wield macOS app bundle.
#[cfg(target_os = "macos")]
const APP_PATH: &str = "/Applications/WieldMac.app";

/// Exact executable path of the WieldMac process.
///
/// If the binary inside the bundle is ever renamed, update this constant;
/// matching is exact so a wrong value fails safe (reports not running)
/// rather than matching the wrong process.
#[cfg(any(target_os = "macos", test))]
const EXECUTABLE_PATH: &str = "/Applications/WieldMac.app/Contents/MacOS/WieldMac";

/// Argument marking Wield's calculator worker child process. It shares the
/// main executable path but is a helper, not the running app, so any process
/// line carrying this argument is excluded from detection.
#[cfg(any(target_os = "macos", test))]
const WORKER_ARG: &str = "--wield-calculator-worker";

/// Returns true when Wield's automatic tiling should be treated as active.
///
/// macOS only; always `false` elsewhere. Never panics and never modifies
/// anything: every check is a read and every failure returns `false`.
#[cfg(target_os = "macos")]
pub fn enabled() -> bool {
    if !app_installed(Path::new(APP_PATH)) {
        return false;
    }
    if !wield_running() {
        return false;
    }
    let Some(home) = std::env::var_os("HOME") else {
        return false;
    };
    let Ok(json) = std::fs::read_to_string(config_path_from(home)) else {
        // Missing or unreadable config fails safe: no tiling assumed.
        return false;
    };
    config_enables_tiling(&json)
}

/// Returns true when Wield's automatic tiling should be treated as active.
///
/// macOS only; always `false` elsewhere. Never panics and never modifies
/// anything: every check is a read and every failure returns `false`.
#[cfg(not(target_os = "macos"))]
pub fn enabled() -> bool {
    false
}

/// True when an app bundle exists at `app_path`. Pure and path-parameterized
/// so tests can point it at temporary directories instead of /Applications.
#[cfg(any(target_os = "macos", test))]
fn app_installed(app_path: &Path) -> bool {
    app_path.is_dir()
}

/// Maps a home directory to Wield's config file. Pure so tests can verify
/// the layout without reading the real home directory.
#[cfg(any(target_os = "macos", test))]
fn config_path_from(home: std::ffi::OsString) -> PathBuf {
    PathBuf::from(home)
        .join("Library")
        .join("Application Support")
        .join("Wield")
        .join("config.json")
}

/// Runs `ps` directly (no shell) and reports whether the exact WieldMac
/// executable is running. Any failure to run or parse `ps` returns false.
#[cfg(target_os = "macos")]
fn wield_running() -> bool {
    let Ok(output) = Command::new("/bin/ps")
        .args([
            "-U",
            &std::env::var("USER").unwrap_or_default(),
            "-ww",
            "-o",
            "command=",
        ])
        .output()
    else {
        return false;
    };
    if !output.status.success() {
        return false;
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    ps_shows_wield_running(&stdout, EXECUTABLE_PATH)
}

/// Parses `ps -axo command=` output and reports whether the exact WieldMac
/// executable path appears as a process.
///
/// Matching is exact on the first whitespace-delimited token (the process
/// path; the rest of the line is arguments), so similar names, other
/// directories, and substring matches do not count. Lines containing
/// [`WORKER_ARG`] are skipped entirely: the calculator worker shares the
/// executable path but is not the app. Pure so tests can supply fixture
/// output instead of inspecting real processes.
#[cfg(any(target_os = "macos", test))]
fn ps_shows_wield_running(ps_output: &str, executable_path: &str) -> bool {
    ps_output.lines().any(|line| {
        let line = line.trim();
        if line.is_empty() || line.contains(WORKER_ARG) {
            return false;
        }
        let exe = line.split_whitespace().next().unwrap_or("");
        exe == executable_path
    })
}

/// Interprets the content of Wield's config.json.
///
/// Only an explicit `"windowManagementEnabled": true` enables tiling. An
/// explicit `false`, a missing key, a non-boolean value, or malformed JSON
/// all fail safe to `false`. Pure so tests can supply fixture content
/// instead of reading Wield's real config.
#[cfg(any(target_os = "macos", test))]
fn config_enables_tiling(json: &str) -> bool {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(json) else {
        return false;
    };
    value
        .get("windowManagementEnabled")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsString;
    use std::fs;
    use std::sync::atomic::{AtomicU32, Ordering};

    static COUNTER: AtomicU32 = AtomicU32::new(0);

    /// A unique temporary directory that removes itself on drop. Tests never
    /// touch the real Wield app, processes, or config.
    struct TestDir(PathBuf);

    impl TestDir {
        fn new() -> Self {
            let n = COUNTER.fetch_add(1, Ordering::Relaxed);
            let dir =
                std::env::temp_dir().join(format!("drift-wield-test-{}-{}", std::process::id(), n));
            fs::create_dir_all(&dir).unwrap();
            TestDir(dir)
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn exact_process_path_is_detected() {
        let ps = format!("{EXECUTABLE_PATH}\n");
        assert!(ps_shows_wield_running(&ps, EXECUTABLE_PATH));
    }

    #[test]
    fn process_with_arguments_is_detected() {
        let ps = format!("{EXECUTABLE_PATH} --some-flag value\n");
        assert!(ps_shows_wield_running(&ps, EXECUTABLE_PATH));
    }

    #[test]
    fn calculator_worker_is_excluded() {
        // The worker alone never counts as the app running.
        let worker_only = format!("{EXECUTABLE_PATH} {WORKER_ARG}\n");
        assert!(!ps_shows_wield_running(&worker_only, EXECUTABLE_PATH));
        // The main process next to its worker still counts.
        let both = format!("{EXECUTABLE_PATH} {WORKER_ARG}\n{EXECUTABLE_PATH}\n");
        assert!(ps_shows_wield_running(&both, EXECUTABLE_PATH));
    }

    #[test]
    fn similar_paths_do_not_match() {
        for line in [
            "/Applications/WieldMac.app/Contents/MacOS/WieldMacHelper",
            "/Applications/WieldMac.app/Contents/MacOS/WieldMac.bak",
            "/Users/x/Applications/WieldMac.app/Contents/MacOS/WieldMac",
            "/Applications/OtherWieldMac.app/Contents/MacOS/WieldMac",
            "WieldMac",
            "",
        ] {
            assert!(
                !ps_shows_wield_running(line, EXECUTABLE_PATH),
                "should not match: {line:?}"
            );
        }
    }

    #[test]
    fn config_requires_explicit_true() {
        assert!(config_enables_tiling(
            r#"{"windowManagementEnabled": true}"#
        ));
        // Explicit false is honored: tiling is off.
        assert!(!config_enables_tiling(
            r#"{"windowManagementEnabled": false}"#
        ));
        // Missing key, wrong type, and malformed JSON all fail safe.
        assert!(!config_enables_tiling(r#"{}"#));
        assert!(!config_enables_tiling(
            r#"{"windowManagementEnabled": "true"}"#
        ));
        assert!(!config_enables_tiling(r#"{"windowManagementEnabled": 1}"#));
        assert!(!config_enables_tiling("not json {"));
        assert!(!config_enables_tiling(""));
    }

    #[test]
    fn config_tolerates_other_keys() {
        assert!(config_enables_tiling(
            r#"{"windowManagementEnabled": true, "unrelated": [1, 2]}"#
        ));
    }

    #[test]
    fn app_installed_requires_a_directory() {
        let dir = TestDir::new();
        let app = dir.0.join("WieldMac.app");
        assert!(!app_installed(&app));
        fs::create_dir_all(&app).unwrap();
        assert!(app_installed(&app));
        // A plain file is not an installed app bundle.
        let file = dir.0.join("WieldMac.app.file");
        fs::write(&file, b"x").unwrap();
        assert!(!app_installed(&file));
    }

    #[test]
    fn config_path_layout() {
        let p = config_path_from(OsString::from("/Users/fin"));
        assert_eq!(
            p,
            PathBuf::from("/Users/fin/Library/Application Support/Wield/config.json")
        );
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn disabled_off_macos() {
        // On non-macOS platforms detection is compiled out and always false,
        // without touching any Wield state.
        assert!(!enabled());
    }
}
