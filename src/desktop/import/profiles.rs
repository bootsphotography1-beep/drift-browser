//! Discovery exposes labels and capabilities, never paths, to the webview.
use super::{
    is_link, open_regular_file, read_bounded, Link, Result, MAX_DEPTH, MAX_JSON_BYTES, MAX_LINKS,
    MAX_PLIST_BYTES, MAX_SQLITE_BYTES, MAX_SQLITE_WAL_BYTES,
};
use rusqlite::{Connection, OpenFlags};
use serde::Serialize;
use serde_json::Value;
use std::{
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, Copy)]
enum Format {
    Chromium,
    ArcSidebar,
    Firefox,
    Safari,
}

#[derive(Clone, Debug, Serialize)]
pub(in crate::desktop) struct Profile {
    pub label: String,
    pub bookmarks: bool,
    pub history: bool,
    bookmark_count: usize,
    history_count: usize,
    #[serde(skip)]
    format: Format,
    #[serde(skip)]
    root: PathBuf,
}

fn present(path: &Path) -> bool {
    match fs::symlink_metadata(path) {
        Ok(meta) => !is_link(&meta) && (meta.is_file() || meta.is_dir()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => false,
        // A protected Safari file should remain selectable so we can explain access.
        Err(_) => true,
    }
}

fn regular_file(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|meta| !is_link(&meta) && meta.is_file())
}

fn directories(base: &Path) -> Vec<PathBuf> {
    if !safe_directory(base) {
        return Vec::new();
    }
    let mut dirs: Vec<_> = fs::read_dir(base)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| {
            entry.file_type().is_ok_and(|t| t.is_dir())
                && fs::symlink_metadata(entry.path()).is_ok_and(|m| !is_link(&m) && m.is_dir())
        })
        .map(|entry| entry.path())
        .collect();
    dirs.sort();
    dirs
}

fn safe_directory(path: &Path) -> bool {
    path.ancestors()
        .filter(|p| !p.as_os_str().is_empty())
        .all(|p| fs::symlink_metadata(p).is_ok_and(|m| m.is_dir() && !is_link(&m)))
}

fn json(path: &Path) -> Option<Value> {
    serde_json::from_slice(&read_bounded(path, MAX_JSON_BYTES).ok()?).ok()
}

fn display_name(name: &str) -> Option<String> {
    let name = name.trim();
    (!name.is_empty() && !name.chars().any(char::is_control))
        .then(|| name.chars().take(80).collect())
}

fn chromium(out: &mut Vec<Profile>, name: &str, base: PathBuf) {
    if name == "Arc" && base.parent().is_some_and(safe_directory) {
        let file = base.with_file_name("StorableSidebar.json");
        if regular_file(&file) {
            out.push(Profile::probe(
                "Arc · Saved sidebar".into(),
                file,
                Format::ArcSidebar,
            ));
        }
    }
    if !safe_directory(&base) {
        return;
    }
    let state = json(&base.join("Local State")).unwrap_or_default();
    let cache = &state["profile"]["info_cache"];
    // Opera stores older profiles directly in the browser directory.
    for root in std::iter::once(base.clone()).chain(directories(&base)) {
        let folder = root.file_name().unwrap().to_string_lossy();
        let info = &cache[folder.as_ref()];
        if matches!(folder.as_ref(), "Guest Profile" | "System Profile") {
            continue;
        }
        if root != base
            && folder != "Default"
            && !folder.starts_with("Profile ")
            && !info.is_object()
            && !regular_file(&root.join("Preferences"))
        {
            continue;
        }
        if !present(&root.join("Bookmarks")) && !present(&root.join("History")) {
            continue;
        }
        let profile = info["name"]
            .as_str()
            .and_then(display_name)
            .or_else(|| {
                json(&root.join("Preferences"))?["profile"]["name"]
                    .as_str()
                    .and_then(display_name)
            })
            .unwrap_or_else(|| {
                if root == base {
                    "Default".into()
                } else {
                    folder.to_string()
                }
            });
        let mut label = format!("{name} · {profile}");
        if out.iter().any(|p| p.label == label) {
            label.push_str(&format!(" ({folder})"));
        }
        out.push(Profile::probe(label, root, Format::Chromium));
    }
}

