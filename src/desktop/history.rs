//! The chrome asks for a handful of matches. Full histories stay on the host.
use super::{address, preferences, session};
use floe::model::{Browser, TabId, Workspace};
use preferences::Search;
use serde::{Deserialize, Serialize};
use std::{
    cell::OnceCell,
    collections::{HashMap, HashSet},
    fs, io,
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};
use url::Url;

type Profile = Option<[u8; 16]>;
const MAX_PAGES: usize = 1500;
const MAX_SEARCHES: usize = 250;

#[derive(Serialize, Deserialize)]
struct Entry {
    value: String,
    title: String,
    visits: u32,
    last: u64,
    #[serde(skip)]
    folded: OnceCell<(String, String)>,
}

#[derive(Default, Serialize, Deserialize)]
struct Book {
    pages: Vec<Entry>,
    searches: Vec<Entry>,
}

// Keep the URL and owner at the time of the event, even if several page
// changes share one pending session snapshot.
pub(super) struct Visit {
    profile: Profile,
    tab: floe::model::Tab,
    finished: bool,
}

impl Visit {
    pub fn capture(model: &Browser, id: TabId, finished: bool) -> Option<Self> {
        model.workspaces.iter().find_map(|w| {
            let tab = w.tabs.iter().find(|t| t.id == id)?;
            Some(Self {
                profile: w.profile,
                tab: tab.clone(),
                finished,
            })
        })
    }
}

pub struct History {
    directory: Option<PathBuf>,
    books: HashMap<Profile, Book>,
    dirty: HashSet<Profile>,
}

#[derive(Serialize, Debug)]
pub struct Suggestion<'a> {
    title: &'a str,
    value: &'a str,
    search: bool,
    tab: Option<TabId>,
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn page_url(value: &str) -> bool {
    let Ok(url) = Url::parse(value) else {
        return false;
    };
    // A submitted search already has its own entry. Don't rank its results
    // page above the original terms or offer a stale engine-specific link.
    address::permitted(&url)
        && !address::sensitive(&url)
        && !([
            Search::Google,
            Search::Bing,
            Search::Duckduckgo,
            Search::Brave,
        ]
        .iter()
        .any(|engine| engine.page() == &url[..url::Position::AfterPath])
            && url.query_pairs().any(|(key, _)| key == "q"))
}

fn record(entries: &mut Vec<Entry>, value: &str, title: &str, limit: usize) {
    let visits = entries
        .iter()
        .position(|e| e.value == value)
        .map(|i| entries.remove(i).visits)
        .unwrap_or(0);
    entries.insert(
        0,
        Entry {
            value: value.into(),
            title: title.chars().take(256).collect(),
            visits: visits.saturating_add(1),
            last: now(),
            folded: OnceCell::new(),
        },
    );
    entries.truncate(limit);
}

impl History {
    pub fn load(model: &Browser) -> Self {
        Self::open(
            preferences::path().and_then(|p| p.parent().map(PathBuf::from)),
            model,
        )
    }

    fn open(directory: Option<PathBuf>, model: &Browser) -> Self {
        let mut history = Self {
            directory,
            books: HashMap::new(),
            dirty: HashSet::new(),
        };
        for ws in &model.workspaces {
            let Some(path) = history.path(ws.profile) else {
                continue;
            };
            let Some(mut book) = super::local_profile()
                .and_then(|p| p.read(&path, 32 * 1024 * 1024))
                .ok()
                .and_then(|data| serde_json::from_slice::<Book>(&data).ok())
            else {
                continue;
            };
            book.pages.retain(|e| page_url(&e.value));
            book.pages.truncate(MAX_PAGES);
            book.searches.retain(|e| {
                address::resolve_input(&e.value, Search::default())
                    .is_some_and(|(_, terms)| terms.is_some())
            });
            book.searches.truncate(MAX_SEARCHES);
            history.books.insert(ws.profile, book);
        }
        history
    }

