//! Site icons for the tab list and for suggestions. Each tab keeps the icon its
//! own page asked for. Each container also remembers the last icon of the sites
//! that were open in it, for a page that is not loaded: a pin after a restart, a
//! new tab, or a page in the history. Both are saved beside the session.
use super::{preferences, TabId, Url};
use base64::prelude::*;
use serde::{Deserialize, Serialize};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    hash::{DefaultHasher, Hash, Hasher},
    io,
    path::PathBuf,
    sync::LazyLock,
    time::{Duration, Instant},
};

/// The container that a tab belongs to. `None` is Personal.
pub type Owner = Option<[u8; 16]>;

/// Sites that are remembered, over all containers. The oldest goes first.
const SITES: usize = 256;
/// A page may change its icon with every message. The file is not written as often.
const PACE: Duration = Duration::from_secs(5);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Icon {
    /// The site it came from, as `site` names it.
    host: String,
    /// A complete `data:` URL.
    data: String,
    /// What the chrome calls the picture. Made once, because every render asks.
    #[serde(skip)]
    key: String,
}

impl Icon {
    fn new(host: String, data: String) -> Self {
        let key = key(&data);
        Self { host, data, key }
    }
}

#[derive(Serialize, Deserialize)]
struct Known {
    owner: Owner,
    #[serde(flatten)]
    icon: Icon,
}

/// What the file holds. It was `tabs` alone before homes and sites were remembered.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    tabs: HashMap<TabId, Icon>,
    /// Of pins that are elsewhere: the icon they had at home.
    homes: HashMap<TabId, Icon>,
    /// Newest first.
    sites: Vec<Known>,
}

/// A document of floe that shows suggestions.
#[derive(Clone, Copy)]
pub enum View {
    Chrome,
    Palette,
}

#[derive(Default)]
pub struct Icons {
    kept: Kept,
    /// Pictures the chrome already holds. State updates then carry only keys.
    sent: RefCell<HashSet<String>>,
    /// The same for suggestions, in each document that shows them.
    offered: RefCell<[HashSet<String>; 2]>,
    dirty: bool,
    saved: Option<Instant>,
}

fn encode(png: &[u8]) -> String {
    format!("data:image/png;base64,{}", BASE64_STANDARD.encode(png))
}

/// The first run's tabs have icons before anything was ever loaded.
fn starter(site: &str) -> Option<&'static Icon> {
    static ALL: LazyLock<[Icon; 3]> = LazyLock::new(|| {
        [
            (
                "www.google.com",
                &include_bytes!("../../assets/sites/google.png")[..],
            ),
            (
                "www.wikipedia.org",
                &include_bytes!("../../assets/sites/wikipedia.png")[..],
            ),
            (
                "www.youtube.com",
                &include_bytes!("../../assets/sites/youtube.png")[..],
            ),
        ]
        .map(|(site, png)| Icon::new(site.into(), encode(png)))
    });
    ALL.iter().find(|icon| icon.host == site)
}

/// The site an icon belongs to: the host, and everything that sets the origin
/// apart where it is not the usual https. Servers on this computer often share a
/// host. A site without https has none, because anybody could have sent its icon.
fn site(url: &str) -> Option<String> {
    let url = Url::parse(url).ok()?;
    if !floe::address::permitted(&url) {
        return None;
    }
    if url.scheme() == "https" && url.port().is_none() {
        return url.host_str().map(str::to_owned);
    }
    Some(url.origin().ascii_serialization())
}

/// Whether an icon that was found for `one` may stand for `other`. The rest of
/// an address changes while a page is open, as Gmail's does.
pub fn same_site(one: &str, other: &str) -> bool {
    site(one).is_some_and(|name| site(other) == Some(name))
}

fn path() -> Option<PathBuf> {
    preferences::path().map(|p| p.with_file_name("icons.json"))
}

