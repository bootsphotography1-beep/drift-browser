//! Per-user saved preferences for floe v2.
//!
//! Stores settings as JSON in a per-user directory:
//! `%LOCALAPPDATA%/floe` on Windows and
//! `~/Library/Application Support/floe` on macOS. Both `load_current` and
//! `save` take an explicit path so tests and callers never have to touch
//! the real preferences file.
//!
//! Each field has its own default, so one missing or invalid value never
//! resets the rest. A v0.2 file (only `sidebar_mode`, no `onboarded`)
//! keeps that mode and shows setup. When no `floe` file exists, the
//! pre-rename `Drift` folder is read once for `sidebar_mode` and left
//! untouched.

use std::ffi::OsString;
#[cfg(test)]
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// File name of the preferences file inside the per-user floe directory.
pub const FILE_NAME: &str = "preferences.json";

/// Current preferences file format version.
const CURRENT_VERSION: u8 = 1;

/// How the sidebar presents itself next to the web content.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SidebarMode {
    /// Sidebar floats over the content.
    #[default]
    Overlay,
    /// Sidebar takes its own column and pushes content aside.
    Push,
}

/// Where tabs live in the window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TabPosition {
    /// Tabs in a sidebar on the left.
    #[default]
    Side,
    /// Tabs in a bar above the header.
    Top,
}

/// The six Japanese ink themes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    /// 群青 ultramarine (default).
    #[default]
    Gunjo,
    /// 浅葱 blue-green.
    Asagi,
    /// 緑青 malachite.
    Rokusho,
    /// 弁柄 iron red.
    Bengara,
    /// 紫根 deep purple.
    Shikon,
    /// 墨 ink black.
    Sumi,
}

/// The place behind a new tab. Each one follows the local time of day, except
/// for a picture of one's own (`src/backdrop.rs`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Scene {
    /// Mount Fuji, a lake and cherry blossom.
    #[default]
    Sakura,
    /// A bamboo grove in the mist.
    Bamboo,
    /// Peaks, a lake and falling snow.
    Alpine,
    /// A harbor with lanterns.
    Coast,
    /// The picture that was uploaded last.
    Custom,
}

/// The small mark in front of "New tab".
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TabIcon {
    /// The one that belongs to the background. A picture of one's own has none.
    #[default]
    Auto,
    Blossom,
    Leaf,
    Snow,
    Wave,
    /// A plain dot.
    Dot,
    None,
}

/// How the user heard about floe. Stored locally, never sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HeardFrom {
    Friend,
    X,
    Youtube,
    Reddit,
    Search,
    Other,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Appearance {
    #[default]
    System,
    Light,
    Dark,
}

/// The typeface of tabs, menus and the address bar.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Font {
    /// The system's own: SF Pro on macOS, Segoe UI on Windows. This name used to
    /// mean Work Sans, the old default, so files saved then follow the new one.
    #[default]
    Plain,
    /// Work Sans.
    Work,
    /// Literata.
    Book,
    /// Klee One.
    Pencil,
}

/// Where words typed into the address bar are looked up.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Search {
    #[default]
    Google,
    Bing,
    Duckduckgo,
    Brave,
}

impl Search {
    /// The results page of this engine, ready for a `q` parameter.
    pub fn page(self) -> &'static str {
        match self {
            Self::Google => "https://www.google.com/search",
            Self::Bing => "https://www.bing.com/search",
            Self::Duckduckgo => "https://duckduckgo.com/",
            Self::Brave => "https://search.brave.com/search",
        }
    }
}

fn balanced() -> u8 {
    50
}

fn clarity(value: i64) -> u8 {
    value.clamp(0, 100) as u8
}

fn deserialize_clarity<'de, D: serde::Deserializer<'de>>(d: D) -> Result<u8, D::Error> {
    i64::deserialize(d).map(clarity)
}

/// Thousandths of the available travel in a pane. An absent widget is off.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Widgets {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub canvas: Option<[u16; 2]>,
}