    fn path(&self, profile: Profile) -> Option<PathBuf> {
        let name = profile
            .map(|id| format!("history-{}.json", uuid::Uuid::from_bytes(id)))
            .unwrap_or_else(|| "history.json".into());
        Some(self.directory.as_ref()?.join(name))
    }

    fn save(&self, profile: Profile) {
        if let Some(path) = self.path(profile) {
            let write =
                || session::write_atomic(&path, &serde_json::to_vec(&self.books[&profile])?);
            if write().is_err() {
                eprintln!("floe: history save failed");
            }
        }
    }

    pub fn flush(&mut self) {
        for profile in std::mem::take(&mut self.dirty) {
            self.save(profile);
        }
    }

    /// Erase what was visited and searched for. Tells whether it is gone.
    pub fn forget(&mut self, profile: Profile) -> bool {
        self.dirty.remove(&profile);
        self.books.remove(&profile);
        let gone = match self.path(profile).map(fs::remove_file) {
            Some(Err(e)) => e.kind() == io::ErrorKind::NotFound,
            _ => true,
        };
        if !gone {
            eprintln!("floe: history removal failed");
        }
        gone
    }

    pub fn search(&mut self, profile: Profile, terms: &str) {
        record(
            &mut self.books.entry(profile).or_default().searches,
            terms,
            "",
            MAX_SEARCHES,
        );
        self.dirty.insert(profile);
    }

    pub fn page(&mut self, visit: Visit) {
        let Visit {
            profile,
            tab,
            finished,
        } = visit;
        let pages = &mut self.books.entry(profile).or_default().pages;
        if finished {
            if !page_url(&tab.url) {
                return;
            }
            record(pages, &tab.url, &tab.title, MAX_PAGES);
        } else {
            // A late document title is not another visit.
            let Some(entry) = pages.iter_mut().find(|e| e.value == tab.url) else {
                return;
            };
            let title = tab.title.chars().take(256).collect::<String>();
            if entry.title == title {
                return;
            }
            entry.title = title;
            entry.folded.take();
        }
        self.dirty.insert(profile);
    }

    pub fn suggest<'a>(
        &'a self,
        ws: &'a Workspace,
        query: &str,
        stale: impl Fn() -> bool,
    ) -> Vec<Suggestion<'a>> {
        let q = query.trim().to_lowercase();
        if q.is_empty() || q.len() > 8192 {
            return vec![];
        }
        let tabs = || {
            ws.tabs
                .iter()
                .take_while(|_| !stale())
                .filter(|t| t.id != ws.active)
        };
        let mut results = Vec::new();
        if let Some(book) = self.books.get(&ws.profile) {
            let time = now();
            for (entries, search, limit) in [(&book.pages, false, 5), (&book.searches, true, 3)] {
                let hits = entries.iter().take_while(|_| !stale()).filter_map(|e| {
                    let (title, value) = e
                        .folded
                        .get_or_init(|| (e.title.to_lowercase(), e.value.to_lowercase()));
                    let quality = matching(&q, title, value)?;
                    let days = time.saturating_sub(e.last) / 86400;
                    let score = 32 * u64::from(e.visits.clamp(1, 32)) / (1 + days);
                    Some(((quality, score, e.last), e))
                });
                for (_, e) in best(hits, limit) {
                    // Offer one destination even if the visited page is still open.
                    let tab = tabs().find(|t| t.url == e.value).map(|t| t.id);
                    results.push(Suggestion {
                        title: if e.title.is_empty() {
                            &e.value
                        } else {
                            &e.title
                        },
                        value: &e.value,
                        search,
                        tab,
                    });
                }
            }
        }
        let open = tabs()
            .filter(|t| !results.iter().any(|s| s.tab == Some(t.id)))
            .filter_map(|t| {
                Some((
                    (
                        matching(&q, &t.title.to_lowercase(), &t.url.to_lowercase())?,
                        t.pinned,
                    ),
                    t,
                ))
            });
        results.extend(best(open, 3).into_iter().map(|(_, t)| Suggestion {
            title: &t.title,
            value: &t.url,
            search: false,
            tab: Some(t.id),
        }));
        results
    }
}