fn gecko(out: &mut Vec<Profile>, name: &str, base: PathBuf) {
    if !safe_directory(&base) {
        return;
    }
    // Match metadata to enumerated directories. Never open a path from the INI.
    let ini =
        super::read_bounded_to_string(&base.join("profiles.ini"), 1024 * 1024).unwrap_or_default();
    let mut names = std::collections::HashMap::new();
    for section in ini.split('[').filter(|s| s.starts_with("Profile")) {
        let field = |key: &str| {
            section.lines().find_map(|line| {
                let (k, v) = line.split_once('=')?;
                (k.trim() == key).then(|| v.trim())
            })
        };
        if let (Some(path), Some(label)) = (field("Path"), field("Name").and_then(display_name)) {
            names.insert(path.replace('\\', "/"), label);
        }
    }
    for root in directories(&base.join("Profiles"))
        .into_iter()
        .chain(directories(&base))
    {
        let relative = root
            .strip_prefix(&base)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        let label = names.get(&relative);
        if root.parent() == Some(&base) && label.is_none() {
            continue;
        }
        if present(&root.join("places.sqlite")) {
            let folder = root.file_name().unwrap().to_string_lossy();
            let profile = label.map_or(folder.as_ref(), String::as_str);
            out.push(Profile::probe(
                format!("{name} · {profile}"),
                root,
                Format::Firefox,
            ));
        }
    }
}

fn scan(data: &Path, roaming: &Path, mac: bool) -> Vec<Profile> {
    let mut out = Vec::new();
    let support = if mac {
        data.join("Application Support")
    } else {
        data.to_owned()
    };
    for (name, dir) in [
        ("Chrome", "Google/Chrome"),
        ("Chrome Beta", "Google/Chrome Beta"),
        (
            "Chrome Canary",
            if mac {
                "Google/Chrome Canary"
            } else {
                "Google/Chrome SxS"
            },
        ),
        ("Chromium", "Chromium"),
        ("Brave", "BraveSoftware/Brave-Browser"),
        (
            "Edge",
            if mac {
                "Microsoft Edge"
            } else {
                "Microsoft/Edge"
            },
        ),
        ("Arc", "Arc"),
        ("Vivaldi", "Vivaldi"),
        ("Orion", "Orion"),
        ("Dia", "Dia"),
    ] {
        let base = support.join(dir);
        if mac && name != "Arc" {
            chromium(&mut out, name, base.clone());
        }
        if !mac || matches!(name, "Arc" | "Dia" | "Orion") {
            chromium(&mut out, name, base.join("User Data"));
        }
    }
    if mac {
        for (name, dir) in [
            ("Opera", "com.operasoftware.Opera"),
            ("Opera GX", "com.operasoftware.OperaGX"),
        ] {
            chromium(&mut out, name, support.join(dir));
        }
        gecko(&mut out, "Firefox", support.join("Firefox"));
        gecko(&mut out, "Zen", support.join("zen"));
    } else {
        for (name, dir) in [("Opera", "Opera Stable"), ("Opera GX", "Opera GX Stable")] {
            chromium(&mut out, name, roaming.join("Opera Software").join(dir));
        }
        gecko(&mut out, "Firefox", roaming.join("Mozilla/Firefox"));
        gecko(&mut out, "Zen", roaming.join("zen"));
        for package in directories(&data.join("Packages")) {
            let name = package.file_name().unwrap().to_string_lossy();
            if name.starts_with("TheBrowserCompany.Arc_") {
                chromium(
                    &mut out,
                    "Arc",
                    package.join("LocalCache/Local/Arc/User Data"),
                );
            } else if name.starts_with("Mozilla.Firefox_") {
                gecko(
                    &mut out,
                    "Firefox",
                    package.join("LocalCache/Roaming/Mozilla/Firefox"),
                );
            }
        }
    }
    let root = if mac {
        data.join("Safari")
    } else {
        roaming.join("Apple Computer/Safari")
    };
    if (mac && present(&root))
        || (safe_directory(&root)
            && ["Bookmarks.plist", "History.db", "History.plist"]
                .iter()
                .any(|f| present(&root.join(f))))
    {
        out.push(Profile::probe("Safari".into(), root, Format::Safari));
    }
    out
}

