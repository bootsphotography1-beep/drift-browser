//! The network. A request says nothing about who asks: no cookies, no version and
//! no number, only the name "floe" that GitHub wants to see.
use super::{
    manifest::{Keys, Manifest, Offer, LIMIT, SIGNATURE_LIMIT, TARGET},
    Reason, Result, Version, MANIFEST, REPOSITORY, SIGNATURE,
};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::Path,
    time::Duration,
};
use url::Url;

/// github.com answers every download with an address at one of the other two.
/// The last one has done so since 2025, and the one before it until then.
const HOSTS: [&str; 3] = [
    "github.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
];
const STEPS: usize = 4;

/// Where releases come from, and who signs them.
#[derive(Clone)]
pub struct Source {
    pub keys: Keys,
    /// A server on this computer that stands in for GitHub.
    #[cfg(any(test, debug_assertions))]
    pub stand_in: Option<Url>,
}

impl Source {
    /// A build for testing can look at a server on this computer instead. In a
    /// release build neither the key nor the address can be changed from outside.
    pub fn new() -> Self {
        #[cfg(debug_assertions)]
        if let (Ok(base), Ok(key)) = (
            std::env::var("FLOE_TEST_UPDATES"),
            std::env::var("FLOE_TEST_UPDATE_KEY"),
        ) {
            return Self {
                keys: Keys::read(&key),
                stand_in: Url::parse(&base).ok().filter(local),
            };
        }
        Self {
            keys: Keys::embedded(),
            #[cfg(any(test, debug_assertions))]
            stand_in: None,
        }
    }

    /// Whether this build looks for updates at all. Without a key it could not
    /// accept any, and a debug build is nobody's installed browser.
    pub fn ready(&self) -> bool {
        #[cfg(any(test, debug_assertions))]
        if self.stand_in.is_none() {
            return false;
        }
        super::ENABLED && !self.keys.is_empty() && !TARGET.is_empty()
    }

    fn address(&self, github: &str) -> Result<Url> {
        let url = Url::parse(github).map_err(|_| Reason::Malformed)?;
        #[cfg(any(test, debug_assertions))]
        if let Some(base) = &self.stand_in {
            return base.join(url.path()).map_err(|_| Reason::Malformed);
        }
        Ok(url)
    }

    fn allowed(&self, url: &Url) -> bool {
        #[cfg(any(test, debug_assertions))]
        if let Some(base) = &self.stand_in {
            return local(url) && url.port() == base.port();
        }
        pinned(url)
    }

    fn plain(&self) -> bool {
        #[cfg(any(test, debug_assertions))]
        return self.stand_in.is_some();
        #[cfg(not(any(test, debug_assertions)))]
        false
    }

    /// Ask for the latest release. Drafts and prereleases are never "latest".
    pub fn latest(&self) -> Result<Manifest> {
        Ok(self.signed("latest/download")?.0)
    }

    #[cfg(test)]
    pub fn check(&self, running: &Version) -> Result<Offer> {
        self.latest()?.offer(running, TARGET)
    }

    /// Bind the tag response to the full original offer, including its digest and expiry.
    pub fn list(
        &self,
        running: &Version,
        expected: &Offer,
        seen: impl FnOnce(Version),
    ) -> Result<(Vec<u8>, String)> {
        let (list, bytes, signature) = self.signed(&format!("download/v{}", expected.version))?;
        let version = list.version()?;
        if version != expected.version {
            seen(version);
            return Err(Reason::Mismatch);
        }
        if list.offer(running, TARGET)? != *expected {
            return Err(Reason::Mismatch);
        }
        Ok((bytes, signature))
    }

    fn signed(&self, place: &str) -> Result<(Manifest, Vec<u8>, String)> {
        let get = |name: &str, limit| {
            let url = format!("https://github.com/{REPOSITORY}/releases/{place}/{name}");
            self.small(&url, limit)
        };
        let bytes = get(MANIFEST, LIMIT)?;
        let signature =
            String::from_utf8(get(SIGNATURE, SIGNATURE_LIMIT)?).map_err(|_| Reason::Unsigned)?;
        let offer = Manifest::open(&self.keys, &bytes, &signature)?;
        Ok((offer, bytes, signature))
    }

