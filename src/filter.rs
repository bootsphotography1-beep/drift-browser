//! Compact HTTP(S) domain-suffix blocking.
//!
//! Supported list syntax, one rule per line:
//! - `||example.com^` blocks `example.com` and its subdomains.
//! - `@@||example.com^` exempts that host and its subdomains.
//! - Blank lines and lines starting with `!` or `#` are ignored.
//!
//! Hosts must be ASCII DNS names (punycode for international names), not IP
//! literals. Paths, wildcards, options, inline comments, and all other ABP
//! syntax are unsupported and skipped. Exceptions always win, regardless of
//! list order. A single trailing DNS root dot and letter case are ignored.
//!
//! [`Filter::blocks`] parses with `url::Url`, so URL credentials cannot be
//! mistaken for the host; invalid and non-HTTP(S) URLs are not blocked.
//! [`Filter::webkit_rules`] emits WebKit regex rules, with every block before
//! every `ignore-previous-rules` exception to preserve that precedence.
//!
//! Only third-party loads are eligible. Top-page exceptions also suppress
//! cosmetic hiding. Cleartext protection is independent and always runs last.

use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    collections::{BTreeSet, HashSet},
    path::Path,
};
use url::Url;

#[derive(Clone, Debug, Eq, PartialEq)]
struct Rule {
    host: String,
    exception: bool,
}

/// Narrow, vendor-specific ad slots. Avoid generic names like .banner and .ad.
pub const SLOTS: &str = "ins.adsbygoogle, div[id^='div-gpt-ad-'], iframe[id^='google_ads_iframe_']";

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Policy {
    pub enabled: bool,
    pub paused: BTreeSet<String>,
}

impl Default for Policy {
    fn default() -> Self {
        Self {
            enabled: true,
            paused: BTreeSet::new(),
        }
    }
}

impl Policy {
    pub fn load(path: &Path) -> Self {
        crate::profile::read(path, 1024 * 1024)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Self>(&bytes).ok())
            .filter(|p| p.paused.iter().all(|h| valid_site(h)))
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let bytes = serde_json::to_vec(self)?;
        if bytes.len() > 1024 * 1024 || !self.paused.iter().all(|h| valid_site(h)) {
            return Err(std::io::Error::other("Invalid site exceptions"));
        }
        crate::profile::write(path, &bytes)
    }
}

fn valid_site(host: &str) -> bool {
    valid_hostname(host)
        || host.parse::<std::net::Ipv4Addr>().is_ok()
        || host
            .strip_prefix('[')
            .and_then(|h| h.strip_suffix(']'))
            .is_some_and(|h| h.parse::<std::net::Ipv6Addr>().is_ok())
}

/// Store only the exact canonical host, never a path, port, login or query.
pub fn site(url: &str) -> Option<String> {
    let url = Url::parse(url).ok()?;
    let host = http_host(&url)?;
    valid_site(host).then(|| host.to_owned())
}

fn http_host(url: &Url) -> Option<&str> {
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    let host = url.host_str()?;
    let host = host.strip_suffix('.').unwrap_or(host);
    (!host.is_empty() && !host.starts_with('.') && !host.contains("..")).then_some(host)
}

/// The compiled-in list uses only single-label public suffixes for blocked
/// hosts. Compare the owning domain, including for a vendor's sibling CDNs.
fn owner(host: &str) -> &str {
    host.rmatch_indices('.')
        .nth(1)
        .map_or(host, |(i, _)| &host[i + 1..])
}

#[derive(Clone, Debug)]
pub struct Filter {
    rules: Vec<Rule>,
    blocked: HashSet<String>,
    exempt: HashSet<String>,
}

fn matches(mut host: &str, set: &HashSet<String>) -> bool {
    loop {
        if set.contains(host) {
            return true;
        }
        let Some((_, next)) = host.split_once('.') else {
            return false;
        };
        host = next;
    }
}

impl Default for Filter {
    fn default() -> Self {
        Self::parse(include_str!("../assets/blocklist.txt"))
    }
}

impl Filter {
    /// Parses the supported ABP subset, silently skipping all other lines.
    pub fn parse(list: &str) -> Self {
        let rules: Vec<_> = list.lines().filter_map(parse_rule).collect();
        let hosts = |exception| {
            rules
                .iter()
                .filter(|r| r.exception == exception)
                .map(|r| r.host.clone())
                .collect()
        };
        Self {
            blocked: hosts(false),
            exempt: hosts(true),
            rules,
        }
    }