pub(super) fn detect() -> Vec<Profile> {
    #[cfg(windows)]
    if let (Some(local), Some(roaming)) = (
        std::env::var_os("LOCALAPPDATA"),
        std::env::var_os("APPDATA"),
    ) {
        return scan(Path::new(&local), Path::new(&roaming), false);
    }
    #[cfg(target_os = "macos")]
    if let Some(home) = std::env::var_os("HOME") {
        let library = Path::new(&home).join("Library");
        return scan(&library, &library, true);
    }
    vec![]
}

fn copy_bounded(source: &Path, dest: &Path, max_bytes: u64) -> Result<()> {
    let src = open_regular_file(source, max_bytes)?;
    let mut opts = fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut dst = opts.open(dest)?;
    let copied = io::copy(&mut src.take(max_bytes.saturating_add(1)), &mut dst)?;
    if copied > max_bytes {
        return Err("Import file exceeds size limit".into());
    }
    Ok(())
}

// SQLite must never open the source, even in read-only mode (it can create
// shared memory beside a WAL). Rebuild the index in a private temporary dir
// using bounded copies that reject symlinks and Windows reparse points.
fn snapshot<T>(source: &Path, read: impl Fn(&Connection) -> Result<T>) -> Result<T> {
    let attempt = || {
        let mut builder = tempfile::Builder::new();
        builder.prefix("floe-import-");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            builder.permissions(fs::Permissions::from_mode(0o700));
        }
        let temp = builder.tempdir()?;
        let copy = temp.path().join("snapshot");
        let mut wal = source.as_os_str().to_owned();
        wal.push("-wal");
        let wal = PathBuf::from(wal);
        let stamp = || -> Result<_> {
            let metadata = fs::symlink_metadata(source)?;
            if is_link(&metadata) || !metadata.is_file() {
                return Err("Refusing to snapshot non-regular or linked file".into());
            }
            if metadata.len() > MAX_SQLITE_BYTES {
                return Err("SQLite source exceeds size limit".into());
            }
            let log = match fs::symlink_metadata(&wal) {
                Ok(m) => {
                    if is_link(&m) || !m.is_file() {
                        return Err("Refusing to snapshot non-regular or linked WAL".into());
                    }
                    if m.len() > MAX_SQLITE_WAL_BYTES {
                        return Err("SQLite WAL exceeds size limit".into());
                    }
                    Some((m.len(), m.modified()?))
                }
                Err(e) if e.kind() == io::ErrorKind::NotFound => None,
                Err(e) => return Err(e.into()),
            };
            Ok((metadata.len(), metadata.modified()?, log))
        };
        let before = stamp()?;
        copy_bounded(source, &copy, MAX_SQLITE_BYTES)?;
        if before.2.is_some() {
            copy_bounded(
                &wal,
                &temp.path().join("snapshot-wal"),
                MAX_SQLITE_WAL_BYTES,
            )?;
        }
        if stamp()? != before {
            return Err("The browser is writing. Retry the copy.".into());
        }
        let db = Connection::open_with_flags(copy, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        db.execute_batch(
            "PRAGMA trusted_schema=OFF; PRAGMA query_only=ON; PRAGMA temp_store=MEMORY;",
        )?;
        let result = read(&db);
        // Drop handle explicitly before temp directory cleanup (required on Windows).
        drop(db);
        result
    };
    for delay in [40, 120] {
        if let Ok(value) = attempt() {
            return Ok(value);
        }
        std::thread::sleep(std::time::Duration::from_millis(delay));
    }
    attempt()
}