/// Saved preferences, format version 1.
///
/// Every field has its own default so a single missing or invalid value
/// in the file never resets the others.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Preferences {
    pub version: u8,
    pub onboarded: bool,
    pub heard_from: Option<HeardFrom>,
    pub theme: Theme,
    #[serde(default)]
    pub scene: Scene,
    #[serde(default)]
    pub tab_icon: TabIcon,
    #[serde(default)]
    pub appearance: Appearance,
    pub tab_position: TabPosition,
    pub glass: bool,
    /// Frost amount from clear (0) through balanced (50) to frosted (100).
    #[serde(default = "balanced", deserialize_with = "deserialize_clarity")]
    pub clarity: u8,
    pub sidebar_mode: SidebarMode,
    #[serde(default)]
    pub font: Font,
    #[serde(default)]
    pub search: Search,
    #[serde(default)]
    pub widgets: Widgets,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            version: CURRENT_VERSION,
            onboarded: false,
            heard_from: None,
            theme: Theme::Gunjo,
            scene: Scene::Sakura,
            tab_icon: TabIcon::Auto,
            appearance: Appearance::System,
            tab_position: TabPosition::Side,
            glass: true,
            clarity: balanced(),
            sidebar_mode: SidebarMode::Push,
            font: Font::Plain,
            search: Search::Google,
            widgets: Widgets::default(),
        }
    }
}

/// Extracts a field from a JSON value, falling back to `default` when the
/// field is missing or fails to deserialize.
fn field<T: serde::de::DeserializeOwned>(value: &serde_json::Value, key: &str, default: T) -> T {
    value
        .get(key)
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or(default)
}

/// Builds a `Preferences` from a parsed JSON value, applying per-field
/// defaults for missing or invalid fields.
fn preferences_from_value(value: &serde_json::Value) -> Preferences {
    let defaults = Preferences::default();
    Preferences {
        version: field(value, "version", defaults.version),
        onboarded: field(value, "onboarded", defaults.onboarded),
        heard_from: field(value, "heard_from", defaults.heard_from),
        theme: field(value, "theme", defaults.theme),
        scene: field(value, "scene", defaults.scene),
        tab_icon: field(value, "tab_icon", defaults.tab_icon),
        appearance: field(value, "appearance", defaults.appearance),
        tab_position: field(value, "tab_position", defaults.tab_position),
        glass: field(value, "glass", defaults.glass),
        clarity: clarity(field(value, "clarity", i64::from(defaults.clarity))),
        sidebar_mode: field(value, "sidebar_mode", defaults.sidebar_mode),
        font: field(value, "font", defaults.font),
        search: field(value, "search", defaults.search),
        widgets: field(value, "widgets", defaults.widgets),
    }
}

/// Returns the legacy pre-rename preferences path (`Drift` folder) for a
/// given current `floe` path, if it can be derived.
fn legacy_path(path: &Path) -> Option<PathBuf> {
    Some(path.parent()?.parent()?.join("Drift").join(FILE_NAME))
}

/// Loads preferences from `path`, falling back to the legacy `Drift`
/// folder and then to defaults. Never fails: a missing, unreadable, or
/// malformed file means first-run defaults.
///
/// When the current file is absent but a legacy `Drift` file exists, its
/// `sidebar_mode` is read once, saved to `path`, and the `Drift` folder is
/// left untouched.
pub fn load_current(path: &Path) -> Preferences {
    load(path).0
}

/// Loads preferences without moving damaged files.
pub fn load(path: &Path) -> (Preferences, bool) {
    match inspect(path) {
        Ok(result) => result,
        Err(_) => (Preferences::default(), false),
    }
}

/// Inspect preferences without moving anything. The boolean is `true` when the
/// file exists and failed authentication or JSON decoding. Other I/O errors are
/// returned so an unreachable file is never treated as damaged.
pub fn inspect(path: &Path) -> io::Result<(Preferences, bool)> {
    let profile = crate::profile::active()?;
    inspect_with(&profile, path)
}

/// Inspect preferences using an explicit profile instance.
pub fn inspect_with(
    profile: &crate::profile::Profile,
    path: &Path,
) -> io::Result<(Preferences, bool)> {
    match profile.read(path, 1024 * 1024) {
        Ok(bytes) => match serde_json::from_slice::<serde_json::Value>(&bytes) {
            Ok(value) => Ok((preferences_from_value(&value), false)),
            Err(_) => Ok((Preferences::default(), true)),
        },
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok((legacy_with(profile, path), false)),
        Err(e) if e.kind() == io::ErrorKind::InvalidData => Ok((Preferences::default(), true)),
        Err(e) => Err(e),
    }
}

