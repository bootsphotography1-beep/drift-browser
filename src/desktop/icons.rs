//! Site icons for the tab list. Each tab keeps the icon its own page asked for,
//! saved beside the session, so a sleeping or restored tab still shows it.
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
};

/// Far above any real favicon. A page cannot fill the disk with one.
pub const LIMIT: usize = 256 * 1024;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Icon {
    host: String,
    /// A complete `data:` URL.
    data: String,
    #[serde(skip)]
    key: String,
}

/// What the file holds. Before pins had a home it was `tabs` alone.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    tabs: HashMap<TabId, Icon>,
    /// Of pins that are elsewhere: the icon they had at home.
    homes: HashMap<TabId, Icon>,
}

#[derive(Default)]
pub struct Icons {
    kept: Kept,
    /// Pictures the chrome already holds. State updates then carry only keys.
    sent: RefCell<HashSet<String>>,
}

/// Servers often mislabel icons, so the bytes decide. An error page is no icon.
fn mime(bytes: &[u8]) -> Option<&'static str> {
    Some(match bytes {
        [0x89, b'P', b'N', b'G', ..] => "image/png",
        [0, 0, 1, 0, ..] => "image/x-icon",
        [b'G', b'I', b'F', b'8', ..] => "image/gif",
        [0xff, 0xd8, 0xff, ..] => "image/jpeg",
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => "image/webp",
        _ => {
            let head = String::from_utf8_lossy(&bytes[..bytes.len().min(1024)]);
            let html = head.to_ascii_lowercase().contains("<html");
            (head.contains("<svg") && !html).then_some("image/svg+xml")?
        }
    })
}

#[cfg(any(target_os = "macos", test))]
pub fn favicon(page: &str) -> Option<Url> {
    let page = Url::parse(page).ok()?;
    if page.scheme() != "https" || !floe::address::permitted(&page) {
        return None;
    }
    page.join("/favicon.ico").ok()
}

fn encode(bytes: &[u8]) -> Option<String> {
    if bytes.len() > LIMIT {
        return None;
    }
    Some(format!(
        "data:{};base64,{}",
        mime(bytes)?,
        BASE64_STANDARD.encode(bytes)
    ))
}

/// The first run's tabs have icons before anything was ever loaded.
fn starter(host: &str) -> Option<(&'static str, &'static str)> {
    static ALL: LazyLock<[(&str, String, String); 3]> = LazyLock::new(|| {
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
        .map(|(host, png)| {
            let data = encode(png).unwrap_or_default();
            let k = key(&data);
            (host, data, k)
        })
    });
    ALL.iter()
        .find(|(name, _, _)| *name == host)
        .map(|(_, data, k)| (k.as_str(), data.as_str()))
}