    pub fn exempt(&self, host: &str) -> bool {
        matches(host, &self.exempt)
    }

    pub fn active(&self, top: &str, policy: &Policy) -> bool {
        policy.enabled && !policy.paused.contains(top) && !self.exempt(top)
    }

    pub fn blocks(&self, url: &str) -> bool {
        Url::parse(url).is_ok_and(|url| {
            http_host(&url).is_some_and(|host| matches(host, &self.blocked) && !self.exempt(host))
        })
    }

    /// Ask the native view for its top URL only on a candidate hit.
    pub fn blocks_request(
        &self,
        url: &str,
        policy: &Policy,
        top_url: impl FnOnce() -> Option<String>,
    ) -> bool {
        if !policy.enabled {
            return false;
        }
        let Ok(url) = Url::parse(url) else {
            return false;
        };
        let Some(host) = http_host(&url) else {
            return false;
        };
        if !matches(host, &self.blocked) || self.exempt(host) {
            return false;
        }
        let Some(top) = top_url().and_then(|url| site(&url)) else {
            return false;
        };
        self.active(&top, policy) && !host_matches(&top, owner(host))
    }

    pub fn webkit_rules(&self) -> String {
        self.webkit_policy(&Policy::default())
    }

    pub fn webkit_policy(&self, policy: &Policy) -> String {
        let mut output = Vec::with_capacity(self.rules.len() + 10);
        if policy.enabled {
            for exception in [false, true] {
                for rule in self.rules.iter().filter(|rule| rule.exception == exception) {
                    let action = if exception {
                        "ignore-previous-rules"
                    } else {
                        "block"
                    };
                    let mut trigger = json!({
                        "url-filter": webkit_pattern(&rule.host),
                        "url-filter-is-case-sensitive": false
                    });
                    if !exception {
                        trigger["load-type"] = json!(["third-party"]);
                    }
                    output.push(json!({
                        "trigger": trigger,
                        "action": { "type": action }
                    }));
                }
            }
            output.push(json!({
                "trigger": {"url-filter": "^https?://"},
                "action": {"type":"css-display-none", "selector":SLOTS}
            }));
            let mut bypass: Vec<_> = self
                .rules
                .iter()
                .filter(|r| r.exception)
                .map(|r| webkit_pattern(&r.host))
                .collect();
            bypass.extend(policy.paused.iter().map(|host| {
                let host = host
                    .replace('.', "\\.")
                    .replace('[', "\\[")
                    .replace(']', "\\]");
                format!(r"^https?://([^/?#@]*@)?{host}\.?(:[0-9]+)?/")
            }));
            if !bypass.is_empty() {
                output.push(json!({
                    "trigger": {"url-filter":".*", "if-top-url":bypass},
                    "action":{"type":"ignore-previous-rules"}
                }));
            }
        }
        // Append the transport policy after domain exceptions. Only exact
        // loopback hosts can cancel the cleartext block.
        // WebKit content blockers support a subset of regex syntax without
        // alternation. Emit separate expressions for the schemes and hosts.
        // A page of a site without https brings its own files the same way.
        // `desktop/plain.rs` decides which page that may be. Every other one,
        // also one on this computer, gets nothing in cleartext.
        let here = ["localhost", r"127\.0\.0\.1", r"\[::1\]"];
        let local = here.map(|host| format!("^http://{host}(:[0-9]+)?/"));
        for scheme in ["http", "ws"] {
            output.push(json!({
                "trigger": {"url-filter": format!("^{scheme}://"), "unless-top-url": ["^http://"]},
                "action": {"type": "block"}
            }));
            output.push(json!({
                "trigger": {"url-filter": format!("^{scheme}://"), "if-top-url": local},
                "action": {"type": "block"}
            }));
            for host in here {
                output.push(json!({
                    "trigger": {"url-filter": format!("^{scheme}://{host}(:[0-9]+)?/")},
                    "action": {"type": "ignore-previous-rules"}
                }));
            }
        }
        serde_json::Value::Array(output).to_string()
    }
}

fn parse_rule(line: &str) -> Option<Rule> {
    let line = line.trim();
    if line.is_empty() || line.starts_with('!') || line.starts_with('#') {
        return None;
    }

    let (exception, body) = match line.strip_prefix("@@") {
        Some(body) => (true, body),
        None => (false, line),
    };
    let host = body.strip_prefix("||")?.strip_suffix('^')?;
    if !valid_hostname(host) {
        return None;
    }

    Some(Rule {
        host: host.to_ascii_lowercase(),
        exception,
    })
}