/// Preserve onboarding status for an existing profile whose preferences were
/// set aside after explicit consent.
pub fn finish_start(path: &Path, mut prefs: Preferences, lost: bool, known: bool) -> Preferences {
    if lost && known && !prefs.onboarded {
        prefs.onboarded = true;
        let _ = save(path, prefs);
    }
    prefs
}

/// Preserve onboarding status using an explicit profile instance.
pub fn finish_start_with(
    profile: &crate::profile::Profile,
    path: &Path,
    mut prefs: Preferences,
    lost: bool,
    known: bool,
) -> Preferences {
    if lost && known && !prefs.onboarded {
        prefs.onboarded = true;
        if let Ok(bytes) = serde_json::to_vec_pretty(&prefs) {
            let _ = profile.write(path, &bytes);
        }
    }
    prefs
}

#[cfg(test)]
/// Ask before moving a damaged preferences file.
pub fn start(
    path: &Path,
    known: bool,
    mut confirm: impl FnMut(&crate::profile::Recovery, &Path) -> bool,
) -> io::Result<(Preferences, bool)> {
    let (prefs, damaged) = inspect(path)?;
    if damaged {
        let root = path
            .parent()
            .ok_or_else(|| io::Error::other("Missing profile directory"))?;
        crate::profile::active()?.quarantine_damaged(
            root,
            &[path.to_path_buf()],
            &mut confirm,
        )?;
    }
    Ok((finish_start(path, prefs, damaged, known), damaged))
}

fn legacy_with(profile: &crate::profile::Profile, path: &Path) -> Preferences {
    if let Some(legacy) = legacy_path(path) {
        if let Ok(bytes) = crate::storage::read(&legacy, 1024 * 1024) {
            if let Ok(value) = serde_json::from_slice::<serde_json::Value>(&bytes) {
                let prefs = Preferences {
                    sidebar_mode: field(&value, "sidebar_mode", SidebarMode::Overlay),
                    ..Preferences::default()
                };
                if let Ok(bytes) = serde_json::to_vec_pretty(&prefs) {
                    let _ = profile.write(path, &bytes);
                }
                return prefs;
            }
        }
    }
    Preferences::default()
}

/// Saves preferences, replacing any existing preferences file.
///
/// Publishes the completed file in one rename, preserving the old file on
/// failure.
pub fn save(path: &Path, prefs: Preferences) -> io::Result<()> {
    let bytes = serde_json::to_vec_pretty(&prefs).map_err(io::Error::other)?;
    crate::profile::write(path, &bytes)
}

/// Returns the per-user preferences file location.
///
/// Windows: `%LOCALAPPDATA%/floe/preferences.json`.
/// macOS: `~/Library/Application Support/floe/preferences.json`.
/// Other platforms have no per-user location yet and return `None`.
/// Returns `None` if the required environment variable is unset.
#[cfg(target_os = "windows")]
pub fn path() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|base| join(base, &["floe", FILE_NAME]))
}

/// Returns the per-user preferences file location.
///
/// Windows: `%LOCALAPPDATA%/floe/preferences.json`.
/// macOS: `~/Library/Application Support/floe/preferences.json`.
/// Other platforms have no per-user location yet and return `None`.
/// Returns `None` if the required environment variable is unset.
#[cfg(target_os = "macos")]
pub fn path() -> Option<PathBuf> {
    // Changing HOME also changes the login Keychain resolved by macOS.
    // Debug integration tests isolate app files without redirecting Keychain.
    #[cfg(debug_assertions)]
    if let Some(root) = std::env::var_os("FLOE_TEST_PROFILE_DIR") {
        return Some(PathBuf::from(root).join(FILE_NAME));
    }
    std::env::var_os("HOME")
        .map(|base| join(base, &["Library", "Application Support", "floe", FILE_NAME]))
}

