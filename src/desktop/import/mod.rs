//! Browser data enters only through bundled Settings. Read and parse off the
//! event loop, then merge into the workspace that initiated the import.
mod profiles;
mod store;

use super::{address, Browser, Event, Result, Shell, Url, SETTINGS};
use floe::model::{ContainerPins, SavedFolder, SavedPin};
use profiles::Profile;
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, fs, path::Path};
use store::Store;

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
struct Link {
    url: String,
    title: String,
}

impl Link {
    fn new(url: &str, title: &str) -> Option<Self> {
        if url.len() > 8192 || url.chars().any(char::is_control) {
            return None;
        }
        let parsed = Url::parse(url).ok()?;
        if !address::permitted(&parsed) {
            return None;
        }
        let title = title
            .trim()
            .chars()
            .filter(|c| !c.is_control())
            .take(512)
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
    busy: Option<u64>,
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
    let doc = scraper::Html::parse_document(&fs::read_to_string(path)?);
    let anchors = scraper::Selector::parse("a[href]").unwrap();
    let links: Vec<_> = doc
        .select(&anchors)
        .filter_map(|node| Link::new(node.attr("href")?, &node.text().collect::<String>()))
        .collect();
    if links.is_empty() {
        return Err("No bookmarks found".into());
    }
    Ok(links)
}

fn read(source: Source, profile: Option<Profile>, file: Option<&Path>, store: &Store) -> Report {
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
        Source::Passwords => match file.and_then(|path| store.passwords(path).ok()) {
            Some((saved, skipped)) => {
                report.passwords = Some(saved);
                if skipped {
                    report.warnings.push(
                        "Some rows were invalid or couldn’t be saved to the system credential store."
                    );
                }
            }
            None => report.warnings.push(
                "Choose a CSV with URL, username and password columns. Check that your system \
                 credential store is available.",
            ),
        },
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
        .filter_map(|t| Url::parse(&t.url).ok().map(String::from))
        .collect();
    let pins: Vec<_> = links
        .into_iter()
        .filter(|l| seen.insert(l.url.clone()))
        .map(|l| SavedPin {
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
    pub(super) fn detect_browsers(&mut self) -> Result<()> {
        if self
            .model
            .tab(self.model.current().active)
            .is_some_and(|t| t.url == SETTINGS)
        {
            self.importer.profiles = profiles::detect();
            let list = serde_json::to_string(&self.importer.profiles)?;
            self.chrome
                .evaluate_script(&format!("window.browserProfiles({list})"))?;
        }
        Ok(())
    }

    pub(super) fn start_import(&mut self, id: u64, source: Source) -> Result<()> {
        let ws = self.model.current();
        if self.importer.busy.is_some()
            || ws.id != id
            || !self.model.tab(ws.active).is_some_and(|t| t.url == SETTINGS)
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
        self.importer.busy = Some(id);
        let window = self.window.id();
        let tx = self.proxy.sender.clone();
        std::thread::spawn(move || {
            let report = read(source, selected, file.as_deref(), &store);
            let _ = tx.send_event((window, Event::Imported(id, report)));
        });
        Ok(())
    }

    pub(super) fn finish_import(&mut self, id: u64, mut report: Report) -> Result<()> {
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

    pub(super) fn remove_imports(&self, id: u64, profile: [u8; 16]) -> Result<()> {
        if self.importer.busy == Some(id) {
            return Err("Import in progress".into());
        }
        Store::for_profile(Some(profile))?.remove()
    }

    pub(super) fn search_history(&self, query: String) -> Result<()> {
        let ws = self.model.current();
        let store = Store::for_profile(ws.profile)?;
        if !store.exists() || query.is_empty() || query.len() > 8192 {
            return Ok(());
        }
        let tx = self.proxy.sender.clone();
        let window = self.window.id();
        let id = ws.id;
        std::thread::spawn(move || {
            if let Ok(matches) = store.search(&query) {
                let data = serde_json::json!([id, query, matches]);
                let _ = tx.send_event((window, Event::History(data)));
            }
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests;