fn query(db: &Connection, sql: &str) -> Result<Vec<Link>> {
    let mut stmt = db.prepare(sql)?;
    let mut rows = stmt.query([])?;
    let mut links = Vec::new();
    while let Some(row) = rows.next()? {
        if links.len() >= MAX_LINKS {
            break;
        }
        if let Ok(url) = row.get::<_, String>(0) {
            if let Some(link) = Link::new(&url, &row.get::<_, String>(1).unwrap_or_default()) {
                links.push(link);
            }
        }
    }
    Ok(links)
}

fn collect(node: &Value, links: &mut Vec<Link>, depth: usize) {
    if depth > MAX_DEPTH || links.len() >= MAX_LINKS {
        return;
    }
    if let Some(url) = node["url"].as_str() {
        links.extend(Link::new(url, node["name"].as_str().unwrap_or_default()));
    }
    if let Some(children) = node["children"].as_array() {
        for child in children {
            if links.len() >= MAX_LINKS {
                break;
            }
            collect(child, links, depth + 1);
        }
    }
}

fn arc_sidebar(node: &Value, links: &mut Vec<Link>, depth: usize) {
    if depth > MAX_DEPTH || links.len() >= MAX_LINKS {
        return;
    }
    match node {
        Value::Array(items) => {
            for item in items {
                if links.len() >= MAX_LINKS {
                    break;
                }
                arc_sidebar(item, links, depth + 1);
            }
        }
        Value::Object(fields) => {
            // Never import a transient tab's currentURL or an archived tab.
            if node["isArchived"] == true || node["isPinned"] == false {
                return;
            }
            let tab = &node["data"]["tab"];
            if let Some(url) = tab["savedURL"].as_str() {
                let title = node["title"]
                    .as_str()
                    .or_else(|| tab["savedTitle"].as_str());
                links.extend(Link::new(url, title.unwrap_or_default()));
            }
            for (key, child) in fields {
                if links.len() >= MAX_LINKS {
                    break;
                }
                if !key.to_ascii_lowercase().contains("archive") {
                    arc_sidebar(child, links, depth + 1);
                }
            }
        }
        _ => {}
    }
}

fn safari(node: &plist::Value, links: &mut Vec<Link>, depth: usize) {
    if depth > MAX_DEPTH || links.len() >= MAX_LINKS {
        return;
    }
    let Some(dict) = node.as_dictionary() else {
        return;
    };
    if dict.get("Title").and_then(plist::Value::as_string) == Some("com.apple.ReadingList") {
        return;
    }
    if let Some(url) = dict.get("URLString").and_then(plist::Value::as_string) {
        let title = dict
            .get("URIDictionary")
            .and_then(plist::Value::as_dictionary)
            .and_then(|d| d.get("title"))
            .and_then(plist::Value::as_string)
            .unwrap_or_default();
        links.extend(Link::new(url, title));
    }
    if let Some(children) = dict.get("Children").and_then(plist::Value::as_array) {
        for child in children {
            if links.len() >= MAX_LINKS {
                break;
            }
            safari(child, links, depth + 1);
        }
    }
}

const GECKO_BOOKMARKS: &str = "SELECT p.url,coalesce(b.title,p.title) FROM moz_bookmarks b
    JOIN moz_places p ON b.fk=p.id WHERE b.type=1 ORDER BY b.id";
const GECKO_HISTORY: &str =
    "SELECT url,title FROM moz_places WHERE last_visit_date>0 ORDER BY last_visit_date";

