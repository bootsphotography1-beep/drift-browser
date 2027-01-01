//! Browser data enters through bundled Settings and setup. Read and parse off the
//! event loop, then merge into the workspace that initiated the import.
//!
mod profiles;
mod store;

use super::{address, passwords::Verified, Browser, Event, Result, Shell, Url, SETTINGS};
use floe::model::{ContainerPins, SavedFolder, SavedPin};
pub(super) use profiles::Profile;
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, io, path::Path};
pub(super) use store::Store;

pub(super) const MAX_HTML_BYTES: u64 = 16 * 1024 * 1024;
pub(super) const MAX_JSON_BYTES: u64 = 32 * 1024 * 1024;
pub(super) const MAX_PLIST_BYTES: u64 = 32 * 1024 * 1024;
pub(super) const MAX_CSV_BYTES: u64 = 16 * 1024 * 1024;
pub(super) const MAX_SQLITE_BYTES: u64 = 256 * 1024 * 1024;
pub(super) const MAX_SQLITE_WAL_BYTES: u64 = 64 * 1024 * 1024;
pub(super) const MAX_LINKS: usize = 50_000;
pub(super) const MAX_DEPTH: usize = 64;
pub(super) const MAX_URL_BYTES: usize = 8192;
pub(super) const MAX_TITLE_CHARS: usize = 512;
pub(super) const MAX_CREDENTIALS: usize = 10_000;
pub(super) const MAX_USERNAME_BYTES: usize = 1024;
pub(super) const MAX_PASSWORD_BYTES: usize = 4096;

#[cfg(test)]
use floe::storage::open_regular as open_regular_file;
use floe::storage::{linked as is_link, read as read_bounded};

fn read_bounded_to_string(path: &Path, max_bytes: u64) -> Result<String> {
    let bytes = read_bounded(path, max_bytes)?;
    String::from_utf8(bytes)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "Invalid UTF-8").into())
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Source {
    Browser {
        index: usize,
        bookmarks: bool,
        history: bool,
    },
    Html,
    Passwords,
}

#[derive(Debug, Serialize)]
pub(super) struct Link {
    pub(super) url: String,
    title: String,
}

impl Link {
    fn new(url: &str, title: &str) -> Option<Self> {
        if url.len() > MAX_URL_BYTES || url.chars().any(char::is_control) {
            return None;
        }
        let parsed = Url::parse(url).ok().filter(address::viewable)?;
        if address::sensitive(&parsed) {
            return None;
        }
        let title = title
            .trim()
            .chars()
            .filter(|c| !c.is_control())
            .take(MAX_TITLE_CHARS)
            .collect();
        Some(Self {
            url: parsed.into(),
            title,
        })
    }
}

#[derive(Default)]
pub(super) struct Importer {
    profiles: Vec<Profile>,
    scanning: bool,
    busy: Option<u64>,
    cancel: Option<floe::vault::Cancellation>,
}

#[derive(Default, Debug, Serialize)]
pub(super) struct Report {
    bookmarks: usize,
    history: usize,
    passwords: Option<usize>,
    warnings: Vec<&'static str>,
    #[serde(skip)]
    pins: Vec<Link>,
}

fn html(path: &Path) -> Result<Vec<Link>> {
    let contents = read_bounded_to_string(path, MAX_HTML_BYTES)?;
    let doc = scraper::Html::parse_document(&contents);
    let anchors = scraper::Selector::parse("a[href]").unwrap();
    let links: Vec<_> = doc
        .select(&anchors)
        .filter_map(|node| Link::new(node.attr("href")?, &node.text().collect::<String>()))
        .take(MAX_LINKS)
        .collect();
    if links.is_empty() {
        return Err("No bookmarks found".into());
    }
    Ok(links)
}

fn read(
    source: Source,
    profile: Option<Profile>,
    file: Option<&Path>,
    store: &Store,
    gesture: Option<floe::vault::Gesture>,
) -> Report {
    let mut report = Report::default();
    match source {
        Source::Browser {
            bookmarks, history, ..
        } => {
            let Some(p) = profile else {
                report.warnings.push("Select a browser and try again.");
                return report;
            };
            if bookmarks {
                match p.bookmarks() {
                    Ok(links) => report.pins = links,
                    Err(_) => report
                        .warnings
                        .push("Couldn’t read bookmarks. Try a bookmarks HTML export."),
                }
            }
            if history {
                match p.history() {
                    Ok(links) => match store.save_history(links) {
                        Ok(count) => report.history = count,
                        Err(_) => report
                            .warnings
                            .push("Couldn’t save history. Check available disk space."),
                    },
                    Err(_) => report
                        .warnings
                        .push("Couldn’t read history. Close the source browser and retry."),
                }
            }
        }
        Source::Html => match file.and_then(|path| html(path).ok()) {
            Some(links) => report.pins = links,
            None => report
                .warnings
                .push("No readable bookmarks found. Choose a bookmarks HTML export."),
        },
        Source::Passwords => {
            let mut invalid = false;
            let result = file.zip(gesture).and_then(|(path, g)| {
                g.import_csv(|| {
                    let (batch, skipped) =
                        Store::csv(path).map_err(|_| floe::vault::Error::Invalid)?;
                    invalid = skipped;
                    Ok(batch)
                })
                .ok()
            });
            if let Some((saved, skipped)) = result {
                report.passwords = Some(saved);
                if invalid || skipped != 0 {
                    report.warnings.push("Skipped duplicate or invalid rows. Check the vault before removing the CSV.");
                }
            } else {
                report.warnings.push("Import stopped. Set up the vault in Passwords & Cards, verify your identity and check the CSV.");
            }
        }
    }
    report
}

