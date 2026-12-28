//! Discovery exposes labels and capabilities, never paths, to the webview.
use super::{Link, Result};
use rusqlite::{Connection, OpenFlags};
use serde::Serialize;
use serde_json::Value;
use std::{
    fs, io,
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
pub(super) struct Profile {
    pub label: String,
    pub bookmarks: bool,
    pub history: bool,
    #[serde(skip)]
    format: Format,
    #[serde(skip)]
    root: PathBuf,
}

fn present(path: &Path) -> bool {
    // A protected Safari file should remain selectable so we can explain access.
    path.try_exists().unwrap_or(true)
}

fn directories(base: &Path) -> Vec<PathBuf> {
    let mut dirs: Vec<_> = fs::read_dir(base)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|t| t.is_dir()))
        .map(|entry| entry.path())
        .collect();
    dirs.sort();
    dirs
}

fn scan(data: &Path, roaming: &Path, mac: bool) -> Vec<Profile> {
    let mut profiles = Vec::new();
    let mut chromium = |name: &str, base: PathBuf| {
        // Arc stores its saved sidebar separately from Chromium's profiles.
        // Keep it a distinct choice so a single profile never pulls in others.
        if name == "Arc" {
            let root = base.parent().unwrap().join("StorableSidebar.json");
            if root.is_file() {
                profiles.push(Profile {
                    label: "Arc · Saved sidebar".into(),
                    format: Format::ArcSidebar,
                    root,
                    bookmarks: true,
                    history: false,
                });
            }
        }
        for root in directories(&base) {
            let folder = root.file_name().unwrap().to_string_lossy();
            if folder != "Default" && !folder.starts_with("Profile ") {
                continue;
            }
            let bookmarks = present(&root.join("Bookmarks"));
            let history = present(&root.join("History"));
            if bookmarks || history {
                profiles.push(Profile {
                    label: format!("{name} · {folder}"),
                    format: Format::Chromium,
                    root,
                    bookmarks,
                    history,
                });
            }
        }
    };
    let mut firefox = vec![roaming.join("Mozilla/Firefox/Profiles")];
    if mac {
        let support = data.join("Application Support");
        chromium("Chrome", support.join("Google/Chrome"));
        chromium("Brave", support.join("BraveSoftware/Brave-Browser"));
        chromium("Edge", support.join("Microsoft Edge"));
        chromium("Arc", support.join("Arc/User Data"));
        firefox = vec![support.join("Firefox/Profiles")];
    } else {
        chromium("Chrome", data.join("Google/Chrome/User Data"));
        chromium("Brave", data.join("BraveSoftware/Brave-Browser/User Data"));
        chromium("Edge", data.join("Microsoft/Edge/User Data"));
        chromium("Arc", data.join("Arc/User Data"));
        for package in directories(&data.join("Packages")) {
            let name = package.file_name().unwrap().to_string_lossy();
            if name.starts_with("TheBrowserCompany.Arc_") {
                chromium("Arc", package.join("LocalCache/Local/Arc/User Data"));
            } else if name.starts_with("Mozilla.Firefox_") {
                firefox.push(package.join("LocalCache/Roaming/Mozilla/Firefox/Profiles"));
            }
        }
    }
    for base in firefox {
        for root in directories(&base) {
            if present(&root.join("places.sqlite")) {
                profiles.push(Profile {
                    label: format!("Firefox · {}", root.file_name().unwrap().to_string_lossy()),
                    root,
                    bookmarks: true,
                    history: true,
                    format: Format::Firefox,
                });
            }
        }
    }
    let root = if mac {
        data.join("Safari")
    } else {
        roaming.join("Apple Computer/Safari")
    };
    let bookmarks = present(&root.join("Bookmarks.plist"));
    let history = present(&root.join("History.db")) || present(&root.join("History.plist"));
    if bookmarks || history || (mac && present(&root)) {
        profiles.push(Profile {
            label: "Safari".into(),
            root,
            bookmarks: bookmarks || !history,
            history: history || !bookmarks,
            format: Format::Safari,
        });
    }
    profiles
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

// SQLite must never open the source, even in read-only mode (it can create
// shared memory beside a WAL). Rebuild the index in a private temporary dir.
fn snapshot<T>(source: &Path, read: impl Fn(&Connection) -> Result<T>) -> Result<T> {
    let attempt = || {
        let temp = tempfile::tempdir()?;
        let copy = temp.path().join("snapshot");
        let mut wal = source.as_os_str().to_owned();
        wal.push("-wal");
        let stamp = || -> io::Result<_> {
            let metadata = fs::metadata(source)?;
            let log = match fs::metadata(&wal) {
                Ok(m) => Some((m.len(), m.modified()?)),
                Err(e) if e.kind() == io::ErrorKind::NotFound => None,
                Err(e) => return Err(e),
            };
            Ok((metadata.len(), metadata.modified()?, log))
        };
        let before = stamp()?;
        fs::copy(source, &copy)?;
        if before.2.is_some() {
            fs::copy(&wal, temp.path().join("snapshot-wal"))?;
        }
        if stamp()? != before {
            return Err("The browser is writing. Retry the copy.".into());
        }
        let db = Connection::open_with_flags(copy, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        db.execute_batch(
            "PRAGMA trusted_schema=OFF; PRAGMA query_only=ON; PRAGMA temp_store=MEMORY;",
        )?;
        read(&db)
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
        if let Ok(url) = row.get::<_, String>(0) {
            if let Some(link) = Link::new(&url, &row.get::<_, String>(1).unwrap_or_default()) {
                links.push(link);
            }
        }
    }
    Ok(links)
}

fn collect(node: &Value, links: &mut Vec<Link>) {
    if let Some(url) = node["url"].as_str() {
        links.extend(Link::new(url, node["name"].as_str().unwrap_or_default()));
    }
    if let Some(children) = node["children"].as_array() {
        for child in children {
            collect(child, links);
        }
    }
}

fn arc_sidebar(node: &Value, links: &mut Vec<Link>) {
    match node {
        Value::Array(items) => {
            for item in items {
                arc_sidebar(item, links);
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
                if !key.to_ascii_lowercase().contains("archive") {
                    arc_sidebar(child, links);
                }
            }
        }
        _ => {}
    }
}

fn safari(node: &plist::Value, links: &mut Vec<Link>) {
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
            safari(child, links);
        }
    }
}

