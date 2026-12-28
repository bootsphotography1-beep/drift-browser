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
//! This is a network host filter only: it has no path, resource-type,
//! third-party, cosmetic, or scriptlet rules. The embedded starter list is
//! intentionally small and not exhaustive. WebKit applies its own URL
//! canonicalization before evaluating the generated expressions.

use serde_json::json;
use url::Url;

#[derive(Clone, Debug, Eq, PartialEq)]
struct Rule {
    host: String,
    exception: bool,
}

/// A parsed collection of domain-suffix block and exception rules.
#[derive(Clone, Debug)]
pub struct Filter {
    rules: Vec<Rule>,
}

impl Default for Filter {
    fn default() -> Self {
        Self::parse(include_str!("../assets/blocklist.txt"))
    }
}

impl Filter {
    /// Parses the supported ABP subset, silently skipping all other lines.
    pub fn parse(list: &str) -> Self {
        Self {
            rules: list.lines().filter_map(parse_rule).collect(),
        }
    }

    /// Returns true when an HTTP(S) URL matches a block and no exception.
    pub fn blocks(&self, url: &str) -> bool {
        let parsed = match Url::parse(url) {
            Ok(parsed) => parsed,
            Err(_) => return false,
        };
        if parsed.scheme() != "http" && parsed.scheme() != "https" {
            return false;
        }

        let host = match parsed.host_str() {
            Some(host) => host,
            None => return false,
        };
        let host = host.strip_suffix('.').unwrap_or(host);
        if host.is_empty() || host.starts_with('.') || host.contains("..") {
            return false;
        }

        if self
            .rules
            .iter()
            .any(|rule| rule.exception && host_matches(host, &rule.host))
        {
            return false;
        }
        self.rules
            .iter()
            .any(|rule| !rule.exception && host_matches(host, &rule.host))
    }

    /// Returns a WKContentRuleList JSON array with exceptions ordered last.
    pub fn webkit_rules(&self) -> String {
        let mut output = Vec::with_capacity(self.rules.len());
        for exception in [false, true] {
            for rule in self.rules.iter().filter(|rule| rule.exception == exception) {
                let action = if exception {
                    "ignore-previous-rules"
                } else {
                    "block"
                };
                output.push(json!({
                    "trigger": {
                        "url-filter": webkit_pattern(&rule.host),
                        "url-filter-is-case-sensitive": false
                    },
                    "action": { "type": action }
                }));
            }
        }
        // Append the transport policy after domain exceptions. Only exact
        // loopback hosts can cancel the cleartext block.
        // WebKit content blockers support a subset of regex syntax without
        // alternation. Emit separate expressions for the schemes and hosts.
        for scheme in ["http", "ws"] {
            output.push(json!({
                "trigger": {"url-filter": format!("^{scheme}://")},
                "action": {"type": "block"}
            }));
            for host in ["localhost", r"127\.0\.0\.1", r"\[::1\]"] {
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
    fn default_embeds_the_starter_list() {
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

        assert_eq!(rules.len(), 11);
        assert_eq!(rules[7]["trigger"]["url-filter"], "^ws://");
        assert!(rules
            .iter()
            .all(|r| !r["trigger"]["url-filter"].as_str().unwrap().contains('|')));
        assert_eq!(rules[3]["action"]["type"], "block");
        assert_eq!(rules[3]["trigger"]["url-filter"], "^http://");
        assert_eq!(rules[4]["action"]["type"], "ignore-previous-rules");
        assert!(rules[4]["trigger"]["url-filter"]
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
}