impl Icons {
    /// Icons can always be fetched again, so an unreadable file is just empty.
    pub fn load() -> Self {
        let kept = path()
            .and_then(|p| super::local_profile().ok()?.read(&p, 64 * 1024 * 1024).ok())
            .map(|bytes| Self::decode(&bytes))
            .unwrap_or_default();
        Self {
            kept,
            ..Self::default()
        }
    }

    fn decode(bytes: &[u8]) -> Kept {
        // The flat form first: read as `Kept` it would come out empty.
        let mut kept = match serde_json::from_slice(bytes) {
            Ok(tabs) => Kept {
                tabs,
                ..Kept::default()
            },
            Err(_) => serde_json::from_slice(bytes).unwrap_or_default(),
        };
        // Earlier versions kept what the site had sent, drawings included.
        let picture = |icon: &Icon| {
            icon.data.starts_with("data:image/") && !icon.data.starts_with("data:image/svg")
        };
        for icons in [&mut kept.tabs, &mut kept.homes] {
            icons.retain(|_, icon| picture(icon));
        }
        kept.sites.retain(|known| picture(&known.icon));
        kept.sites.truncate(SITES);
        let sites = kept.sites.iter_mut().map(|known| &mut known.icon);
        for icon in kept
            .tabs
            .values_mut()
            .chain(kept.homes.values_mut())
            .chain(sites)
        {
            icon.key = key(&icon.data);
        }
        kept
    }

    pub fn save(&mut self) -> io::Result<()> {
        self.saved = Some(Instant::now());
        self.dirty = false;
        let Some(path) = path() else { return Ok(()) };
        super::local_profile()?.write(&path, &serde_json::to_vec(&self.kept)?)
    }

    /// Whether something waits to be saved, and when that may happen.
    pub fn due(&self) -> Option<Instant> {
        self.dirty
            .then(|| self.saved.map_or_else(Instant::now, |at| at + PACE))
    }

    /// Records what the page at `url` uses, a PNG that floe has made. `None` means
    /// it has no icon. A pin that has left its `home` gets the icon from there back
    /// when it is closed. Returns whether anything changed.
    pub fn set(
        &mut self,
        id: TabId,
        owner: Owner,
        url: &str,
        png: Option<&[u8]>,
        home: Option<&str>,
    ) -> bool {
        let mut changed = false;
        if home.is_none_or(|home| home == url) && self.kept.homes.remove(&id).is_some() {
            changed = true;
        }
        let next = site(url).and_then(|host| Some((host, encode(png?))));
        let tab_changed = match (self.kept.tabs.get(&id), &next) {
            (None, None) => false,
            (Some(old), Some((host, data))) => old.host != *host || old.data != *data,
            _ => true,
        };
        let next_icon = next.map(|(host, data)| Icon::new(host, data));
        if let Some(icon) = &next_icon {
            changed |= self.learn(owner, icon);
        }
        if tab_changed {
            changed = true;
            let before = match next_icon {
                Some(icon) => self.kept.tabs.insert(id, icon),
                None => self.kept.tabs.remove(&id),
            };
            let left = home.filter(|home| *home != url).and_then(site);
            if let Some(icon) = before.filter(|icon| left.as_ref() == Some(&icon.host)) {
                self.kept.homes.entry(id).or_insert(icon);
            }
        }
        self.dirty |= changed;
        changed
    }

    /// The pin was closed. Returns whether that changed its icon.
    pub fn go_home(&mut self, id: TabId) -> bool {
        let Some(icon) = self.kept.homes.remove(&id) else {
            return false;
        };
        self.kept.tabs.insert(id, icon);
        self.dirty = true;
        true
    }

    fn learn(&mut self, owner: Owner, icon: &Icon) -> bool {
        let sites = &mut self.kept.sites;
        let old = (sites.iter()).position(|k| k.owner == owner && k.icon.host == icon.host);
        let changed = old.is_none_or(|i| sites[i].icon != *icon);
        if let Some(i) = old {
            sites.remove(i);
        }
        let icon = icon.clone();
        sites.insert(0, Known { owner, icon });
        sites.truncate(SITES);
        changed
    }