    fn small(&self, url: &str, limit: u64) -> Result<Vec<u8>> {
        let mut reply = self.follow(url, Duration::from_secs(20))?;
        let body = reply.body_mut().with_config().limit(limit);
        body.read_to_vec().map_err(|e| match e {
            ureq::Error::BodyExceedsLimit(_) => Reason::Malformed,
            _ => Reason::Offline,
        })
    }

    /// Bring the file of `offer` to `path`, which must not exist. It is complete
    /// and the right one, or it is gone again.
    pub fn download(&self, offer: &Offer, path: &Path, mut tell: impl FnMut(u64)) -> Result<()> {
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(path).map_err(|_| Reason::Storage)?;
        let done = self.receive(offer, &mut file, &mut tell);
        drop(file);
        if done.is_err() {
            let _ = fs::remove_file(path);
        }
        done
    }

    fn receive(
        &self,
        offer: &Offer,
        file: &mut fs::File,
        tell: &mut impl FnMut(u64),
    ) -> Result<()> {
        // Long enough for a slow line, and still an end for one that hangs.
        let mut reply = self.follow(&offer.url(), Duration::from_secs(30 * 60))?;
        let size = offer.file.size;
        let mut body = reply.body_mut().with_config().limit(size + 1).reader();
        let (mut hash, mut got) = (Sha256::new(), 0);
        let mut part = vec![0; 64 * 1024];
        loop {
            let n = match body.read(&mut part) {
                Ok(0) => break,
                Ok(n) => n,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => return Err(Reason::Offline),
            };
            got += n as u64;
            // Not one byte more than was signed.
            if got > size {
                return Err(Reason::Mismatch);
            }
            hash.update(&part[..n]);
            file.write_all(&part[..n]).map_err(|_| Reason::Storage)?;
            tell(got);
        }
        if got < size {
            return Err(Reason::Offline);
        }
        if super::manifest::hex(&hash.finalize()) != offer.file.sha256 {
            return Err(Reason::Mismatch);
        }
        file.sync_all().map_err(|_| Reason::Storage)
    }

    /// Every step of a redirect is looked at before it is taken.
    fn follow(&self, url: &str, patience: Duration) -> Result<ureq::http::Response<ureq::Body>> {
        let agent = agent(self.plain(), patience);
        let mut url = self.address(url)?;
        for _ in 0..STEPS {
            if !self.allowed(&url) {
                return Err(Reason::Elsewhere);
            }
            let reply = (agent.get(url.as_str()).header("User-Agent", "floe").call())
                .map_err(|_| Reason::Offline)?;
            match reply.status().as_u16() {
                200 => return Ok(reply),
                301 | 302 | 303 | 307 | 308 => {
                    let to = reply.headers().get("location");
                    let to = to.and_then(|to| to.to_str().ok());
                    url = (to.and_then(|to| url.join(to).ok())).ok_or(Reason::Elsewhere)?;
                }
                // A release without a list, or no release at all.
                404 | 410 => return Err(Reason::Nothing),
                _ => return Err(Reason::Offline),
            }
        }
        Err(Reason::Elsewhere)
    }
}

impl Default for Source {
    fn default() -> Self {
        Self::new()
    }
}

/// HTTPS, one of the hosts, and nothing unusual in front of or behind its name.
pub fn pinned(url: &Url) -> bool {
    url.scheme() == "https"
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && url.host_str().is_some_and(|host| HOSTS.contains(&host))
}

#[cfg(any(test, debug_assertions))]
fn local(url: &Url) -> bool {
    url.scheme() == "http" && url.host_str() == Some("127.0.0.1")
}

fn agent(plain: bool, patience: Duration) -> ureq::Agent {
    use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
    ureq::Agent::config_builder()
        .tls_config(
            TlsConfig::builder()
                .provider(TlsProvider::NativeTls)
                .root_certs(RootCerts::PlatformVerifier)
                .use_sni(true)
                .disable_verification(false)
                .build(),
        )
        .https_only(!plain)
        // `follow` looks at every step.
        .max_redirects(0)
        .save_redirect_history(false)
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_recv_response(Some(Duration::from_secs(20)))
        .timeout_global(Some(patience))
        .http_status_as_error(false)
        .build()
        .into()
}
