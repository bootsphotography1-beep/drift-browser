//! Reads sign-ins out of the file in which WebKit keeps its cookies. Safari's file
//! has this form too. `read` takes those of one site and nothing about any other.
//! `read_all` takes those of every site that seems to have signed somebody in.
//! Both only look at bytes in memory. Neither opens, writes or logs anything.
//!
//! Apple does not document the format. `tests/fixtures/webkit.binarycookies` was
//! written by WebKit on macOS 27 for a local page. Anything that does not fit is
//! left out, so a new format brings back fewer cookies and never wrong ones.
use crate::address;
use std::collections::HashSet;
use url::{Host, Url};
use zeroize::Zeroizing;

/// More than any browser keeps. WebKit's own limit is far below this.
pub const MAX_BYTES: u64 = 32 << 20;

/// A site by the Public Suffix List: `github.com` with everything below it. A
/// host without a registrable domain stands for itself alone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Site {
    host: String,
    /// Hosts below it belong to it as well.
    wide: bool,
}

impl Site {
    pub fn of(url: &Url) -> Option<Self> {
        if !address::permitted(url) {
            return None;
        }
        Self::named(url.host_str()?)
    }

    /// The site that a host belongs to.
    pub fn named(host: &str) -> Option<Self> {
        let Host::Domain(name) = &Host::parse(host).ok()? else {
            let host = host.to_owned();
            return Some(Self { host, wide: false });
        };
        if let Some(host) = psl::domain_str(name) {
            let host = host.to_owned();
            return Some(Self { host, wide: true });
        }
        // `github.io` belongs to everybody under it. `localhost` is on no list.
        let shared = psl::suffix(name.as_bytes()).is_some_and(|s| s.is_known());
        let host = name.clone();
        (!shared).then_some(Self { host, wide: false })
    }

    pub fn name(&self) -> &str {
        &self.host
    }

