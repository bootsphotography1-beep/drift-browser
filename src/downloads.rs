//! What was downloaded, where it went and how far it got. Native code moves the
//! bytes and reports here. Nothing in this module touches a web view.
use serde::{Deserialize, Serialize};
#[cfg(test)]
use std::fs;
use std::path::{Component, Path, PathBuf};

/// How many entries the history keeps. Running downloads never fall off.
const KEEP: usize = 50;
/// Upper bound on persisted download history read from disk.
const MAX_HISTORY_BYTES: u64 = 1024 * 1024;
/// File systems stop at 255 bytes. Leave room for a number and `.crdownload`.
const LONGEST: usize = 200;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    InProgress,
    Completed,
    Failed,
    Canceled,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Download {
    pub id: u64,
    pub name: String,
    pub path: PathBuf,
    pub state: State,
    pub received: u64,
    /// Not every server says how long a file is.
    pub total: Option<u64>,
}

/// Newest first.
#[derive(Debug, Default)]
pub struct Downloads {
    items: Vec<Download>,
}

impl Downloads {
    pub fn items(&self) -> &[Download] {
        &self.items
    }

    pub fn get(&self, id: u64) -> Option<&Download> {
        self.items.iter().find(|d| d.id == id)
    }

    /// Choose a free path in `folder` and add the download to the list.
    pub fn start(&mut self, folder: &Path, suggested: &str, total: Option<u64>) -> &Download {
        let path = free_path(folder, &safe_name(suggested), |path| {
            // The file may not exist until its download has finished.
            let running = |d: &&Download| d.state == State::InProgress;
            (self.items.iter().filter(running)).any(|d| same(&d.path, path))
                || path.symlink_metadata().is_ok()
        });
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let id = self.items.iter().map(|d| d.id).max().unwrap_or(0) + 1;
        let new = Download {
            id,
            name: name.into_owned(),
            path,
            state: State::InProgress,
            received: 0,
            total,
        };
        self.items.insert(0, new);
        self.trim();
        &self.items[0]
    }

    /// Returns whether anything changed. Late news of a finished one is ignored.
    pub fn progress(&mut self, id: u64, received: u64, total: Option<u64>) -> bool {
        let Some(d) = self.running(id) else {
            return false;
        };
        // A length that turned out too short is no length.
        let total = total.or(d.total).filter(|total| *total >= received);
        let changed = (d.received, d.total) != (received, total);
        (d.received, d.total) = (received, total);
        changed
    }

    /// Completed, failed and canceled are final. The first one counts.
    pub fn finish(&mut self, id: u64, state: State, size: Option<u64>) -> bool {
        let Some(d) = self.running(id).filter(|_| state != State::InProgress) else {
            return false;
        };
        d.state = state;
        if state == State::Completed {
            d.received = size.unwrap_or(d.received);
            d.total = Some(d.received);
        }
        true
    }

    /// Forget everything that is not running. The files stay.
    pub fn clear(&mut self) {
        self.items.retain(|d| d.state == State::InProgress);
    }

    fn running(&mut self, id: u64) -> Option<&mut Download> {
        (self.items.iter_mut()).find(|d| d.id == id && d.state == State::InProgress)
    }

    fn trim(&mut self) {
        let mut room = KEEP;
        self.items.retain(|d| {
            let keep = room > 0 || d.state == State::InProgress;
            room = room.saturating_sub(1);
            keep
        });
    }

    /// The saved history. What was still running when floe went away has failed.
    pub fn from_json(bytes: &[u8]) -> Option<Self> {
        if bytes.len() as u64 > MAX_HISTORY_BYTES {
            return None;
        }
        let mut items: Vec<Download> = serde_json::from_slice(bytes).ok()?;
        let mut seen = std::collections::HashSet::new();
        items.retain(|d| {
            seen.insert(d.id)
                && d.id > 0
                && d.id < 1 << 53
                && d.path.is_absolute()
                && !d
                    .path
                    .components()
                    .any(|c| matches!(c, Component::ParentDir))
                && d.path.file_name().is_some_and(|n| !n.is_empty())
        });
        for d in &mut items {
            d.name = safe_name(&d.path.file_name().unwrap_or_default().to_string_lossy());
            if d.state == State::InProgress {
                d.state = State::Failed;
            }
            if d.state == State::Completed {
                d.total = Some(d.received);
            } else if d.total.is_some_and(|t| t < d.received) {
                d.total = None;
            }
        }
        let mut list = Self { items };
        list.trim();
        Some(list)
    }