fn merge(model: &mut Browser, id: u64, links: Vec<Link>) -> usize {
    let Some(ws) = model.workspaces.iter().find(|w| w.id == id) else {
        return 0;
    };
    let mut seen: HashSet<_> = ws
        .tabs
        .iter()
        .filter(|t| t.pinned)
        .filter_map(|t| Url::parse(&t.kept().url).ok().map(String::from))
        .collect();
    let pins: Vec<_> = links
        .into_iter()
        .filter(|l| seen.insert(l.url.clone()))
        .map(|l| SavedPin {
            saved: false,
            url: l.url,
            title: l.title,
            folder: Some(0),
        })
        .collect();
    let count = pins.len();
    if count > 0 {
        model.merge_pins(&[ContainerPins {
            name: ws.name.clone(),
            color: ws.color.clone(),
            profile: ws.profile,
            pins,
            folders: vec![SavedFolder {
                name: "Imported bookmarks".into(),
                open: false,
            }],
        }]);
    }
    count
}

impl Shell {
    fn in_settings(&self) -> bool {
        self.model
            .tab(self.model.current().active)
            .is_some_and(|t| t.url == SETTINGS)
    }

    pub(super) fn detect_browsers(&mut self) -> Result<()> {
        if (self.setup || self.in_settings())
            && !self.importer.scanning
            && self.importer.busy.is_none()
        {
            self.importer.scanning = true;
            let window = self.window.id();
            let tx = self.proxy.sender.clone();
            std::thread::spawn(move || {
                let _ = tx.send_event((window, Event::Browsers(profiles::detect())));
            });
        }
        Ok(())
    }

    pub(super) fn browsers_found(&mut self, profiles: Vec<Profile>) -> Result<()> {
        self.importer.scanning = false;
        self.importer.profiles = profiles;
        let list = serde_json::to_string(&self.importer.profiles)?;
        self.chrome
            .evaluate_script(&format!("window.browserProfiles({list})"))?;
        Ok(())
    }

    pub(super) fn start_import(&mut self, id: u64, source: Source) -> Result<()> {
        let ws = self.model.current();
        if self.importer.busy.is_some()
            || (matches!(source, Source::Passwords)
                && (self.vault_url(ws.active).as_deref() != Some(SETTINGS)
                    || !super::locker::exists(ws.profile)))
            || ws.id != id
            || self.importer.scanning
            || !(self.in_settings() || self.setup && matches!(source, Source::Browser { .. }))
        {
            self.chrome.evaluate_script("window.importFinished(null)")?;
            return Ok(());
        }
        let store = Store::for_profile(ws.profile)?;
        let mut selected = None;
        let file = match &source {
            Source::Browser { index, .. } => {
                selected = self.importer.profiles.get(*index).cloned();
                None
            }
            Source::Html | Source::Passwords => {
                let dialog = rfd::FileDialog::new().set_parent(&self.window);
                let dialog = match source {
                    Source::Html => dialog.add_filter("Bookmarks", &["html", "htm"]),
                    _ => dialog.add_filter("Passwords", &["csv"]),
                };
                let Some(path) = dialog.pick_file() else {
                    self.chrome.evaluate_script("window.importFinished(null)")?;
                    return Ok(());
                };
                Some(path)
            }
        };
        let gesture = if matches!(source, Source::Passwords) {
            let Ok(gesture) = self.vault_gesture(ws.profile) else {
                return Ok(self.chrome.evaluate_script("window.importFinished(null)")?);
            };
            self.importer.cancel = Some(gesture.cancellation());
            Some(gesture)
        } else {
            None
        };
        self.importer.busy = Some(id);
        let window = self.window.id();
        let tx = self.proxy.sender.clone();
        std::thread::spawn(move || {
            let report = read(source, selected, file.as_deref(), &store, gesture);
            let _ = tx.send_event((window, Event::Imported(id, report)));
        });
        Ok(())
    }

    pub(super) fn expire_password_import(&mut self) {
        let ws = self.model.current();
        if self.importer.cancel.is_some()
            && (self.importer.busy != Some(ws.id)
                || self.vault_url(ws.active).as_deref() != Some(SETTINGS))
        {
            if let Some(cancel) = self.importer.cancel.take() {
                cancel.cancel();
            }
        }
    }

    pub(super) fn finish_import(&mut self, id: u64, mut report: Report) -> Result<()> {
        self.importer.cancel = None;
        self.importer.busy = None;
        report.bookmarks = merge(&mut self.model, id, std::mem::take(&mut report.pins));
        if report.bookmarks > 0 {
            self.sync()?;
        }
        let data = serde_json::to_string(&report)?;
        self.chrome
            .evaluate_script(&format!("window.importFinished({data},{id})"))?;
        Ok(())
    }

    pub(super) fn remove_imports(
        &self,
        id: u64,
        profile: [u8; 16],
        proof: Option<&Verified>,
    ) -> Result<()> {
        if self.importer.busy == Some(id) {
            return Err("Import in progress".into());
        }
        Store::for_profile(Some(profile))?.remove(proof)
    }

    /// Erase the imported history of a container, and nothing else.
    pub(super) fn forget_imports(&self, id: u64, profile: Option<[u8; 16]>) -> Result<()> {
        if self.importer.busy == Some(id) {
            return Err("Import in progress".into());
        }
        Store::for_profile(profile)?.forget_history()
    }
}

#[cfg(test)]
mod tests;
