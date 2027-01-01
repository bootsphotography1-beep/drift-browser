use super::{Error, Result, Scope};
use url::{Host, Url};

/// No userinfo, opaque origins, public suffixes, single-label DNS or
/// alternate spellings with a trailing dot. IPs only match themselves.
#[derive(Clone, Eq, PartialEq)]
pub struct Origin {
    ascii: String,
    host: String,
    site: String,
}

impl Origin {
    pub fn parse(input: &str) -> Result<Self> {
        if input.len() > 8192
            || !input
                .get(..8)
                .is_some_and(|p| p.eq_ignore_ascii_case("https://"))
            || input[8..].starts_with('/')
            || input.contains('\\')
            || input.chars().any(char::is_control)
            || input.trim() != input
        {
            return Err(Error::UnsafeSite);
        }
        let url = Url::parse(input).map_err(|_| Error::UnsafeSite)?;
        if url.scheme() != "https" || !url.username().is_empty() || url.password().is_some() {
            return Err(Error::UnsafeSite);
        }
        let host = url.host_str().ok_or(Error::UnsafeSite)?;
        let site = match url.host() {
            Some(Host::Domain(name)) => {
                if name.len() > 253
                    || name.split('.').any(|part| {
                        part.is_empty()
                            || part.len() > 63
                            || part.starts_with('-')
                            || part.ends_with('-')
                            || !part.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
                    })
                {
                    return Err(Error::UnsafeSite);
                }
                psl::domain_str(name).ok_or(Error::UnsafeSite)?
            }
            Some(_) => host,
            None => return Err(Error::UnsafeSite),
        };
        Ok(Self {
            ascii: url.origin().ascii_serialization(),
            host: host.into(),
            site: site.into(),
        })
    }

    pub fn as_str(&self) -> &str {
        &self.ascii
    }

    /// Only for authenticated v1 records. A later PSL or URL library can
    /// retire a previously valid host. Keep its exact AAD and display name
    /// for management, but never construct a live Target from this path.
    pub(super) fn stored(ascii: &str) -> Result<Self> {
        // Legacy CSV imports can include HTTP or loopback accounts. Preserve
        // them for recovery and management, never as an eligible fill target.
        let authority = ascii
            .strip_prefix("https://")
            .or_else(|| ascii.strip_prefix("http://"))
            .ok_or(Error::Corrupt)?;
        if authority.is_empty()
            || authority.len() > 260
            || !authority
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b".-:[]".contains(&b))
        {
            return Err(Error::Corrupt);
        }
        if let Ok(live) = Self::parse(ascii) {
            if live.as_str() == ascii {
                return Ok(live);
            }
        }
        Ok(Self {
            ascii: ascii.into(),
            host: authority.into(),
            site: String::new(),
        })
    }

    pub fn eligible(&self) -> bool {
        !self.site.is_empty()
    }

    pub fn matches(&self, other: &Self) -> bool {
        self.eligible()
            && self.site == other.site
            && self.host == other.host
            && self.ascii == other.ascii
    }

    /// Conservative signal for chrome. Even a false negative can never grant a fill.
    pub fn warns_about(&self, saved: &Self) -> bool {
        self.is_idn()
            || (saved.eligible()
                && self.site != saved.site
                && (near(self.site.as_bytes(), saved.site.as_bytes())
                    || self.host.contains(&format!("{}.", saved.site))
                    || self.site.split('.').next() == saved.site.split('.').next()))
    }

    pub fn is_idn(&self) -> bool {
        self.host.split('.').any(|label| label.starts_with("xn--"))
    }
}

// One ASCII edit or an adjacent transposition. Inputs are bounded DNS names.
fn near(a: &[u8], b: &[u8]) -> bool {
    if a.len() > b.len() {
        return near(b, a);
    }
    if b.len() - a.len() > 1 {
        return false;
    }
    let i = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    if a.len() < b.len() {
        return a[i..] == b[i + 1..];
    }
    i == a.len()
        || a[i + 1..] == b[i + 1..]
        || (i + 1 < a.len() && a[i] == b[i + 1] && b[i] == a[i + 1] && a[i + 2..] == b[i + 2..])
}

/// Host facts, never an IPC payload. The document and form identities must
/// change on replacement. Resolve every action (including submit overrides)
/// against the document base URL before constructing this value.
pub struct Frame<'a> {
    pub scope: Scope,
    pub tab: u64,
    pub document: u64,
    pub form: u64,
    pub visible_secure_main_frame: bool,
    pub committed: &'a str,
    pub sender: &'a str,
    pub actions: &'a [&'a str],
}

#[derive(Clone, PartialEq, Eq)]
pub struct Target {
    pub(super) scope: Scope,
    pub(super) tab: u64,
    document: u64,
    form: u64,
    pub(super) origin: Origin,
}

impl Target {
    pub fn check(frame: Frame<'_>) -> Result<Self> {
        let origin = Origin::parse(frame.committed)?;
        if !frame.visible_secure_main_frame
            || frame.actions.is_empty()
            || frame.actions.len() > 64
            || !origin.matches(&Origin::parse(frame.sender)?)
            || frame
                .actions
                .iter()
                .any(|action| !Origin::parse(action).is_ok_and(|o| o.matches(&origin)))
        {
            return Err(Error::UnsafeSite);
        }
        Ok(Self {
            scope: frame.scope,
            tab: frame.tab,
            document: frame.document,
            form: frame.form,
            origin,
        })
    }

    pub fn origin(&self) -> &Origin {
        &self.origin
    }
}