    /// `domain` as a cookie has it, with or without the dot in front. What is below
    /// the site can be a site of its own: `a.pro.typeform.com` is not `typeform.com`.
    fn holds(&self, domain: &str) -> bool {
        let domain = domain.strip_prefix('.').unwrap_or(domain);
        if domain.eq_ignore_ascii_case(&self.host) {
            return true;
        }
        self.wide && psl::domain_str(&domain.to_ascii_lowercase()) == Some(&self.host)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SameSite {
    Lax,
    Strict,
}

pub struct Cookie {
    /// The site that it belongs to, as `Site::name` has it.
    pub site: String,
    pub name: String,
    pub value: Zeroizing<String>,
    pub domain: String,
    pub path: String,
    pub secure: bool,
    pub http_only: bool,
    pub same_site: Option<SameSite>,
    /// In seconds since 1970.
    pub expires: f64,
    /// When the site set it, on the same scale.
    pub made: f64,
}

/// The cookies of one site. `now` is in seconds since 1970. `None` if this is no
/// such file.
pub fn read(bytes: &[u8], site: &Site, now: f64) -> Option<Vec<Cookie>> {
    scan(bytes, now, |domain| {
        site.holds(domain).then(|| site.name().to_owned())
    })
}

/// Set for everybody by the services in front of a site, to tell people from robots
/// or to find the same server again. Scripts cannot read them either, but nobody is
/// signed in with one.
const NO_SESSION: [&str; 17] = [
    "__cf_bm",
    "_cfuvid",
    "__cfruid",
    "__cflb",
    "cf_clearance",
    "_abck",
    "ak_bmsc",
    "bm_sv",
    "bm_sz",
    "bm_mi",
    "datadome",
    "AWSALB",
    "AWSALBCORS",
    "AWSALBTG",
    "AWSALBTGCORS",
    "ARRAffinity",
    "ARRAffinitySameSite",
];

/// Whether somebody may be signed in with it. Only the site knows for sure.
fn may_sign_in(cookie: &Cookie) -> bool {
    let name = &*cookie.name;
    cookie.http_only
        && !NO_SESSION.contains(&name)
        && !["incap_ses_", "visid_incap_", "nlbi_"]
            .iter()
            .any(|start| name.starts_with(start))
}

/// The cookies of every site that seems to have signed somebody in: it has at least
/// one that scripts cannot read, as a session has. Whoever only counts visits or
/// remembers a language is left out, and so is every host that `skip` names.
pub fn read_all(bytes: &[u8], now: f64, skip: impl Fn(&str) -> bool) -> Option<Vec<Cookie>> {
    let mut all = scan(bytes, now, |domain| {
        let host = domain.strip_prefix('.').unwrap_or(domain);
        let host = host.to_ascii_lowercase();
        let site = Site::named(&host).filter(|site| site.holds(&host))?;
        (!skip(&host)).then(|| site.name().to_owned())
    })?;
    let signed_in: HashSet<_> = sites(&all).into_iter().collect();
    all.retain(|c| signed_in.contains(&c.site));
    Some(all)
}

/// The sites that somebody seems to be signed in to, the latest first.
pub fn sites<'a>(cookies: impl IntoIterator<Item = &'a Cookie>) -> Vec<String> {
    let mut all: Vec<_> = (cookies.into_iter()).filter(|c| may_sign_in(c)).collect();
    all.sort_by(|a, b| b.made.total_cmp(&a.made).then_with(|| a.site.cmp(&b.site)));
    let mut seen = HashSet::new();
    (all.iter().filter(|c| seen.insert(&*c.site)))
        .map(|c| c.site.clone())
        .collect()
}

/// `whose` says which site a domain belongs to, or that it is none to look at.
fn scan(bytes: &[u8], now: f64, whose: impl Fn(&str) -> Option<String>) -> Option<Vec<Cookie>> {
    let rest = bytes.strip_prefix(b"cook")?;
    let count = u32::from_be_bytes(*rest.first_chunk()?) as usize;
    let sizes = rest.get(4..)?;
    let mut start = 8usize.checked_add(count.checked_mul(4)?)?;
    let mut all = Vec::new();
    // Every cookie has bytes of its own, so all of them fit into the file once. A
    // file that points at the same ones again and again is given up here.
    let mut left = bytes.len();
    for size in sizes.as_chunks::<4>().0.iter().take(count) {
        let size = u32::from_be_bytes(*size) as usize;
        let end = start.checked_add(size)?;
        let Some(page) = bytes.get(start..end) else {
            break;
        };
        start = end;
        let count = number(page, 4).unwrap_or(0);
        let places = page.get(8..).unwrap_or_default().as_chunks::<4>().0;
        for at in places.iter().take(count) {
            let at = u32::from_le_bytes(*at) as usize;
            let Some(row) = row(page, at) else {
                continue;
            };
            let Some(rest) = left.checked_sub(row.len()) else {
                return Some(all);
            };
            left = rest;
            all.extend(cookie(row, now, &whose));
        }
    }
    Some(all)
}

fn number(bytes: &[u8], at: usize) -> Option<usize> {
    let four = bytes.get(at..)?.first_chunk()?;
    Some(u32::from_le_bytes(*four) as usize)
}

const SECURE: usize = 1;
const HTTP_ONLY: usize = 4;
/// Two bits that count only if the third is set as well.
const SAME_SITE: usize = 0x38;
const LAX: usize = 0x28;
const STRICT: usize = 0x38;
/// From 1970 to 2001, where Apple's time begins.
const EPOCH: f64 = 978_307_200.;

fn row(page: &[u8], at: usize) -> Option<&[u8]> {
    page.get(at..at.checked_add(number(page, at)?)?)
}

fn cookie(row: &[u8], now: f64, whose: impl Fn(&str) -> Option<String>) -> Option<Cookie> {
    let text = |place: usize| {
        let from = row.get(number(row, place)?..)?;
        let end = from.iter().position(|b| *b == 0)?;
        std::str::from_utf8(&from[..end]).ok()
    };
    // First of all, so that nothing else of another site is even looked at.
    let domain = text(16)?;
    let site = whose(domain)?;
    // It counts only inside another site, and the store cannot be told which.
    if row.windows(16).any(|w| w == b"StoragePartition") {
        return None;
    }
    let time = |place: usize| Some(f64::from_le_bytes(*row.get(place..)?.first_chunk()?) + EPOCH);
    let expires = time(40)?;
    if !expires.is_finite() || expires <= now {
        return None;
    }
    let clean = |s: &str| !s.chars().any(|c| c.is_control() || c == ';');
    let name = text(20).filter(|n| !n.is_empty() && clean(n) && !n.contains(['=', ' ']))?;
    let path = text(24).filter(|p| p.starts_with('/') && clean(p))?;
    let value = text(28).filter(|v| clean(v))?;
    let flags = number(row, 8)?;
    Some(Cookie {
        site,
        name: name.to_owned(),
        value: Zeroizing::new(value.to_owned()),
        domain: domain.to_owned(),
        path: path.to_owned(),
        secure: flags & SECURE != 0,
        http_only: flags & HTTP_ONLY != 0,
        same_site: match flags & SAME_SITE {
            LAX => Some(SameSite::Lax),
            STRICT => Some(SameSite::Strict),
            _ => None,
        },
        expires,
        made: time(48)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const REAL: &[u8] = include_bytes!("../tests/fixtures/webkit.binarycookies");
    /// When the file was written, 2026-12-30.
    const THEN: f64 = 1_798_649_080.;

    fn site(url: &str) -> Site {
        Site::of(&Url::parse(url).unwrap()).unwrap()
    }

    /// One page with these cookies: domain, name, flags, and seconds from `THEN`.
    fn file(cookies: &[(&str, &str, u32, f64)]) -> Vec<u8> {
        let mut page = vec![0, 0, 1, 0];
        page.extend((cookies.len() as u32).to_le_bytes());
        let mut at = 12 + 4 * cookies.len();
        let mut rows = Vec::new();
        for (domain, name, flags, left) in cookies {
            let mut row = Vec::new();
            let texts = [domain, name, "/", "fixture-value"];
            let size = 56 + texts.iter().map(|t| t.len() + 1).sum::<usize>();
            for n in [size as u32, 0, *flags, 0] {
                row.extend(n.to_le_bytes());
            }
            let mut start = 56;
            for text in texts {
                row.extend((start as u32).to_le_bytes());
                start += text.len() + 1;
            }
            row.extend([0; 8]);
            row.extend((THEN + left - 978_307_200.).to_le_bytes());
            row.extend((THEN - 978_307_200.).to_le_bytes());
            for text in texts {
                row.extend(text.as_bytes());
                row.push(0);
            }
            page.extend((at as u32).to_le_bytes());
            at += row.len();
            rows.extend(row);
        }
        page.extend([0; 4]);
        page.extend(rows);
        let mut all = b"cook\0\0\0\x01".to_vec();
        all.extend((page.len() as u32).to_be_bytes());
        all.extend(page);
        all
    }

    const HTTP: u32 = HTTP_ONLY as u32;

    fn all(bytes: &[u8]) -> Vec<Cookie> {
        read_all(bytes, THEN, |host| host.ends_with("tracker.test")).unwrap()
    }

    fn names(bytes: &[u8], url: &str) -> Vec<String> {
        let all = read(bytes, &site(url), THEN).unwrap();
        all.iter()
            .map(|c| format!("{} {}", c.domain, c.name))
            .collect()
    }

    #[test]
    fn what_webkit_wrote_is_read_with_its_rules() {
        let all = read(REAL, &site("http://localhost:18473/"), THEN).unwrap();
        let seen: Vec<_> = (all.iter())
            .map(|c| (&*c.name, c.secure, c.http_only, c.same_site, &*c.path))
            .collect();
        assert_eq!(
            seen,
            [
                ("plain", false, false, None, "/"),
                ("httponly", false, true, None, "/"),
                ("lax", false, false, Some(SameSite::Lax), "/"),
                ("strict", false, false, Some(SameSite::Strict), "/"),
                ("none", true, false, None, "/"),
                ("secure", true, false, None, "/"),
                ("path", false, false, None, "/deep"),
                // "session" is not in the file at all, and "part" belongs to one
                // site inside another, which a cookie store cannot be told.
            ]
        );
        for c in &all {
            assert_eq!((&*c.domain, &**c.value), ("localhost", "1"));
            assert!((c.expires - THEN - 99_999.).abs() < 60., "{}", c.expires);
        }
    }

    #[test]
    fn a_site_ends_at_its_registrable_domain() {
        for (url, name) in [
            ("https://github.com/login", "github.com"),
            ("https://accounts.google.com/v3/signin", "google.com"),
            ("https://login.yahoo.co.jp/", "yahoo.co.jp"),
            ("https://alice.github.io/", "alice.github.io"),
            ("http://localhost:8000/", "localhost"),
            ("http://127.0.0.1:8000/", "127.0.0.1"),
        ] {
            assert_eq!(site(url).name(), name);
        }
        // Nothing to bring back to, or a place that anybody could be behind.
        for url in [
            "about:blank",
            "file:///a",
            "https://github.io/",
            "https://co.uk/",
        ] {
            assert_eq!(Site::of(&Url::parse(url).unwrap()), None, "{url}");
        }
    }

    #[test]
    fn only_the_cookies_of_the_site_are_read() {
        let jar = file(&[
            ("github.com", "host", 0, 60.),
            (".github.com", "wide", 0, 60.),
            ("gist.github.com", "below", 0, 60.),
            ("GitHub.com", "case", 0, 60.),
            ("notgithub.com", "alike", 0, 60.),
            ("github.com.evil.test", "suffix", 0, 60.),
            (".com", "public", 0, 60.),
            ("", "nobody", 0, 60.),
            ("google.com", "other", 0, 60.),
        ]);
        assert_eq!(
            names(&jar, "https://github.com/login"),
            [
                "github.com host",
                ".github.com wide",
                "gist.github.com below",
                "GitHub.com case"
            ]
        );
        let jar = file(&[
            ("alice.github.io", "own", 0, 60.),
            ("bob.github.io", "neighbour", 0, 60.),
            ("github.io", "above", 0, 60.),
            ("a.localhost", "below", 0, 60.),
        ]);
        assert_eq!(
            names(&jar, "https://alice.github.io/"),
            ["alice.github.io own"]
        );
        assert!(names(&jar, "http://localhost/").is_empty());
        // `pro.typeform.com` is a public suffix of its own, below the site.
        let jar = file(&[
            ("admin.typeform.com", "own", 0, 60.),
            ("customer.pro.typeform.com", "customer", 0, 60.),
            (".pro.typeform.com", "suffix", 0, 60.),
        ]);
        assert_eq!(
            names(&jar, "https://admin.typeform.com/"),
            ["admin.typeform.com own"]
        );
        assert_eq!(
            names(&jar, "https://customer.pro.typeform.com/"),
            ["customer.pro.typeform.com customer"]
        );
    }

    #[test]
    fn every_site_that_signed_somebody_in_comes_with_all_it_needs() {
        let jar = file(&[
            (".github.com", "session", HTTP, 60.),
            ("github.com", "theme", 0, 60.),
            ("Accounts.Google.com", "sid", HTTP | SECURE as u32, 60.),
            (".google.com", "language", 0, 60.),
            ("news.example.org", "visits", 0, 60.),
            ("alice.github.io", "own", HTTP, 60.),
            ("customer.pro.typeform.com", "own", HTTP, 60.),
            ("localhost", "own", HTTP, 60.),
            ("127.0.0.1", "own", HTTP, 60.),
        ]);
        let found = all(&jar);
        let seen: Vec<_> = found.iter().map(|c| (&*c.site, &*c.name)).collect();
        assert_eq!(
            seen,
            [
                ("github.com", "session"),
                ("github.com", "theme"),
                ("google.com", "sid"),
                ("google.com", "language"),
                ("alice.github.io", "own"),
                ("customer.pro.typeform.com", "own"),
                ("localhost", "own"),
                ("127.0.0.1", "own"),
            ]
        );
        assert_eq!(sites(&found).len(), 6);
        // One that only ever counts visits is no sign-in.
        assert!(!sites(&found).contains(&"example.org".to_owned()));
    }

    #[test]
    fn what_nobody_wants_or_nobody_owns_stays_behind() {
        let jar = file(&[
            ("tracker.test", "id", HTTP, 60.),
            (".ads.tracker.test", "id", HTTP, 60.),
            // A cookie for everybody under a public suffix, and names that are none.
            (".com", "id", HTTP, 60.),
            ("github.io", "id", HTTP, 60.),
            ("", "id", HTTP, 60.),
            (".", "id", HTTP, 60.),
            ("a b.test", "id", HTTP, 60.),
            // Signed out by now, so what is left of the site is no sign-in.
            ("old.test", "session", HTTP, -1.),
            ("old.test", "theme", 0, 60.),
            // Set for everybody who comes by.
            ("shop.test", "__cf_bm", HTTP, 60.),
            ("shop.test", "visid_incap_42", HTTP, 60.),
            ("shop.test", "basket", 0, 60.),
        ]);
        let left: Vec<_> = all(&jar).iter().map(|c| c.domain.clone()).collect();
        assert!(left.is_empty(), "{left:?}");
        assert!(sites(&all(&jar)).is_empty());
        assert!(read_all(b"SQLite format 3\0", THEN, |_| false).is_none());
        assert!(read_all(b"cook\0\0\0\0", THEN, |_| false)
            .unwrap()
            .is_empty());
    }

    #[test]
    fn the_latest_sign_in_is_named_first() {
        let mut found = all(&file(&[
            ("a.test", "s", HTTP, 60.),
            ("b.test", "s", HTTP, 60.),
            ("b.test", "t", HTTP, 60.),
            ("c.test", "s", HTTP, 60.),
        ]));
        for (cookie, made) in found.iter_mut().zip([1., 2., 9., 5.]) {
            cookie.made = made;
        }
        assert_eq!(sites(&found), ["b.test", "c.test", "a.test"]);
        // A time that is none does not upset the order of the rest.
        found[0].made = f64::NAN;
        assert_eq!(sites(&found).len(), 3);
    }

    #[test]
    fn what_webkit_wrote_is_read_whole_as_well() {
        let found = all(REAL);
        assert_eq!(sites(&found), ["localhost"]);
        assert_eq!(
            found.len(),
            7,
            "all but the session cookie and the partitioned one"
        );
        assert!(found.iter().all(|c| (c.made - THEN).abs() < 3600.));
    }

    /// Many places that all point at one cookie would take hours and all memory.
    #[test]
    fn a_file_yields_no_more_than_it_holds() {
        const TIMES: usize = 1000;
        let one = file(&[("a.test", "a", 0, 60.)]);
        let row = &one[12 + 16..];
        let mut page = vec![0, 0, 1, 0];
        page.extend((TIMES as u32).to_le_bytes());
        for _ in 0..TIMES {
            page.extend((8 + 4 * TIMES as u32).to_le_bytes());
        }
        page.extend(row);
        let mut all = b"cook\0\0\0\x01".to_vec();
        all.extend((page.len() as u32).to_be_bytes());
        all.extend(&page);
        let count = names(&all, "https://a.test/").len();
        assert!((1..=all.len() / row.len()).contains(&count), "{count}");
    }

    #[test]
    fn a_cookie_that_has_run_out_stays_behind() {
        let jar = file(&[("a.test", "old", 0, -1.), ("a.test", "new", 0, 1.)]);
        assert_eq!(names(&jar, "https://a.test/"), ["a.test new"]);
        for wrong in [f64::NAN, f64::INFINITY] {
            assert!(names(&file(&[("a.test", "odd", 0, wrong)]), "https://a.test/").is_empty());
        }
    }

    #[test]
    fn a_damaged_file_is_never_followed() {
        let at = site("http://localhost/");
        assert!(read(b"", &at, THEN).is_none());
        assert!(read(b"SQLite format 3\0", &at, THEN).is_none());
        for end in 0..REAL.len() {
            let _ = read(&REAL[..end], &at, THEN);
            let _ = read_all(&REAL[..end], THEN, |_| false);
        }
        for place in 0..REAL.len() {
            for value in [0, 1, 0x7f, 0xff] {
                let mut torn = REAL.to_vec();
                torn[place] = value;
                for cookie in read_all(&torn, THEN, |_| false).unwrap_or_default() {
                    let site = Site::named(&cookie.site).unwrap();
                    assert!(site.holds(&cookie.domain));
                }
                for cookie in read(&torn, &at, THEN).unwrap_or_default() {
                    assert_eq!(
                        cookie.domain.trim_start_matches('.').to_lowercase(),
                        "localhost"
                    );
                }
            }
        }
        // A header that claims four billion pages.
        assert!(read(b"cook\xff\xff\xff\xff", &at, THEN).is_none_or(|all| all.is_empty()));
    }

    #[test]
    fn text_that_could_become_another_cookie_is_refused() {
        for name in ["a;b", "a\nb", "a b", "a=b", ""] {
            assert!(names(&file(&[("a.test", name, 0, 60.)]), "https://a.test/").is_empty());
        }
    }
}