    /// Whether the page of this tab has brought an icon itself.
    #[cfg(all(test, target_os = "macos"))]
    pub fn own(&self, id: TabId) -> bool {
        self.kept.tabs.contains_key(&id)
    }

    /// Forgets closed tabs. Returns whether there were any.
    pub fn keep(&mut self, live: impl Fn(TabId) -> bool) -> bool {
        let Kept { tabs, homes, .. } = &mut self.kept;
        let before = tabs.len() + homes.len();
        tabs.retain(|id, _| live(*id));
        homes.retain(|id, _| live(*id));
        let gone = before != tabs.len() + homes.len();
        self.dirty |= gone;
        gone
    }

    /// The sites say where somebody was, so they go with the history of a container.
    pub fn forget(&mut self, owner: Owner) -> io::Result<()> {
        self.kept.sites.retain(|known| known.owner != owner);
        self.save()
    }

    /// Never borrow a site icon from another container.
    fn known(&self, owner: Owner, url: &str) -> Option<&Icon> {
        let host = site(url)?;
        (self.kept.sites.iter())
            .find(|known| known.owner == owner && known.icon.host == host)
            .map(|known| &known.icon)
            .or_else(|| starter(&host))
    }

    fn find(&self, id: TabId, url: &str, owner: impl Fn(TabId) -> Option<Owner>) -> Option<&Icon> {
        let own = self.kept.tabs.get(&id);
        if let Some(icon) = own.filter(|icon| site(url).as_ref() == Some(&icon.host)) {
            return Some(icon);
        }
        self.known(owner(id)?, url)
    }

    pub fn key(
        &self,
        id: TabId,
        url: &str,
        owner: impl Fn(TabId) -> Option<Owner>,
    ) -> Option<&str> {
        self.find(id, url, owner).map(|icon| icon.key.as_str())
    }

    /// Keep both sides of the bridge bounded by the current tab lists.
    /// A revisited container can request a previously discarded icon again.
    pub fn deliver<'a>(
        &self,
        tabs: impl Iterator<Item = (TabId, &'a str)>,
        owner: impl Fn(TabId) -> Option<Owner>,
    ) -> String {
        let mut sent = self.sent.borrow_mut();
        let mut live = HashSet::new();
        let mut script = String::new();
        for Icon { key, data, .. } in tabs.filter_map(|(id, url)| self.find(id, url, &owner)) {
            if !sent.contains(key) && !live.contains(key) {
                script += &format!("window.siteIcon('{key}',{});", serde_json::json!(data));
            }
            live.insert(key.clone());
        }
        for key in sent.difference(&live) {
            script += &format!("window.siteIcon('{key}',null);");
        }
        *sent = live;
        script
    }

    /// Icons for a list of suggestions: a script with the pictures that `view` does
    /// not have yet, and the key for each address.
    pub fn offer<'a>(
        &self,
        view: View,
        owner: Owner,
        urls: impl Iterator<Item = &'a str>,
    ) -> (String, Vec<Option<String>>) {
        let offered = &mut self.offered.borrow_mut()[view as usize];
        let mut script = String::new();
        if offered.len() > 64 {
            offered.clear();
            script += "window.hitIcon(null);";
        }
        let keys = urls
            .map(|url| {
                let Icon { key, data, .. } = self.known(owner, url)?;
                if offered.insert(key.clone()) {
                    script += &format!("window.hitIcon('{key}',{});", serde_json::json!(data));
                }
                Some(key.clone())
            })
            .collect();
        (script, keys)
    }

    /// The document of this view is a new one and has no pictures.
    pub fn renew(&self, view: View) {
        self.offered.borrow_mut()[view as usize].clear();
    }
}

