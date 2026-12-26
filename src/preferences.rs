//! Per-user sidebar mode preferences.
//!
//! Stores a single setting, the sidebar mode, as JSON in a per-user
//! directory: `%LOCALAPPDATA%/Drift` on Windows and
//! `~/Library/Application Support/Drift` on macOS. Both `load` and `save`
//! take an explicit path so tests and callers never have to touch the real
//! preferences file. A missing, unreadable, or malformed file means
//! first-run: `load` returns `None` and the host shows its first-run
//! experience. `save` replaces any existing file on both Windows and macOS.

use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// File name of the preferences file inside the per-user Drift directory.
const FILE_NAME: &str = "preferences.json";

/// How the sidebar presents itself next to the web content.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SidebarMode {
    /// Sidebar floats over the content.
    Overlay,
    /// Sidebar takes its own column and pushes content aside.
    Push,
}

/// On-disk shape of the preferences file.
#[derive(Serialize, Deserialize)]
struct Preferences {
    sidebar_mode: SidebarMode,
}

/// Loads the saved sidebar mode, or `None` on first run.
///
/// Any failure - missing file, unreadable file, malformed JSON, wrong
/// shape, or an unknown mode value - returns `None` so the host can show
/// the first-run experience. Never panics.
pub fn load(path: &Path) -> Option<SidebarMode> {
    let bytes = fs::read(path).ok()?;
    let prefs: Preferences = serde_json::from_slice(&bytes).ok()?;
    Some(prefs.sidebar_mode)
}

/// Saves the sidebar mode, replacing any existing preferences file.
///
/// Publish the completed file in one rename, preserving the old file on failure.
pub fn save(path: &Path, mode: SidebarMode) -> io::Result<()> {
    let bytes =
        serde_json::to_vec_pretty(&Preferences { sidebar_mode: mode }).map_err(io::Error::other)?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut tmp = path.as_os_str().to_os_string();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    fs::write(&tmp, &bytes)?;
    fs::rename(&tmp, path)?;
    Ok(())
}

/// Returns the per-user preferences file location.
///
/// Windows: `%LOCALAPPDATA%/Drift/preferences.json`.
/// macOS: `~/Library/Application Support/Drift/preferences.json`.
/// Other platforms have no per-user location yet and return `None`.
/// Returns `None` if the required environment variable is unset.
#[cfg(target_os = "windows")]
pub fn path() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|base| join(base, &["Drift", FILE_NAME]))
}

/// Returns the per-user preferences file location.
///
/// Windows: `%LOCALAPPDATA%/Drift/preferences.json`.
/// macOS: `~/Library/Application Support/Drift/preferences.json`.
/// Other platforms have no per-user location yet and return `None`.
/// Returns `None` if the required environment variable is unset.
#[cfg(target_os = "macos")]
pub fn path() -> Option<PathBuf> {
    std::env::var_os("HOME").map(|base| {
        join(
            base,
            &["Library", "Application Support", "Drift", FILE_NAME],
        )
    })
}

/// Returns the per-user preferences file location.
///
/// Windows: `%LOCALAPPDATA%/Drift/preferences.json`.
/// macOS: `~/Library/Application Support/Drift/preferences.json`.
/// Other platforms have no per-user location yet and return `None`.
/// Returns `None` if the required environment variable is unset.
#[cfg(not(any(target_os = "windows", target_os = "macos")))]
pub fn path() -> Option<PathBuf> {
    None
}

/// Joins path components onto a base directory. Kept pure so the per-user
/// path layout is testable without reading the real environment.
#[cfg(any(target_os = "windows", target_os = "macos", test))]
fn join(base: OsString, components: &[&str]) -> PathBuf {
    components
        .iter()
        .fold(PathBuf::from(base), |acc, c| acc.join(c))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    static COUNTER: AtomicU32 = AtomicU32::new(0);

    /// A unique temporary directory that removes itself on drop. Tests never
    /// touch the real per-user preferences location.
    struct TestDir(PathBuf);

    impl TestDir {
        fn new() -> Self {
            let n = COUNTER.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!(
                "drift-preferences-test-{}-{}",
                std::process::id(),
                n
            ));
            fs::create_dir_all(&dir).unwrap();
            TestDir(dir)
        }

        fn file(&self) -> PathBuf {
            self.0.join(FILE_NAME)
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn roundtrip_preserves_mode() {
        let dir = TestDir::new();
        let file = dir.file();
        save(&file, SidebarMode::Overlay).unwrap();
        assert_eq!(load(&file), Some(SidebarMode::Overlay));
        save(&file, SidebarMode::Push).unwrap();
        assert_eq!(load(&file), Some(SidebarMode::Push));
    }

    #[test]
    fn save_replaces_existing_file() {
        let dir = TestDir::new();
        let file = dir.file();
        save(&file, SidebarMode::Overlay).unwrap();
        // Second save must overwrite, not fail or append.
        save(&file, SidebarMode::Push).unwrap();
        assert_eq!(load(&file), Some(SidebarMode::Push));
        // No temporary file is left behind.
        let mut tmp = file.as_os_str().to_os_string();
        tmp.push(".tmp");
        assert!(!PathBuf::from(tmp).exists());
    }

    #[test]
    fn save_creates_missing_parent_directories() {
        let dir = TestDir::new();
        let file = dir.0.join("nested").join("deeper").join(FILE_NAME);
        save(&file, SidebarMode::Push).unwrap();
        assert_eq!(load(&file), Some(SidebarMode::Push));
    }

    #[test]
    fn missing_file_means_first_run() {
        let dir = TestDir::new();
        assert_eq!(load(&dir.file()), None);
    }

    #[test]
    fn malformed_json_means_first_run() {
        let dir = TestDir::new();
        let file = dir.file();
        fs::write(&file, b"this is not json {").unwrap();
        assert_eq!(load(&file), None);
    }

    #[test]
    fn wrong_shape_means_first_run() {
        let dir = TestDir::new();
        let file = dir.file();
        // A bare mode string instead of the preferences object.
        fs::write(&file, b"\"overlay\"").unwrap();
        assert_eq!(load(&file), None);
        // Unknown mode value.
        fs::write(&file, b"{\"sidebar_mode\": \"sideways\"}").unwrap();
        assert_eq!(load(&file), None);
        // Missing the mode key entirely.
        fs::write(&file, b"{}").unwrap();
        assert_eq!(load(&file), None);
    }

    #[test]
    fn mode_serializes_lowercase() {
        assert_eq!(
            serde_json::to_string(&SidebarMode::Overlay).unwrap(),
            "\"overlay\""
        );
        assert_eq!(
            serde_json::to_string(&SidebarMode::Push).unwrap(),
            "\"push\""
        );
        assert_eq!(
            serde_json::from_str::<SidebarMode>("\"push\"").unwrap(),
            SidebarMode::Push
        );
    }

    #[test]
    fn join_builds_per_user_path() {
        let p = join(
            OsString::from("/base"),
            &["Library", "Application Support", "Drift", FILE_NAME],
        );
        assert_eq!(
            p,
            PathBuf::from("/base/Library/Application Support/Drift/preferences.json")
        );
        let p = join(
            OsString::from("C:\\Users\\x\\AppData\\Local"),
            &["Drift", FILE_NAME],
        );
        assert!(p.ends_with(Path::new("Drift").join(FILE_NAME)));
    }

    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    #[test]
    fn no_per_user_path_on_unsupported_platforms() {
        assert_eq!(path(), None);
    }
}