fn valid_hostname(host: &str) -> bool {
    if host.is_empty() || host.len() > 253 {
        return false;
    }
    let top_label = host.rsplit('.').next().unwrap_or(host);
    if !top_label.chars().any(|c| c.is_ascii_alphabetic()) {
        return false;
    }

    host.split('.').all(|label| {
        !label.is_empty()
            && label.len() <= 63
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
    })
}

fn host_matches(host: &str, rule: &str) -> bool {
    host == rule
        || host
            .strip_suffix(rule)
            .is_some_and(|prefix| prefix.ends_with('.'))
}

fn webkit_pattern(host: &str) -> String {
    // parse_rule permits only ASCII alphanumerics, hyphens, and dots, so only
    // dots need escaping outside the character classes in this expression.
    let host = host.replace('.', "\\.");
    // WebKit matches canonical HTTP(S) URLs (even an empty path has a
    // slash). Require that slash after the optional port. Alternation is
    // outside the content blocker regex subset.
    format!(r"^https?://([^/?#@]*@)?([a-z0-9_-]+\.)*{host}\.?(:[0-9]+)?/")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_embeds_the_local_list() {
        let filter = Filter::default();
        assert!(!filter.rules.is_empty());
        assert!(filter.blocks("https://doubleclick.net/"));
        assert!(filter.blocks("https://ads.doubleclick.net/path"));
        assert!(filter.blocks("https://google-analytics.com/collect"));
        assert!(!filter.blocks("https://notdoubleclick.net/"));
        assert!(!filter.blocks("https://example.com/"));
    }

    #[test]
    fn parses_blocks_comments_and_global_exceptions() {
        let filter = Filter::parse(concat!(
            "! comment\n",
            "# another comment\n",
            "@@||allowed.example.com^\n",
            "||example.com^\n",
            "||ads.example.net^\n"
        ));

        assert_eq!(filter.rules.len(), 3);
        assert!(filter.blocks("https://www.example.com/"));
        assert!(filter.blocks("https://ads.example.net/"));
        assert!(!filter.blocks("https://allowed.example.com/"));
        assert!(!filter.blocks("https://sub.allowed.example.com/"));
    }

    #[test]
    fn skips_invalid_and_unsupported_lines() {
        let filter = Filter::parse(concat!(
            "example.com\n",
            "||example.com\n",
            "||example.com/path^\n",
            "||*.example.com^\n",
            "||example.com^$third-party\n",
            "@@||example.com^$document\n",
            "|https://example.com|\n",
            "@@example.com^\n",
            "||http://example.com^\n",
            "||example.com:443^\n",
            "||example.com.^\n",
            "||.example.com^\n",
            "||bad..example.com^\n",
            "||-bad.example.com^\n",
            "||bad-.example.com^\n",
            "||bad_domain.example.com^\n",
            "||exämple.com^\n",
            "||127.0.0.1^\n",
            "||^\n",
            "||example.com^ ! inline comments are unsupported\n"
        ));
        assert!(filter.rules.is_empty(), "{:?}", filter.rules);
        assert!(!filter.blocks("https://example.com/"));
        assert_eq!(filter.webkit_rules(), Filter::parse("").webkit_rules());

        let long_label = format!("||{}^", "a".repeat(64));
        assert!(Filter::parse(&long_label).rules.is_empty());
    }

    #[test]
    fn matches_the_parsed_host_not_credentials_or_lookalikes() {
        let filter = Filter::parse("||example.com^");

        for url in [
            "https://example.com/",
            "https://sub.example.com/path",
            "https://user:pass@example.com/",
            "https://evil.test@example.com/",
            "https://user@example.com:8443/path",
            "HTTP://EXAMPLE.COM/",
            "https://example.com./",
        ] {
            assert!(filter.blocks(url), "should block {url}");
        }

        for url in [
            "https://example.com@evil.test/",
            "https://example.com.evil.test/",
            "https://notexample.com/",
            "https://evil.test/?next=https://example.com/",
            "https://evil.test/#example.com",
            "https://.example.com/",
            "https://example.com../",
            "https://example.com:99999/",
            "ftp://example.com/",
            "file:///tmp/example.com",
            "//example.com/",
            "not a URL",
        ] {
            assert!(!filter.blocks(url), "should not block {url}");
        }
    }

    #[test]
    fn rule_hosts_are_case_insensitive() {
        let filter = Filter::parse("||ExAmPle.COM^");
        assert!(filter.blocks("https://example.com/"));
        assert!(filter.blocks("https://EXAMPLE.COM/"));
        let rules: serde_json::Value = serde_json::from_str(&filter.webkit_rules()).unwrap();
        assert_eq!(
            rules[0]["trigger"]["url-filter"],
            webkit_pattern("example.com")
        );
    }

    #[test]
    fn webkit_json_preserves_block_order_and_moves_exceptions_last() {
        let filter = Filter::parse(concat!(
            "@@||allowed.example.com^\n",
            "||example.com^\n",
            "||ads.example.net^\n"
        ));
        let value: serde_json::Value =
            serde_json::from_str(&filter.webkit_rules()).expect("valid rule JSON");
        let rules = value.as_array().expect("rule array");

        let example_pattern = webkit_pattern("example.com");
        let ads_pattern = webkit_pattern("ads.example.net");
        let allowed_pattern = webkit_pattern("allowed.example.com");

        assert_eq!(rules.len(), 15);
        assert_eq!(rules[10]["trigger"]["url-filter"], "^ws://");
        assert!(rules
            .iter()
            .all(|r| !r["trigger"]["url-filter"].as_str().unwrap().contains('|')));
        assert_eq!(rules[5]["action"]["type"], "block");
        assert_eq!(rules[5]["trigger"]["url-filter"], "^http://");
        assert_eq!(rules[5]["trigger"]["unless-top-url"], json!(["^http://"]));
        assert_eq!(rules[6]["action"]["type"], "block");
        assert_eq!(
            rules[6]["trigger"]["if-top-url"].as_array().unwrap().len(),
            3
        );
        assert_eq!(rules[7]["action"]["type"], "ignore-previous-rules");
        assert!(rules[7]["trigger"]["url-filter"]
            .as_str()
            .unwrap()
            .ends_with("(:[0-9]+)?/"));
        assert_eq!(rules[0]["action"]["type"].as_str(), Some("block"));
        assert_eq!(rules[1]["action"]["type"].as_str(), Some("block"));
        assert_eq!(
            rules[2]["action"]["type"].as_str(),
            Some("ignore-previous-rules")
        );
        assert_eq!(
            rules[0]["trigger"]["url-filter"].as_str(),
            Some(example_pattern.as_str())
        );
        assert_eq!(
            rules[1]["trigger"]["url-filter"].as_str(),
            Some(ads_pattern.as_str())
        );
        assert_eq!(
            rules[2]["trigger"]["url-filter"].as_str(),
            Some(allowed_pattern.as_str())
        );
        assert_eq!(
            rules[0]["trigger"]["url-filter-is-case-sensitive"].as_bool(),
            Some(false)
        );
    }

    #[test]
    fn webkit_regex_has_host_boundaries_and_credential_support() {
        assert_eq!(
            webkit_pattern("example.com"),
            r"^https?://([^/?#@]*@)?([a-z0-9_-]+\.)*example\.com\.?(:[0-9]+)?/"
        );
    }

    #[test]
    fn every_bundled_rule_parses_and_has_a_unique_host() {
        let list = include_str!("../assets/blocklist.txt");
        let filter = Filter::default();
        let entries = list
            .lines()
            .filter(|line| !line.is_empty() && !line.starts_with('!'))
            .count();
        assert_eq!(filter.rules.len(), entries);
        assert_eq!(filter.blocked.len() + filter.exempt.len(), entries);
        for host in &filter.blocked {
            assert!(filter.blocks(&format!("https://{host}/")), "{host}");
        }
    }

    #[test]
    fn invalid_pause_file_cannot_inject_a_webkit_pattern() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("shield.json");
        crate::profile::write(
            &path,
            br#"{"enabled":false,"paused":[".*","news.example/path"]}"#,
        )
        .unwrap();
        assert_eq!(Policy::load(&path), Policy::default());
        assert_eq!(site("about:blank"), None);
        assert_eq!(site("https://[::1]:8080/").as_deref(), Some("[::1]"));
    }

    #[test]
    fn docs_fonts_and_editor_assets_load_without_exempting_trackers() {
        let filter = Filter::default();
        let policy = Policy::default();
        let blocked = |url| {
            filter.blocks_request(url, &policy, || {
                Some("https://docs.google.com/document/d/example/edit".into())
            })
        };
        for url in [
            "https://fonts.googleapis.com/css2?family=Roboto",
            "https://fonts.gstatic.com/s/roboto/example.woff2",
            "https://docs.google.com/static/document/client/css/editor.css",
            "https://www.gstatic.com/docs/common/editor.js",
        ] {
            assert!(!blocked(url), "{url}");
        }
        assert!(blocked("https://www.google-analytics.com/collect"));
        assert!(blocked("https://ads.doubleclick.net/font.woff2"));
    }

    #[test]
    fn third_party_ads_frames_pixels_and_beacons() {
        let filter = Filter::default();
        let policy = Policy::default();
        for host in [
            "ads.doubleclick.net",
            "pagead2.googlesyndication.com",
            "c.amazon-adsystem.com",
            "bat.bing.com",
            "px.ads.linkedin.com",
            "www.google-analytics.com",
            "api.segment.io",
            "pixel.wp.com",
        ] {
            let url = format!("https://{host}/collect");
            assert!(
                filter.blocks_request(&url, &policy, || Some("https://news.example/".into())),
                "{host}"
            );
            assert!(!filter.blocks_request(&url, &policy, || Some(format!(
                "https://www.{}/",
                owner(host)
            ))));
        }
        assert!(
            !filter.blocks_request("https://example.org", &policy, || panic!(
                "no native lookup for a miss"
            ))
        );
        assert!(!filter.blocks_request("https://doubleclick.net", &policy, || None));
    }

    #[test]
    fn login_exceptions_win_even_over_a_future_block() {
        let mut list = include_str!("../assets/blocklist.txt").to_owned();
        for line in include_str!("../assets/blocklist.txt")
            .lines()
            .filter_map(|s| s.strip_prefix("@@"))
        {
            list.push_str(&format!("{line}\n"));
        }
        let filter = Filter::parse(&list);
        for host in [
            "duosecurity.com",
            "login.microsoftonline.com",
            "aadcdn.msauth.net",
            "msftauth.net",
            "accounts.google.com",
            "gstatic.com",
            "appleid.apple.com",
            "school.okta.com",
            "auth0.com",
            "github.com",
            "connect.facebook.net",
            "challenges.cloudflare.com",
        ] {
            assert!(filter.exempt(host), "{host}");
            assert!(!filter.blocks(&format!("https://{host}/mfa")));
            assert!(!filter.blocks_request(
                "https://doubleclick.net",
                &Policy::default(),
                || Some(format!("https://{host}/login"))
            ));
        }
        assert!(!filter.exempt("okta.com.attacker.example"));
    }

    #[test]
    fn pauses_are_exact_local_and_reversible() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("shield.json");
        let mut policy = Policy::load(&path);
        let filter = Filter::default();
        let hit = |p: &Policy, top: &str| {
            filter.blocks_request("https://ads.doubleclick.net", p, || Some(top.into()))
        };
        let top = "https://USER:pass@News.Example.:8443/?code=secret";
        assert!(hit(&policy, top));
        let key = site(top).unwrap();
        assert_eq!(key, "news.example");
        policy.paused.insert(key.clone());
        policy.save(&path).unwrap();
        assert_eq!(Policy::load(&path), policy);
        assert!(!hit(&policy, top));
        assert!(hit(&policy, "https://sub.news.example/"));
        assert!(hit(&policy, "https://news.example.org/"));
        policy.enabled = false;
        assert!(!hit(&policy, "https://another.example"));
        policy.enabled = true;
        policy.paused.remove(&key);
        assert!(hit(&policy, top));
    }

    #[test]
    fn native_policy_keeps_transport_last_even_when_disabled() {
        let f = Filter::default();
        let mut policy = Policy::default();
        policy.paused.insert("news.example".into());
        let rules = |p: &Policy| {
            serde_json::from_str::<Vec<serde_json::Value>>(&f.webkit_policy(p)).unwrap()
        };
        let active = rules(&policy);
        assert_eq!(active[0]["trigger"]["load-type"], json!(["third-party"]));
        assert_eq!(active[active.len() - 12]["action"]["selector"], SLOTS);
        assert!(active[active.len() - 11]["trigger"]["if-top-url"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p.as_str().unwrap().contains("news\\.example")));
        policy.enabled = false;
        let off = rules(&policy);
        assert_eq!(&active[active.len() - 10..], off);
        assert_eq!(off[0]["trigger"]["url-filter"], "^http://");
        assert_eq!(off[5]["trigger"]["url-filter"], "^ws://");
    }
}