/// Returns the per-user preferences file location.
///
/// Windows: `%LOCALAPPDATA%/floe/preferences.json`.
/// macOS: `~/Library/Application Support/floe/preferences.json`.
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
                "floe-preferences-test-{}-{}",
                std::process::id(),
                n
            ));
            fs::create_dir_all(&dir).unwrap();
            TestDir(dir)
        }

        fn file(&self) -> PathBuf {
            self.0.join("floe").join(FILE_NAME)
        }

        fn legacy_file(&self) -> PathBuf {
            self.0.join("Drift").join(FILE_NAME)
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn clarity_defaults_and_clamps() {
        for (raw, expected) in [
            ("{}", 50),
            (r#"{"clarity":null}"#, 50),
            (r#"{"clarity":-2}"#, 0),
            (r#"{"clarity":110}"#, 100),
        ] {
            let value = serde_json::from_str(raw).unwrap();
            assert_eq!(preferences_from_value(&value).clarity, expected);
        }
    }

    #[test]
    fn roundtrip_preserves_all_fields() {
        let dir = TestDir::new();
        let file = dir.file();
        let prefs = Preferences {
            version: 1,
            onboarded: true,
            heard_from: Some(HeardFrom::Reddit),
            theme: Theme::Asagi,
            scene: Scene::Alpine,
            tab_icon: TabIcon::None,
            appearance: Appearance::Dark,
            tab_position: TabPosition::Top,
            glass: false,
            clarity: 83,
            sidebar_mode: SidebarMode::Push,
            font: Font::Pencil,
            search: Search::Duckduckgo,
            widgets: Widgets::default(),
        };
        save(&file, prefs).unwrap();
        assert_eq!(load_current(&file), prefs);
    }

    #[test]
    fn widget_layout_starts_empty_and_survives_moves_and_removal() {
        let dir = TestDir::new();
        let file = dir.file();
        let mut prefs = load_current(&file);
        assert_eq!(prefs.widgets.canvas, None);
        for position in [Some([0, 0]), Some([913, 720]), None] {
            prefs.widgets.canvas = position;
            save(&file, prefs).unwrap();
            assert_eq!(load_current(&file).widgets.canvas, position);
        }
    }

    #[test]
    fn each_ink_has_its_own_onboarding_kanji() {
        use Theme::*;
        let inks: serde_json::Value =
            serde_json::from_str(include_str!("desktop/tokens.json")).unwrap();
        for (theme, name) in [
            (Gunjo, "群青"),
            (Asagi, "浅葱"),
            (Rokusho, "緑青"),
            (Bengara, "弁柄"),
            (Shikon, "紫根"),
            (Sumi, "墨"),
        ] {
            let key = serde_json::to_value(theme).unwrap();
            assert_eq!(inks[key.as_str().unwrap()]["kanji"], name);
        }
    }

    #[test]
    fn missing_file_returns_defaults() {
        let dir = TestDir::new();
        let prefs = load_current(&dir.file());
        assert_eq!(prefs, Preferences::default());
        assert!(!prefs.onboarded);
    }

    #[test]
    fn one_bad_field_does_not_reset_the_rest() {
        let dir = TestDir::new();
        let file = dir.file();
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        crate::profile::write(
            &file,
            br#"{
                "version": 1,
                "onboarded": true,
                "heard_from": "reddit",
                "theme": "not_a_theme",
                "tab_position": "top",
                "glass": false,
                "sidebar_mode": "push"
            }"#,
        )
        .unwrap();
        let prefs = load_current(&file);
        assert_eq!(prefs.theme, Theme::Gunjo, "bad theme falls back to default");
        assert!(prefs.onboarded, "onboarded preserved");
        assert_eq!(
            prefs.heard_from,
            Some(HeardFrom::Reddit),
            "heard_from preserved"
        );
        assert_eq!(
            prefs.tab_position,
            TabPosition::Top,
            "tab_position preserved"
        );
        assert!(!prefs.glass, "glass preserved");
        // Written before these two choices existed.
        assert_eq!(prefs.search, Search::Google);
        assert_eq!(prefs.font, Font::Plain);
        assert_eq!(prefs.scene, Scene::Sakura);
        assert_eq!(prefs.tab_icon, TabIcon::Auto);
        assert_eq!(
            prefs.sidebar_mode,
            SidebarMode::Push,
            "sidebar_mode preserved"
        );
    }

    #[test]
    fn v0_2_file_keeps_sidebar_mode_and_shows_setup() {
        let dir = TestDir::new();
        let file = dir.file();
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        crate::profile::write(&file, br#"{"sidebar_mode": "push"}"#).unwrap();
        let prefs = load_current(&file);
        assert!(!prefs.onboarded, "v0.2 file means setup not yet done");
        assert_eq!(prefs.sidebar_mode, SidebarMode::Push, "v0.2 mode kept");
        assert_eq!(prefs.theme, Theme::Gunjo);
        assert_eq!(prefs.tab_position, TabPosition::Side);
        assert!(prefs.glass);
        assert_eq!(prefs.heard_from, None);
    }

    #[test]
    fn pre_rename_drift_folder_is_read_once_and_left_alone() {
        let dir = TestDir::new();
        let legacy = dir.legacy_file();
        let current = dir.file();
        fs::create_dir_all(legacy.parent().unwrap()).unwrap();
        fs::write(&legacy, br#"{"sidebar_mode": "push"}"#).unwrap();

        // First load: reads from Drift, saves to floe.
        let prefs = load_current(&current);
        assert_eq!(prefs.sidebar_mode, SidebarMode::Push);
        assert!(!prefs.onboarded);

        // Current file now exists with the migrated value.
        assert!(current.exists());
        let saved = load_current(&current);
        assert_eq!(saved.sidebar_mode, SidebarMode::Push);

        // Legacy folder is untouched.
        assert!(legacy.exists());
        let legacy_bytes = crate::storage::read(&legacy, 1024 * 1024).unwrap();
        assert_eq!(legacy_bytes, br#"{"sidebar_mode": "push"}"#);
    }

    #[test]
    fn malformed_json_returns_defaults() {
        let dir = TestDir::new();
        let file = dir.file();
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        crate::profile::write(&file, b"this is not json {").unwrap();
        assert_eq!(load_current(&file), Preferences::default());
    }

    #[test]
    fn a_damaged_file_asks_before_quarantining_so_setup_can_finish() {
        let dir = TestDir::new();
        let file = dir.file();
        let chosen = Preferences {
            onboarded: true,
            ..Preferences::default()
        };
        // Cut short, and readable but not JSON.
        for step in 0..2 {
            save(&file, chosen).unwrap();
            if step == 0 {
                let mut bytes = fs::read(&file).unwrap();
                bytes.pop();
                fs::write(&file, bytes).unwrap();
            } else {
                crate::profile::write(&file, b"this is not json {").unwrap();
            }
            let broken = fs::read(&file).unwrap();
            // Without consent, nothing is moved and no quarantine directory exists.
            assert_eq!(load(&file), (Preferences::default(), true));
            let err = start(&file, false, |_, _| false).unwrap_err();
            assert_eq!(err.kind(), io::ErrorKind::Interrupted);
            assert_eq!(fs::read(&file).unwrap(), broken);
            assert_eq!(
                fs::read_dir(file.with_file_name("quarantine"))
                    .map(|d| d.count())
                    .unwrap_or(0),
                step
            );
            let mut dest = PathBuf::new();
            assert_eq!(
                start(&file, false, |_, folder| {
                    dest = folder.to_owned();
                    true
                })
                .unwrap(),
                (Preferences::default(), true)
            );
            assert_eq!(fs::read(dest.join(FILE_NAME)).unwrap(), broken);
            // The last page of the setup saves this.
            save(&file, chosen).unwrap();
            assert_eq!(load(&file), (chosen, false));
        }
    }

    #[test]
    fn losing_the_settings_does_not_repeat_the_setup() {
        let dir = TestDir::new();
        let file = dir.file();
        let damage = || {
            save(&file, Preferences::default()).unwrap();
            fs::write(&file, b"FLOE").unwrap();
        };
        damage();
        assert_eq!(
            start(&file, false, |_, _| true).unwrap(),
            (Preferences::default(), true)
        );
        damage();
        let known = Preferences {
            onboarded: true,
            ..Preferences::default()
        };
        assert_eq!(start(&file, true, |_, _| true).unwrap(), (known, true));
        // Nor does the next start, which has nothing left to report.
        assert_eq!(
            start(&file, true, |_, _| panic!("unexpected prompt")).unwrap(),
            (known, false)
        );
        // A new profile without a file still gets the setup.
        fs::remove_file(&file).unwrap();
        assert_eq!(
            start(&file, true, |_, _| panic!("unexpected prompt")).unwrap(),
            (Preferences::default(), false)
        );
        // Preflight loss carried forward also keeps a known user out of setup.
        assert_eq!(
            finish_start(&file, Preferences::default(), true, true),
            known
        );
    }

    #[test]
    fn a_file_that_cannot_be_reached_is_left_in_place() {
        let dir = TestDir::new();
        let file = dir.file();
        fs::create_dir_all(&file).unwrap();
        assert_eq!(load(&file), (Preferences::default(), false));
        assert!(file.is_dir());
        assert!(!file.with_file_name("quarantine").exists());
    }

    #[test]
    fn save_replaces_existing_file() {
        let dir = TestDir::new();
        let file = dir.file();
        let prefs1 = Preferences::default();
        let prefs2 = Preferences {
            onboarded: true,
            theme: Theme::Sumi,
            ..Preferences::default()
        };
        save(&file, prefs1).unwrap();
        save(&file, prefs2).unwrap();
        assert_eq!(load_current(&file), prefs2);
        // No temporary file is left behind.
        let mut tmp = file.as_os_str().to_os_string();
        tmp.push(".tmp");
        assert!(!PathBuf::from(tmp).exists());
    }

    #[test]
    fn save_creates_missing_parent_directories() {
        let dir = TestDir::new();
        let file = dir.0.join("nested").join("deeper").join(FILE_NAME);
        save(&file, Preferences::default()).unwrap();
        assert_eq!(load_current(&file), Preferences::default());
    }

    #[test]
    fn enums_serialize_lowercase() {
        assert_eq!(serde_json::to_string(&Theme::Gunjo).unwrap(), "\"gunjo\"");
        assert_eq!(serde_json::to_string(&Theme::Asagi).unwrap(), "\"asagi\"");
        assert_eq!(
            serde_json::to_string(&Theme::Rokusho).unwrap(),
            "\"rokusho\""
        );
        assert_eq!(
            serde_json::to_string(&Theme::Bengara).unwrap(),
            "\"bengara\""
        );
        assert_eq!(serde_json::to_string(&Theme::Shikon).unwrap(), "\"shikon\"");
        assert_eq!(serde_json::to_string(&Theme::Sumi).unwrap(), "\"sumi\"");
        assert_eq!(
            serde_json::to_string(&TabPosition::Side).unwrap(),
            "\"side\""
        );
        assert_eq!(serde_json::to_string(&TabPosition::Top).unwrap(), "\"top\"");
        assert_eq!(
            serde_json::to_string(&SidebarMode::Overlay).unwrap(),
            "\"overlay\""
        );
        assert_eq!(
            serde_json::to_string(&SidebarMode::Push).unwrap(),
            "\"push\""
        );
        assert_eq!(
            serde_json::to_string(&HeardFrom::Friend).unwrap(),
            "\"friend\""
        );
        assert_eq!(serde_json::to_string(&HeardFrom::X).unwrap(), "\"x\"");
        assert_eq!(
            serde_json::to_string(&HeardFrom::Youtube).unwrap(),
            "\"youtube\""
        );
        assert_eq!(
            serde_json::to_string(&HeardFrom::Reddit).unwrap(),
            "\"reddit\""
        );
        assert_eq!(
            serde_json::to_string(&HeardFrom::Search).unwrap(),
            "\"search\""
        );
        assert_eq!(
            serde_json::to_string(&HeardFrom::Other).unwrap(),
            "\"other\""
        );
    }

    #[test]
    fn join_builds_per_user_path() {
        let p = join(
            OsString::from("/base"),
            &["Library", "Application Support", "floe", FILE_NAME],
        );
        assert_eq!(
            p,
            PathBuf::from("/base/Library/Application Support/floe/preferences.json")
        );
        let p = join(
            OsString::from("C:\\Users\\x\\AppData\\Local"),
            &["floe", FILE_NAME],
        );
        assert!(p.ends_with(Path::new("floe").join(FILE_NAME)));
    }

    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    #[test]
    fn no_per_user_path_on_unsupported_platforms() {
        assert_eq!(path(), None);
    }
}