    pub fn to_json(&self) -> serde_json::Result<Vec<u8>> {
        serde_json::to_vec(&self.items)
    }

    pub fn load(file: &Path) -> Self {
        crate::profile::read(file, MAX_HISTORY_BYTES)
            .ok()
            .and_then(|bytes| Self::from_json(&bytes))
            .unwrap_or_default()
    }
}

/// Both systems ignore case in file names by default.
fn same(a: &Path, b: &Path) -> bool {
    a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
}

/// Characters that reorder or hide parts of a name (e.g. turning `fdp.exe` into `exe.pdf`).
fn deceptive(c: char) -> bool {
    matches!(
        c,
        '\u{00ad}'
            | '\u{061c}'
            | '\u{200b}'
            | '\u{200e}'
            | '\u{200f}'
            | '\u{2028}'
            | '\u{2029}'
            | '\u{202a}'..='\u{202e}'
            | '\u{2060}'
            | '\u{2066}'..='\u{2069}'
            | '\u{feff}'
    )
}

/// A site suggests this name, so it may only ever name a plain visible file.
pub fn safe_name(suggested: &str) -> String {
    let last = suggested.rsplit(['/', '\\']).next().unwrap_or_default();
    let clean: String = last
        .chars()
        .filter(|c| !c.is_control() && !deceptive(*c))
        .map(|c| if r#"<>:"|?*"#.contains(c) { '_' } else { c })
        .collect();
    // A leading dot hides a file, and Windows drops dots and spaces at the end.
    let name = clean
        .trim_start_matches(|c: char| c == '.' || c.is_whitespace())
        .trim_end_matches(|c: char| c == '.' || c.is_whitespace());
    if name.is_empty() {
        return "download".into();
    }
    let device = name.split('.').next().unwrap_or_default().trim_end();
    let numbered = |prefix: &str| {
        let Some(_) = device.get(..3).filter(|p| p.eq_ignore_ascii_case(prefix)) else {
            return false;
        };
        matches!(
            &device[3..],
            "1" | "2"
                | "3"
                | "4"
                | "5"
                | "6"
                | "7"
                | "8"
                | "9"
                | "\u{00b9}"
                | "\u{00b2}"
                | "\u{00b3}"
        )
    };
    let reserved = ["con", "prn", "aux", "nul", "conin$", "conout$"]
        .iter()
        .any(|r| device.eq_ignore_ascii_case(r))
        || numbered("com")
        || numbered("lpt");
    let name = if reserved {
        format!("_{name}")
    } else {
        name.to_owned()
    };
    let (stem, ext) = split(&name);
    let mut end = stem.len().min(LONGEST.saturating_sub(ext.len()));
    while !stem.is_char_boundary(end) {
        end -= 1;
    }
    let truncated = if ext.is_empty() {
        stem[..end].trim_end_matches(|c: char| c == '.' || c.is_whitespace())
    } else {
        &stem[..end]
    };
    if truncated.is_empty() && ext.is_empty() {
        "download".into()
    } else {
        format!("{truncated}{ext}")
    }
}

/// The name and its extension with the dot. `.tar.gz` counts as one.
fn split(name: &str) -> (&str, &str) {
    let Some(mut at) = name.rfind('.').filter(|at| *at > 0) else {
        return (name, "");
    };
    if name.len() - at > 16 {
        return (name, "");
    }
    if let Some(tar) = name[..at].len().checked_sub(4).filter(|at| *at > 0) {
        if name.is_char_boundary(tar) && name[tar..at].eq_ignore_ascii_case(".tar") {
            at = tar;
        }
    }
    name.split_at(at)
}

/// `file.pdf`, or `file (1).pdf` when that is taken. WebView2 suggests numbered
/// names itself, so a taken `file (1).pdf` becomes `file (2).pdf`.
fn free_path(folder: &Path, name: &str, taken: impl Fn(&Path) -> bool) -> PathBuf {
    let first = folder.join(name);
    if !taken(&first) {
        return first;
    }
    let (mut stem, ext) = split(name);
    let mut n: u64 = 1;
    if let Some((base, number)) = stem.strip_suffix(')').and_then(|s| s.rsplit_once(" (")) {
        let number = number.parse().ok().filter(|n| *n < 10_000);
        if let Some(number) = number.filter(|_: &u64| taken(&folder.join(format!("{base}{ext}")))) {
            (stem, n) = (base, number + 1);
        }
    }
    loop {
        let path = folder.join(format!("{stem} ({n}){ext}"));
        if !taken(&path) {
            return path;
        }
        n += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Folder(PathBuf);
    impl Folder {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!("floe-dl-{}", uuid::Uuid::new_v4()));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
        fn with(self, files: &[&str]) -> Self {
            for name in files {
                fs::write(self.0.join(name), "x").unwrap();
            }
            self
        }
    }
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_name_stays_in_the_folder() {
        for (from, to) in [
            ("report.pdf", "report.pdf"),
            ("Résumé 履歴書.pdf", "Résumé 履歴書.pdf"),
            ("../../.ssh/authorized_keys", "authorized_keys"),
            (r"..\..\Startup\run.bat", "run.bat"),
            ("C:evil.txt", "C_evil.txt"),
            ("notes.txt:stream", "notes.txt_stream"),
            ("a\u{0}b\n.txt", "ab.txt"),
            ("invoice\u{202e}fdp.exe", "invoicefdp.exe"),
            (".bashrc", "bashrc"),
            ("setup.exe. . ", "setup.exe"),
            ("CON", "_CON"),
            ("nul.txt", "_nul.txt"),
            ("com1.log", "_com1.log"),
            ("com10.log", "com10.log"),
            ("común.txt", "común.txt"),
            ("..", "download"),
            ("", "download"),
            ("folder/", "download"),
        ] {
            assert_eq!(safe_name(from), to, "{from:?}");
        }
    }

    #[test]
    fn a_long_name_keeps_its_extension() {
        let name = safe_name(&format!("{}.tar.gz", "雪".repeat(200)));
        assert!(name.len() <= LONGEST && name.ends_with("雪.tar.gz"));
        assert!(safe_name(&"a".repeat(900)).len() <= LONGEST);
    }

    #[test]
    fn a_taken_name_gets_a_number() {
        let dir = Folder::new().with(&["file.pdf", "file (1).pdf", "a.tar.gz", "plain"]);
        let mut list = Downloads::default();
        for (from, to) in [
            ("new.pdf", "new.pdf"),
            ("file.pdf", "file (2).pdf"),
            // The one above is running and has no file yet.
            ("file.pdf", "file (3).pdf"),
            ("file (1).pdf", "file (4).pdf"),
            ("a.tar.gz", "a (1).tar.gz"),
            ("plain", "plain (1)"),
            ("NEW.pdf", "NEW (1).pdf"),
        ] {
            let d = list.start(&dir.0, from, None);
            assert_eq!(d.name, to);
            assert_eq!(d.path, dir.0.join(to));
        }
    }

    #[test]
    fn a_download_ends_once() {
        let dir = Folder::new();
        let mut list = Downloads::default();
        let id = list.start(&dir.0, "a.zip", Some(100)).id;
        assert_eq!(list.get(id).unwrap().state, State::InProgress);
        assert!(list.progress(id, 40, Some(100)));
        assert!(!list.progress(id, 40, None), "nothing new");
        assert!(!list.finish(id, State::InProgress, None));
        assert!(list.finish(id, State::Canceled, None));
        assert!(!list.finish(id, State::Completed, Some(100)));
        assert!(!list.progress(id, 90, None));
        let d = list.get(id).unwrap();
        assert_eq!((d.state, d.received), (State::Canceled, 40));

        let id = list.start(&dir.0, "b.zip", None).id;
        assert!(list.finish(id, State::Completed, Some(7)));
        let d = list.get(id).unwrap();
        assert_eq!((d.received, d.total), (7, Some(7)));
        assert!(!list.finish(99, State::Failed, None));
    }

    #[test]
    fn a_wrong_length_is_dropped() {
        let dir = Folder::new();
        let mut list = Downloads::default();
        let id = list.start(&dir.0, "a.zip", Some(10)).id;
        list.progress(id, 25, None);
        assert_eq!(list.get(id).unwrap().total, None);
    }

    #[test]
    fn clearing_keeps_what_runs() {
        let dir = Folder::new();
        let mut list = Downloads::default();
        let ids = ["a", "b", "c", "d"].map(|name| list.start(&dir.0, name, None).id);
        list.finish(ids[0], State::Completed, None);
        list.finish(ids[1], State::Failed, None);
        list.finish(ids[2], State::Canceled, None);
        list.clear();
        assert_eq!(list.items().len(), 1);
        assert_eq!(list.items()[0].id, ids[3]);
    }

    #[test]
    fn history_survives_a_restart() {
        let dir = Folder::new();
        let mut list = Downloads::default();
        let done = list.start(&dir.0, "done.pdf", Some(9)).id;
        list.finish(done, State::Completed, Some(9));
        let cut = list.start(&dir.0, "cut.pdf", Some(9)).id;
        let file = dir.0.join("downloads.json");
        crate::profile::write(&file, &list.to_json().unwrap()).unwrap();

        let mut back = Downloads::load(&file);
        assert_eq!(back.get(done), list.get(done));
        assert_eq!(back.get(cut).unwrap().state, State::Failed);
        assert!(back.start(&dir.0, "next.pdf", None).id > cut);

        fs::write(&file, "not json").unwrap();
        assert!(Downloads::load(&file).items().is_empty());
        assert!(Downloads::load(&dir.0.join("absent")).items().is_empty());
        let relative =
            br#"[{"id":1,"name":"a","path":"a","state":"completed","received":1,"total":1}]"#;
        assert!(Downloads::from_json(relative).unwrap().items().is_empty());
    }

    #[test]
    fn history_is_short_but_never_drops_a_running_one() {
        let dir = Folder::new();
        let mut list = Downloads::default();
        let first = list.start(&dir.0, "first", None).id;
        for n in 0..KEEP + 20 {
            let id = list.start(&dir.0, &format!("{n}"), None).id;
            list.finish(id, State::Completed, None);
        }
        assert_eq!(list.items().len(), KEEP + 1);
        assert_eq!(list.get(first).unwrap().state, State::InProgress);
    }

    #[test]
    fn deceptive_invisible_and_windows_device_names_are_neutralized() {
        for (from, to) in [
            ("report\u{200b}.exe", "report.exe"),
            ("\u{061c}notes.txt", "notes.txt"),
            ("\u{feff}plan.pdf", "plan.pdf"),
            ("soft\u{00ad}hyphen.txt", "softhyphen.txt"),
            ("line\u{2028}break\u{2029}.txt", "linebreak.txt"),
            ("word\u{2060}joiner.txt", "wordjoiner.txt"),
            ("CONIN$", "_CONIN$"),
            ("conout$.log", "_conout$.log"),
            ("COM\u{00b9}.txt", "_COM\u{00b9}.txt"),
            ("lpt\u{00b2}", "_lpt\u{00b2}"),
            ("LPT\u{00b3}.bin", "_LPT\u{00b3}.bin"),
        ] {
            assert_eq!(safe_name(from), to, "{from:?}");
        }
        let trailing = format!("{} .", "a".repeat(LONGEST - 1));
        assert_eq!(safe_name(&trailing), "a".repeat(LONGEST - 1));
    }

    #[test]
    fn tampered_history_metadata_is_rejected_or_sanitized() {
        let dir = Folder::new();
        let good_path = dir.0.join("ok.pdf").to_string_lossy().into_owned();
        let traversal = dir
            .0
            .join("..")
            .join("escape.pdf")
            .to_string_lossy()
            .into_owned();
        let payload = serde_json::json!([
            { "id": 0, "name": "zero.pdf", "path": good_path, "state": "completed", "received": 1, "total": 1 },
            { "id": 1, "name": "esc.pdf", "path": traversal, "state": "completed", "received": 1, "total": 1 },
            { "id": 2, "name": "../../evil\u{202e}fdp.exe", "path": good_path, "state": "completed", "received": 42, "total": 10 },
            { "id": 3, "name": "bad.bin", "path": good_path, "state": "failed", "received": 50, "total": 10 }
        ]);
        let back = Downloads::from_json(&serde_json::to_vec(&payload).unwrap()).unwrap();
        assert_eq!(back.items().len(), 2);
        let done = back.get(2).unwrap();
        assert_eq!(done.name, "ok.pdf");
        assert_eq!((done.received, done.total), (42, Some(42)));
        let failed = back.get(3).unwrap();
        assert_eq!((failed.received, failed.total), (50, None));

        let huge = vec![b' '; MAX_HISTORY_BYTES as usize + 1];
        assert!(Downloads::from_json(&huge).is_none());

        let file = dir.0.join("downloads.json");
        fs::write(&file, huge).unwrap();
        assert!(Downloads::load(&file).items().is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn history_load_refuses_symlinks() {
        let dir = Folder::new();
        let target = dir.0.join("real.json");
        let mut list = Downloads::default();
        let id = list.start(&dir.0, "a.pdf", Some(5)).id;
        list.finish(id, State::Completed, Some(5));
        fs::write(&target, list.to_json().unwrap()).unwrap();
        let link = dir.0.join("downloads.json");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        assert!(Downloads::load(&link).items().is_empty());
    }
}