impl Profile {
    fn probe(label: String, root: PathBuf, format: Format) -> Self {
        let mut p = Self {
            label,
            root,
            format,
            bookmarks: false,
            history: false,
            bookmark_count: 0,
            history_count: 0,
        };
        // Both Gecko counts must describe the same committed snapshot. A missing
        // table should only disable its own data type.
        let (bookmarks, history) = if matches!(format, Format::Firefox) {
            if p.validate().is_err() {
                return p;
            }
            snapshot(&p.root.join("places.sqlite"), |db| {
                Ok((
                    query(db, GECKO_BOOKMARKS).ok().map(|v| v.len()),
                    query(db, GECKO_HISTORY).ok().map(|v| v.len()),
                ))
            })
            .unwrap_or_default()
        } else {
            (
                p.bookmarks().ok().map(|v| v.len()),
                p.history().ok().map(|v| v.len()),
            )
        };
        p.bookmarks = bookmarks.is_some();
        p.history = history.is_some();
        p.bookmark_count = bookmarks.unwrap_or_default();
        p.history_count = history.unwrap_or_default();
        p
    }

    fn validate(&self) -> Result<()> {
        let parent = if matches!(self.format, Format::ArcSidebar) {
            self.root.parent().unwrap()
        } else {
            &self.root
        };
        if !safe_directory(parent) {
            return Err("Invalid browser directory".into());
        }
        Ok(())
    }

    pub(super) fn bookmarks(&self) -> Result<Vec<Link>> {
        self.validate()?;
        let mut links = Vec::new();
        match self.format {
            Format::ArcSidebar => {
                let bytes = read_bounded(&self.root, MAX_JSON_BYTES)?;
                arc_sidebar(&serde_json::from_slice(&bytes)?, &mut links, 0);
            }
            Format::Chromium => {
                let bytes = read_bounded(&self.root.join("Bookmarks"), MAX_JSON_BYTES)?;
                let data: Value = serde_json::from_slice(&bytes)?;
                for node in data["roots"]
                    .as_object()
                    .ok_or("Missing bookmark roots")?
                    .values()
                {
                    collect(node, &mut links, 0);
                }
            }
            Format::Safari => {
                let bytes = read_bounded(&self.root.join("Bookmarks.plist"), MAX_PLIST_BYTES)?;
                let data: plist::Value = plist::from_bytes(&bytes)?;
                safari(&data, &mut links, 0);
            }
            Format::Firefox => {
                return snapshot(&self.root.join("places.sqlite"), |db| {
                    query(db, GECKO_BOOKMARKS)
                })
            }
        }
        Ok(links)
    }

    pub(super) fn history(&self) -> Result<Vec<Link>> {
        self.validate()?;
        let (file, sql) = match self.format {
            Format::ArcSidebar => return Err("Choose an Arc profile for history".into()),
            Format::Chromium => (
                "History",
                "SELECT url,title FROM urls WHERE last_visit_time>0 ORDER BY last_visit_time",
            ),
            Format::Firefox => ("places.sqlite", GECKO_HISTORY),
            Format::Safari if !present(&self.root.join("History.db")) => {
                let bytes = read_bounded(&self.root.join("History.plist"), MAX_PLIST_BYTES)?;
                let data: plist::Value = plist::from_bytes(&bytes)?;
                let items = data
                    .as_dictionary()
                    .and_then(|d| d.get("WebHistoryDates"))
                    .and_then(plist::Value::as_array)
                    .ok_or("Missing Safari history")?;
                return Ok(items
                    .iter()
                    .rev()
                    .filter_map(|item| {
                        let d = item.as_dictionary()?;
                        let title = d.get("title").and_then(plist::Value::as_string);
                        Link::new(d.get("")?.as_string()?, title.unwrap_or_default())
                    })
                    .take(MAX_LINKS)
                    .collect());
            }
            Format::Safari => (
                "History.db",
                "SELECT i.url,v.title FROM history_items i
                 JOIN history_visits v ON i.id=v.history_item
                 GROUP BY i.id ORDER BY max(v.visit_time)",
            ),
        };
        if !regular_file(&self.root.join(file)) {
            return Err("Missing history".into());
        }
        snapshot(&self.root.join(file), |db| query(db, sql))
    }
}

#[cfg(test)]
mod tests;