// Keep the first entries on ties, just like a stable descending sort.
fn best<K: Ord, T>(candidates: impl Iterator<Item = (K, T)>, limit: usize) -> Vec<(K, T)> {
    let mut hits = Vec::with_capacity(limit + 1);
    for hit in candidates {
        let pos = hits.partition_point(|(key, _)| key >= &hit.0);
        if pos < limit {
            hits.insert(pos, hit);
            hits.truncate(limit);
        }
    }
    hits
}

// All three inputs are already case folded.
fn matching(query: &str, title: &str, value: &str) -> Option<u8> {
    let score = |text: &str| {
        if text == query {
            return Some(4);
        }
        let bare = text
            .strip_prefix("https://")
            .or_else(|| text.strip_prefix("http://"))
            .unwrap_or(text);
        // The ubiquitous scheme shouldn't turn "h" or "t" into a hit
        // on every visited site.
        if (query.contains(':') && text.starts_with(query))
            || bare.starts_with(query)
            || bare
                .strip_prefix("www.")
                .is_some_and(|host| host.starts_with(query))
        {
            return Some(3);
        }
        if bare.contains(query) {
            return Some(2);
        }
        // Keep short fragments literal. Longer abbreviations may skip letters
        // in order, e.g. "rstd" in "Rust docs".
        query.chars().nth(2)?;
        let mut chars = bare.chars();
        query.chars().all(|c| chars.any(|v| v == c)).then_some(1)
    };
    score(title).max(score(value))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restart_retains_searches_and_late_titles_only_for_the_owner() {
        let dir = std::env::temp_dir().join(format!("floe-history-{}", uuid::Uuid::new_v4()));
        let mut model = Browser::default();
        let mut history = History::open(Some(dir.clone()), &model);
        let personal = model.current().id;
        let work = model.add_workspace("Work".into());
        model.switch(work);
        let profile = model.current().profile;
        let id = model.new_tab("https://floe.test/docs".into());
        history.search(profile, "floe glass");
        history.search(profile, "floe glass");
        model.switch(personal);
        history.page(Visit::capture(&model, id, true).unwrap());
        model.tab_mut(id).unwrap().title = "Floe guide".into();
        history.page(Visit::capture(&model, id, false).unwrap());
        history.flush();
        let mut history = History::open(Some(dir.clone()), &model);
        assert!(history
            .suggest(model.current(), "floe", || false)
            .is_empty());
        model.switch(work);
        let hits = history.suggest(model.current(), "floe", || false);
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].title, "Floe guide");
        assert_eq!(hits[1].value, "floe glass");
        assert!(hits[1].search);
        assert_eq!(history.books[&profile].pages[0].visits, 1);
        assert_eq!(history.books[&profile].searches[0].visits, 2);
        history.search(profile, "still pending");
        history.forget(profile);
        history.flush();
        assert!(history
            .suggest(model.current(), "floe", || false)
            .is_empty());
        assert!(!history.path(profile).unwrap().exists());
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn clearing_personal_history_erases_it_and_keeps_the_containers() {
        let dir = tempfile::tempdir().unwrap();
        let mut model = Browser::default();
        let work = model.add_workspace("Work".into());
        let owner = model.workspaces[1].profile;
        let mut history = History::open(Some(dir.path().into()), &model);
        for profile in [None, owner] {
            history.search(profile, "ocean life");
        }
        history.flush();
        history.search(None, "ocean floor"); // not saved yet
        assert!(history.forget(None));
        history.flush();
        assert!(history
            .suggest(&model.workspaces[0], "ocean", || false)
            .is_empty());
        assert!(!dir.path().join("history.json").exists());

        let mut back = History::open(Some(dir.path().into()), &model);
        assert!(back
            .suggest(&model.workspaces[0], "ocean", || false)
            .is_empty());
        model.switch(work);
        assert_eq!(back.suggest(model.current(), "ocean", || false).len(), 1);
        // New history is kept again, and a failure is not called a success.
        back.search(None, "ocean floor");
        back.flush();
        assert!(dir.path().join("history.json").is_file());
        std::fs::remove_file(dir.path().join("history.json")).unwrap();
        std::fs::create_dir(dir.path().join("history.json")).unwrap();
        assert!(!back.forget(None));
    }

    #[test]
    fn queued_visit_keeps_its_url_and_late_titles_refresh_the_index() {
        let mut model = Browser::default();
        let mut history = History::open(None, &model);
        let id = model.new_tab("https://one.test/".into());
        model.tab_mut(id).unwrap().title = "Ocean".into();
        let first = Visit::capture(&model, id, true).unwrap();
        model.tab_mut(id).unwrap().title = "Île".into();
        let title = Visit::capture(&model, id, false).unwrap();
        model.tab_mut(id).unwrap().url = "https://two.test/".into();
        history.page(first);
        assert_eq!(history.suggest(model.current(), "ocean", || false).len(), 1);
        history.page(title);
        assert!(history
            .suggest(model.current(), "ocean", || false)
            .is_empty());
        assert_eq!(
            history.suggest(model.current(), "île", || false)[0].value,
            "https://one.test/"
        );
        assert!(history.suggest(model.current(), "île", || true).is_empty());
    }

    #[test]
    fn capped_ranking_keeps_original_order_for_ties() {
        let candidates = [(1, 'a'), (2, 'b'), (2, 'c'), (2, 'd'), (3, 'e')];
        assert_eq!(
            best(candidates.into_iter(), 3),
            [(3, 'e'), (2, 'b'), (2, 'c')]
        );
    }

    #[test]
    fn prefix_beats_substring_then_ordered_fuzzy_matches() {
        assert_eq!(matching("rust", "", "https://www.rust-lang.org"), Some(3));
        assert_eq!(matching("h", "", "https://floe.dev"), None);
        assert_eq!(matching("https://flo", "", "https://floe.dev"), Some(3));
        assert_eq!(matching("rust", "the rust book", ""), Some(2));
        assert_eq!(matching("rstd", "rust docs", ""), Some(1));
        assert_eq!(matching("rd", "rust docs", ""), None);
        assert_eq!(matching("dtsr", "rust docs", ""), None);
        assert_eq!(matching("rust", "rust", ""), Some(4));
    }

    #[test]
    fn ranks_pages_by_quality_frequency_and_age_then_searches_then_tabs() {
        let mut model = Browser::default();
        let mut history = History::open(None, &model);
        let pinned = model.new_tab("https://rust.test/pinned".into());
        model.toggle_pin(pinned);
        let open = model.new_tab("https://rust.test/popular".into());
        model.new_tab("about:blank".into());
        history.search(None, "rust programming");
        let pages = &mut history.books.get_mut(&None).unwrap().pages;
        for path in ["popular", "popular", "recent", "old"] {
            record(pages, &format!("https://rust.test/{path}"), "", 10);
        }
        pages[0].last -= 10 * 86400;
        record(pages, "https://other.test/rust", "", 10);
        let hits = history.suggest(model.current(), "RuSt", || false);
        assert_eq!(hits.len(), 6);
        assert_eq!(hits[0].tab, Some(open));
        assert!(hits[1].value.ends_with("recent"));
        assert!(hits[2].value.ends_with("old"));
        assert!(hits[3].value.ends_with("/rust"));
        assert!(hits[4].search);
        assert_eq!(hits[5].tab, Some(pinned));
        assert!(history.suggest(model.current(), " ", || false).is_empty());
    }

    #[test]
    fn only_explicit_terms_and_permitted_documents() {
        for url in [
            "https://example.org/callback?code=private",
            "file:///secret",
            "https://user:pass@host.test",
            "about:blank",
            "floe:settings",
        ] {
            assert!(!page_url(url));
        }
        let (result, terms) = address::resolve_input("  rust docs ", Search::Google).unwrap();
        assert_eq!(terms, Some("rust docs"));
        assert!(!page_url(result.as_str()));
        assert!(page_url("https://site.test/?q=hello"));
        assert_eq!(
            address::resolve_input("site.test", Search::Google)
                .unwrap()
                .1,
            None
        );
    }
}