fn host(url: &str) -> Option<String> {
    Url::parse(url).ok()?.host_str().map(str::to_owned)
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
        // The older file comes first: read as `Kept`, it would only seem empty.
        let mut kept = match serde_json::from_slice(bytes) {
            Ok(tabs) => Kept {
                tabs,
                ..Kept::default()
            },
            Err(_) => serde_json::from_slice(bytes).unwrap_or_default(),
        };
        for icons in [&mut kept.tabs, &mut kept.homes] {
            icons.retain(|_, icon| icon.data.starts_with("data:image/"));
            for icon in icons.values_mut() {
                icon.key = key(&icon.data);
            }
        }
        kept
    }

    pub fn save(&self) -> io::Result<()> {
        let Some(path) = path() else { return Ok(()) };
        super::local_profile()?.write(&path, &serde_json::to_vec(&self.kept)?)
    }

    /// Records what the page at `url` uses. `None` means it has no icon.
    /// A pin that has left its `home` gets the icon from there back when it is
    /// closed. Returns whether anything changed.
    pub fn set(&mut self, id: TabId, url: &str, bytes: Option<&[u8]>, home: Option<&str>) -> bool {
        if home.is_none_or(|home| home == url) {
            self.kept.homes.remove(&id);
        }
        let next = host(url).and_then(|host| {
            let data = encode(bytes?)?;
            Some((host, data))
        });
        let before = match (self.kept.tabs.get(&id), next) {
            (None, None) => return false,
            (Some(old), Some((host, data))) if old.host == host && old.data == data => {
                return false;
            }
            (_, Some((host, data))) => {
                let key = key(&data);
                self.kept.tabs.insert(id, Icon { host, data, key })
            }
            (_, None) => self.kept.tabs.remove(&id),
        };
        let left = home.filter(|home| *home != url).and_then(host);
        if let Some(icon) = before.filter(|icon| left.as_ref() == Some(&icon.host)) {
            self.kept.homes.entry(id).or_insert(icon);
        }
        true
    }

    /// The pin was closed. Returns whether that changed its icon.
    pub fn go_home(&mut self, id: TabId) -> bool {
        let Some(icon) = self.kept.homes.remove(&id) else {
            return false;
        };
        self.kept.tabs.insert(id, icon);
        true
    }

    /// Forgets closed tabs. Returns whether there were any.
    pub fn keep(&mut self, live: impl Fn(TabId) -> bool) -> bool {
        let Kept { tabs, homes } = &mut self.kept;
        let before = tabs.len() + homes.len();
        tabs.retain(|id, _| live(*id));
        homes.retain(|id, _| live(*id));
        before != tabs.len() + homes.len()
    }

    /// Never borrow a site icon from another profile.
    /// Returns `(key, data)`.
    fn find(&self, id: TabId, url: &str) -> Option<(&str, &str)> {
        let host = host(url)?;
        self.kept
            .tabs
            .get(&id)
            .filter(|icon| icon.host == host)
            .map(|icon| (icon.key.as_str(), icon.data.as_str()))
            .or_else(|| starter(&host))
    }

    pub fn key(&self, id: TabId, url: &str) -> Option<&str> {
        self.find(id, url).map(|(key, _)| key)
    }

    /// Keep both sides of the bridge bounded by the current tab lists.
    /// A revisited container can request a previously discarded icon again.
    pub fn deliver<'a>(&self, tabs: impl Iterator<Item = (TabId, &'a str)>) -> String {
        let mut sent = self.sent.borrow_mut();
        let mut live = HashSet::new();
        let mut script = String::new();
        for (key, data) in tabs.filter_map(|(id, url)| self.find(id, url)) {
            if !sent.contains(key) && !live.contains(key) {
                script += &format!("window.siteIcon('{key}',{});", serde_json::json!(data));
            }
            live.insert(key.to_owned());
        }
        for key in sent.difference(&live) {
            script += &format!("window.siteIcon('{key}',null);");
        }
        *sent = live;
        script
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

    fn has(icons: &Icons, id: TabId, url: &str) -> bool {
        icons.key(id, url).is_some()
    }

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\nown";
    const ICO: &[u8] = &[0, 0, 1, 0, 1, 0];

    #[test]
    fn a_tab_shows_the_icon_of_the_site_it_is_on() {
        let mut icons = Icons::default();
        assert!(icons.set(4, "https://a.test/one", Some(PNG), None));
        assert!(
            !icons.set(4, "https://a.test/two", Some(PNG), None),
            "unchanged"
        );
        assert!(has(&icons, 4, "https://a.test/three"));
        assert!(!has(&icons, 4, "https://b.test/"), "left that site");
        assert!(
            !has(&icons, 9, "https://a.test/"),
            "another tab may belong to a different profile"
        );
        // Two pages of one site may use different icons.
        assert!(icons.set(9, "https://a.test/mail", Some(ICO), None));
        assert_ne!(
            icons.key(4, "https://a.test/"),
            icons.key(9, "https://a.test/mail")
        );
        assert!(icons.set(4, "https://a.test/", None, None));
        assert!(icons.keep(|id| id != 9));
        assert!(!has(&icons, 4, "https://a.test/"));
    }

    #[test]
    fn a_closed_pin_has_the_icon_of_its_home_again() {
        const HOME: &str = "https://a.test/mail";
        for (elsewhere, bytes) in [
            ("https://a.test/500", None),
            ("https://a.test/calendar", Some(ICO)),
            ("https://b.test/", Some(ICO)),
        ] {
            let mut icons = Icons::default();
            icons.set(1, HOME, Some(PNG), Some(HOME));
            let own = icons.key(1, HOME);
            assert!(!icons.go_home(1), "it never left");
            icons.set(1, elsewhere, bytes, Some(HOME));
            icons.set(1, "https://c.test/", Some(ICO), Some(HOME));
            assert!(!has(&icons, 1, HOME), "a page elsewhere has its own");
            // Also after floe was started again.
            let file = serde_json::to_vec(&icons.kept).unwrap();
            icons.kept = Icons::decode(&file);
            assert!(icons.go_home(1));
            assert_eq!(icons.key(1, HOME), own, "{elsewhere}");
            assert!(!icons.go_home(1));
        }
        // The home itself has another icon now, or the pin another home.
        for home in [Some(HOME), None] {
            let mut icons = Icons::default();
            icons.set(1, HOME, Some(PNG), Some(HOME));
            icons.set(1, "https://b.test/", Some(ICO), Some(HOME));
            icons.set(1, HOME, Some(ICO), home);
            assert!(!icons.go_home(1));
            icons.set(1, "https://b.test/", Some(PNG), Some(HOME));
            assert!(icons.keep(|_| false) && !icons.go_home(1));
        }
    }

    #[test]
    fn favicon_never_copies_page_secrets_or_accepts_plaintext() {
        assert_eq!(
            favicon("https://site.test:8443/private?code=secret#token")
                .unwrap()
                .as_str(),
            "https://site.test:8443/favicon.ico"
        );
        for page in [
            "http://site.test",
            "https://u:p@site.test",
            "file:///tmp/a",
            "data:,x",
        ] {
            assert!(favicon(page).is_none());
        }
    }

    #[test]
    fn starter_tabs_have_icons_before_they_load() {
        for (_, url) in floe::model::STARTER_TABS {
            assert!(has(&Icons::default(), 1, url), "{url}");
        }
        assert!(!has(&Icons::default(), 1, "about:blank"));
    }

    #[test]
    fn only_pictures_are_kept() {
        assert_eq!(mime(PNG), Some("image/png"));
        assert_eq!(mime(ICO), Some("image/x-icon"));
        assert_eq!(mime(b"<?xml?><svg xmlns=''/>"), Some("image/svg+xml"));
        assert_eq!(mime(b"<!doctype html><HTML><svg>"), None);
        assert_eq!(mime(b""), None);
        assert!(encode(&vec![0x89; LIMIT + 1]).is_none());
        let file = br#"{"1":{"host":"a.test","data":"https://b.test/x.png"},"2":{"host":"a.test","data":"data:image/png;base64,AA"}}"#;
        assert_eq!(Icons::decode(file).tabs.len(), 1);
        assert!(Icons::decode(b"nonsense").tabs.is_empty());
        // Another version may leave a part out, or have one of its own.
        let icon = r#"{"2":{"host":"a.test","data":"data:image/png;base64,AA"}}"#;
        let file = format!(r#"{{"tabs":{icon},"others":{icon}}}"#);
        assert_eq!(Icons::decode(file.as_bytes()).tabs.len(), 1);
    }

    #[test]
    fn each_picture_is_delivered_once() {
        let mut icons = Icons::default();
        icons.set(1, "https://a.test/", Some(PNG), None);
        let tabs = || [(1, "https://a.test/"), (2, "https://a.test/b")].into_iter();
        assert_eq!(icons.deliver(tabs()).matches("siteIcon").count(), 1);
        assert_eq!(icons.deliver(tabs()), "");
        let key = icons.key(1, "https://a.test/").unwrap().to_owned();
        assert_eq!(
            icons.deliver(std::iter::empty()),
            format!("window.siteIcon('{key}',null);")
        );
        assert_eq!(icons.deliver(tabs()).matches("siteIcon").count(), 1);
    }

    #[test]
    fn decoded_icons_precompute_their_key() {
        let raw = format!(
            r#"{{"1":{{"host":"a.test","data":"data:image/png;base64,{}"}}}}"#,
            BASE64_STANDARD.encode(PNG)
        );
        let decoded = Icons::decode(raw.as_bytes());
        let expected = key(&decoded.tabs[&1].data);
        assert_eq!(decoded.tabs[&1].key, expected);
        let icons = Icons {
            kept: decoded,
            ..Icons::default()
        };
        assert_eq!(icons.key(1, "https://a.test/"), Some(expected.as_str()));
    }
}