fn key(data: &str) -> String {
    let mut hasher = DefaultHasher::new();
    data.hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

#[cfg(test)]
mod tests {
    use super::*;

    const PERSONAL: Owner = None;
    const WORK: Owner = Some([7; 16]);

    fn has(icons: &Icons, id: TabId, url: &str) -> bool {
        icon(icons, id, PERSONAL, url).is_some()
    }

    fn icon(icons: &Icons, id: TabId, owner: Owner, url: &str) -> Option<String> {
        icons.key(id, url, |_| Some(owner)).map(str::to_owned)
    }

    fn reopened(icons: &Icons) -> Icons {
        Icons {
            kept: Icons::decode(&serde_json::to_vec(&icons.kept).unwrap()),
            ..Icons::default()
        }
    }

    const ONE: &[u8] = b"\x89PNG\r\n\x1a\none";
    const TWO: &[u8] = b"\x89PNG\r\n\x1a\ntwo";

    #[test]
    fn a_tab_shows_the_icon_of_the_site_it_is_on() {
        let mut icons = Icons::default();
        assert!(icons.set(4, PERSONAL, "https://a.test/one", Some(ONE), None));
        assert!(
            !icons.set(4, PERSONAL, "https://a.test/two", Some(ONE), None),
            "unchanged"
        );
        assert!(has(&icons, 4, "https://a.test/three"));
        assert!(!has(&icons, 4, "https://b.test/"), "left that site");
        // Two pages of one site may use different icons.
        assert!(icons.set(9, PERSONAL, "https://a.test/mail", Some(TWO), None));
        assert_ne!(
            icon(&icons, 4, PERSONAL, "https://a.test/"),
            icon(&icons, 9, PERSONAL, "https://a.test/mail")
        );
        // It changes when the page changes it.
        assert!(icons.set(9, PERSONAL, "https://a.test/mail", Some(ONE), None));
        assert_eq!(
            icon(&icons, 4, PERSONAL, "https://a.test/"),
            icon(&icons, 9, PERSONAL, "https://a.test/mail")
        );
    }

    #[test]
    fn a_closed_pin_has_the_icon_of_its_home_again() {
        const HOME: &str = "https://a.test/mail";
        for (elsewhere, bytes) in [
            ("https://a.test/500", None),
            ("https://a.test/calendar", Some(TWO)),
            ("https://b.test/", Some(TWO)),
        ] {
            let mut icons = Icons::default();
            icons.set(1, PERSONAL, HOME, Some(ONE), Some(HOME));
            let own = icon(&icons, 1, PERSONAL, HOME);
            assert!(!icons.go_home(1), "it never left");
            icons.set(1, PERSONAL, elsewhere, bytes, Some(HOME));
            icons.set(1, PERSONAL, "https://c.test/", Some(TWO), Some(HOME));
            if bytes.is_some() && elsewhere.starts_with("https://a.test/") {
                assert_ne!(icon(&icons, 1, PERSONAL, HOME), own, "a page elsewhere has its own");
            }
            // Also after floe was started again, and even if the site cache was cleared.
            let mut icons = reopened(&icons);
            icons.kept.sites.clear();
            assert!(icons.go_home(1));
            assert_eq!(icon(&icons, 1, PERSONAL, HOME), own, "{elsewhere}");
            assert!(!icons.go_home(1));
        }
        // The home itself has another icon now, or the pin another home.
        for home in [Some(HOME), None] {
            let mut icons = Icons::default();
            icons.set(1, PERSONAL, HOME, Some(ONE), Some(HOME));
            icons.set(1, PERSONAL, "https://b.test/", Some(TWO), Some(HOME));
            icons.set(1, PERSONAL, HOME, Some(TWO), home);
            assert!(!icons.go_home(1));
            icons.set(1, PERSONAL, "https://b.test/", Some(ONE), Some(HOME));
            assert!(icons.keep(|_| false) && !icons.go_home(1));
        }
    }

    #[test]
    fn a_site_is_known_before_its_page_loads_but_only_in_its_container() {
        let mut icons = Icons::default();
        icons.set(4, PERSONAL, "https://mail.test/#inbox", Some(ONE), None);
        assert!(has(&icons, 9, "https://mail.test/"), "a new tab");
        assert!(icon(&icons, 9, WORK, "https://mail.test/").is_none());
        assert!(icons.key(9, "https://mail.test/", |_| None).is_none());
        // A pin can come back from a restart with another number.
        let key = icon(&icons, 4, PERSONAL, "https://mail.test/");
        assert_eq!(
            icon(&reopened(&icons), 4, PERSONAL, "https://mail.test/"),
            key
        );
        assert!(icons.keep(|_| false));
        let icons = reopened(&icons);
        assert_eq!(icon(&icons, 1, PERSONAL, "https://mail.test/"), key);
        assert!(icon(&icons, 1, WORK, "https://mail.test/").is_none());
    }

    #[test]
    fn a_page_without_an_icon_falls_back_to_its_site() {
        let mut icons = Icons::default();
        icons.set(1, PERSONAL, "https://a.test/", Some(ONE), None);
        icons.set(2, PERSONAL, "https://a.test/odd", Some(TWO), None);
        assert!(icons.set(2, PERSONAL, "https://a.test/500", None, None));
        assert!(has(&icons, 2, "https://a.test/500"));
        icons.set(3, PERSONAL, "https://bare.test/", None, None);
        assert!(!has(&icons, 3, "https://bare.test/"), "it never had one");
    }

    #[test]
    fn an_icon_never_crosses_an_origin() {
        let mut icons = Icons::default();
        icons.set(1, PERSONAL, "https://a.test/", Some(ONE), None);
        icons.set(1, PERSONAL, "http://localhost:3000/", Some(TWO), None);
        for other in [
            "http://a.test/",
            "https://a.test:8443/",
            "https://sub.a.test/",
            "https://a.test.evil.test/",
            "https://user@a.test/",
            "http://localhost:5173/",
            "https://localhost:3000/",
            "about:blank",
            "floe:settings",
            "nonsense",
        ] {
            assert!(!has(&icons, 1, other) && !has(&icons, 2, other), "{other}");
            assert!(!same_site("https://a.test/", other), "{other}");
        }
        assert!(has(&icons, 2, "http://localhost:3000/deep"));
        assert!(!same_site("about:blank", "about:blank"));
        // Gmail changes its address while the icon is on its way.
        assert!(same_site(
            "https://mail.google.com/mail/u/0/#inbox",
            "https://mail.google.com/"
        ));
        // Nothing is learned from a site without https.
        assert!(!icons.set(5, PERSONAL, "http://plain.test/", Some(ONE), None));
    }

    #[test]
    fn clearing_a_container_forgets_its_sites_and_no_others() {
        let mut icons = Icons::default();
        icons.set(1, PERSONAL, "https://a.test/", Some(ONE), None);
        icons.set(2, WORK, "https://a.test/", Some(TWO), None);
        icons.kept.sites.retain(|known| known.owner != WORK);
        assert!(icon(&icons, 8, WORK, "https://a.test/").is_none());
        assert!(
            icon(&icons, 2, WORK, "https://a.test/").is_some(),
            "open tab"
        );
        assert!(has(&icons, 8, "https://a.test/"));
    }

    #[test]
    fn the_oldest_site_makes_room() {
        let mut icons = Icons::default();
        for i in 0..SITES {
            icons.set(1, PERSONAL, &format!("https://s{i}.test/"), Some(ONE), None);
        }
        icons.set(1, PERSONAL, "https://s0.test/", Some(ONE), None); // used again
        icons.set(1, PERSONAL, "https://new.test/", Some(ONE), None);
        assert_eq!(icons.kept.sites.len(), SITES);
        assert!(has(&icons, 2, "https://s0.test/") && has(&icons, 2, "https://new.test/"));
        assert!(!has(&icons, 2, "https://s1.test/"));
    }

    #[test]
    fn a_busy_icon_is_not_written_every_time() {
        let mut icons = Icons::default();
        assert!(icons.due().is_none());
        icons.set(1, PERSONAL, "https://a.test/", Some(ONE), None);
        assert!(icons.due().unwrap() <= Instant::now(), "the first at once");
        icons.dirty = false;
        icons.saved = Some(Instant::now());
        assert!(!icons.set(1, PERSONAL, "https://a.test/", Some(ONE), None));
        assert!(icons.due().is_none(), "nothing new");
        icons.set(1, PERSONAL, "https://a.test/", Some(TWO), None);
        assert!(icons.due().unwrap() > Instant::now() + PACE / 2);
    }

    #[test]
    fn starter_tabs_have_icons_before_they_load() {
        for (_, url) in floe::model::STARTER_TABS {
            assert!(has(&Icons::default(), 1, url), "{url}");
        }
        assert!(!has(&Icons::default(), 1, "about:blank"));
    }

    #[test]
    fn files_of_every_version_are_read() {
        let flat = br#"{"1":{"host":"a.test","data":"https://b.test/x.png"},"2":{"host":"a.test","data":"data:image/png;base64,AA"},"3":{"host":"a.test","data":"data:image/svg+xml;base64,AA"}}"#;
        let kept = Icons::decode(flat);
        assert_eq!(kept.tabs.keys().collect::<Vec<_>>(), [&2]);
        // One of a version that knows more than this one.
        let more =
            br#"{"tabs":{"2":{"host":"a.test","data":"data:image/png;base64,AA"}},"homes":{}}"#;
        assert_eq!(Icons::decode(more).tabs.len(), 1);
        for broken in [&b"nonsense"[..], b"", b"[]", b"null"] {
            let kept = Icons::decode(broken);
            assert!(kept.tabs.is_empty() && kept.homes.is_empty() && kept.sites.is_empty());
        }
    }

    #[test]
    fn each_picture_is_delivered_once() {
        let mut icons = Icons::default();
        icons.set(1, PERSONAL, "https://a.test/", Some(ONE), None);
        let deliver = |tabs: &[(TabId, &str)]| icons.deliver(tabs.iter().copied(), |_| Some(None));
        let tabs = [(1, "https://a.test/"), (2, "https://a.test/b")];
        assert_eq!(deliver(&tabs).matches("siteIcon").count(), 1);
        assert_eq!(deliver(&tabs), "");
        let key = icon(&icons, 1, PERSONAL, "https://a.test/").unwrap();
        assert_eq!(deliver(&[]), format!("window.siteIcon('{key}',null);"));
        assert_eq!(deliver(&tabs).matches("siteIcon").count(), 1);
    }

    #[test]
    fn suggestions_bring_their_own_pictures_to_each_view() {
        let mut icons = Icons::default();
        icons.set(1, WORK, "https://a.test/", Some(ONE), None);
        let urls = ["https://a.test/x", "https://none.test/", "https://a.test/y"];
        let offer = |view, owner| icons.offer(view, owner, urls.into_iter());
        let (script, keys) = offer(View::Palette, WORK);
        assert_eq!(script.matches("hitIcon").count(), 1);
        assert!(keys[0].is_some() && keys[0] == keys[2] && keys[1].is_none());
        assert_eq!(offer(View::Palette, WORK), (String::new(), keys.clone()));
        assert_eq!(offer(View::Chrome, WORK).0, script, "another document");
        assert_eq!(offer(View::Palette, PERSONAL).1, [None, None, None]);
        icons.renew(View::Palette);
        assert_eq!(offer(View::Palette, WORK).0, script, "it was made again");
    }

    #[test]
    fn decoded_icons_precompute_their_key() {
        let raw = format!(
            r#"{{"1":{{"host":"a.test","data":"data:image/png;base64,{}"}}}}"#,
            BASE64_STANDARD.encode(ONE)
        );
        let decoded = Icons::decode(raw.as_bytes());
        let expected = key(&decoded.tabs[&1].data);
        assert_eq!(decoded.tabs[&1].key, expected);
        let icons = Icons {
            kept: decoded,
            ..Icons::default()
        };
        assert_eq!(
            icon(&icons, 1, PERSONAL, "https://a.test/").as_deref(),
            Some(expected.as_str())
        );
    }
}