impl Profile {
    pub(super) fn bookmarks(&self) -> Result<Vec<Link>> {
        let mut links = Vec::new();
        match self.format {
            Format::ArcSidebar => {
                let reader = io::BufReader::new(fs::File::open(&self.root)?);
                arc_sidebar(&serde_json::from_reader(reader)?, &mut links);
            }
            Format::Chromium => {
                let data: Value = serde_json::from_reader(io::BufReader::new(fs::File::open(
                    self.root.join("Bookmarks"),
                )?))?;
                for node in data["roots"]
                    .as_object()
                    .ok_or("Missing bookmark roots")?
                    .values()
                {
                    collect(node, &mut links);
                }
            }
            Format::Safari => safari(
                &plist::Value::from_file(self.root.join("Bookmarks.plist"))?,
                &mut links,
            ),
            Format::Firefox => {
                return snapshot(&self.root.join("places.sqlite"), |db| {
                    query(
                        db,
                        "SELECT p.url,coalesce(b.title,p.title) FROM moz_bookmarks b
                        JOIN moz_places p ON b.fk=p.id WHERE b.type=1 ORDER BY b.id",
                    )
                })
            }
        }
        Ok(links)
    }

    pub(super) fn history(&self) -> Result<Vec<Link>> {
        let (file, sql) = match self.format {
            Format::ArcSidebar => return Err("Choose an Arc profile for history".into()),
            Format::Chromium => (
                "History",
                "SELECT url,title FROM urls WHERE last_visit_time>0 ORDER BY last_visit_time",
            ),
            Format::Firefox => (
                "places.sqlite",
                "SELECT url,title FROM moz_places WHERE last_visit_date>0 ORDER BY last_visit_date",
            ),
            Format::Safari if !present(&self.root.join("History.db")) => {
                let data = plist::Value::from_file(self.root.join("History.plist"))?;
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
                    .collect());
            }
            Format::Safari => (
                "History.db",
                "SELECT i.url,v.title FROM history_items i
                 JOIN history_visits v ON i.id=v.history_item
                 GROUP BY i.id ORDER BY max(v.visit_time)",
            ),
        };
        snapshot(&self.root.join(file), |db| query(db, sql))
    }
}

#[cfg(test)]
mod tests;
