//! Navigation is validated here, including links followed by the native view.
use crate::preferences::Search;
use url::Url;

pub fn permitted(url: &Url) -> bool {
    (url.scheme() == "https" || (url.scheme() == "http" && loopback(url)))
        && url.has_host()
        && url.username().is_empty()
        && url.password().is_none()
}

/// Whether a tab may show `url` at all, a site without https included. What
/// carries secrets or trust (passwords, Safari, icons) asks `permitted` instead.
pub fn viewable(url: &Url) -> bool {
    permitted(url)
        || (url.scheme() == "http"
            && url.has_host()
            && url.username().is_empty()
            && url.password().is_none())
}

/// The same address over https, to try first. None if it is not plain http, or
/// on this computer.
pub fn secured(url: &Url) -> Option<Url> {
    if permitted(url) || !viewable(url) {
        return None;
    }
    let mut url = url.clone();
    url.set_scheme("https").ok()?;
    Some(url)
}

/// The http address that somebody meant, if https turns out to be missing there.
/// They typed `http://`, or no scheme at all. After an explicit `https://` or a
/// search there is none, and nor is there for a secret in a bare address.
pub fn unsecured(input: &str) -> Option<Url> {
    let text = input.trim();
    let bare = !text.contains("://");
    let url = if bare {
        resolve_input(text, Search::default()).filter(|(_, terms)| terms.is_none())?;
        Url::parse(&format!("http://{text}")).ok()?
    } else {
        Url::parse(text).ok()?
    };
    (secured(&url).is_some() && !(bare && sensitive(&url))).then_some(url)
}

fn loopback(url: &Url) -> bool {
    matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"))
}

/// Whether a frame inside a page may show `url`.
pub fn embeddable(url: &str) -> bool {
    let Ok(url) = Url::parse(url) else {
        return false;
    };
    match url.scheme() {
        "about" => matches!(url.path(), "blank" | "srcdoc"),
        "data" => true,
        // Made by a page that could be shown itself, or by a sandboxed one.
        "blob" => {
            url.path().starts_with("null/")
                || Url::parse(url.path()).is_ok_and(|maker| permitted(&maker))
        }
        _ => permitted(&url),
    }
}

/// Upgrade only destinations supplied directly to floe. `desktop/plain.rs` decides
/// when the http address behind it may be loaded after all.
pub fn destination(mut url: Url) -> Option<Url> {
    if url.scheme() == "http" && !loopback(&url) {
        url.set_scheme("https").ok()?;
    }
    permitted(&url).then_some(url)
}

pub fn plaintext_remote(value: &str) -> bool {
    Url::parse(value).is_ok_and(|url| matches!(url.scheme(), "http" | "ws") && !loopback(&url))
}

/// Don't save OAuth returns, password recovery links or signed requests as
/// reusable destinations. Check decoded names in queries and hash routes.
pub fn sensitive(url: &Url) -> bool {
    let sensitive_key = |key: &str| {
        let key = key.to_ascii_lowercase().replace('-', "_");
        matches!(
            key.as_str(),
            "code"
                | "state"
                | "token"
                | "auth"
                | "authorization"
                | "password"
                | "passwd"
                | "secret"
                | "session"
                | "sessionid"
                | "session_id"
                | "key"
                | "api_key"
                | "apikey"
                | "ticket"
                | "sig"
                | "signature"
                | "samlresponse"
                | "samlrequest"
                | "assertion"
                | "jwt"
                | "credential"
                | "x_amz_credential"
                | "x_goog_credential"
        ) || key.ends_with("_token")
            || key.ends_with("_signature")
            || key.ends_with("_secret")
    };
    url.query_pairs().any(|(k, _)| sensitive_key(&k))
        || url.fragment().is_some_and(|frag| {
            let fields = frag.split_once('?').map_or(frag, |(_, fields)| fields);
            url::form_urlencoded::parse(fields.as_bytes()).any(|(k, _)| sensitive_key(&k))
        })
}

/// What Safari gets when somebody finishes signing in there: the page itself, or
/// the front page of its site if the address carries a code, a token or the like.
/// Safari keeps a history, and can share it with other devices.
pub fn handoff(url: &Url) -> Option<Url> {
    if !permitted(url) {
        return None;
    }
    // `?return_to=/oauth?state=…` hides one address inside another.
    let nested = |value: &str| url.join(value).is_ok_and(|inner| sensitive(&inner));
    if sensitive(url) || url.query_pairs().any(|(_, value)| nested(&value)) {
        return url.join("/").ok();
    }
    Some(url.clone())
}

/// Only explicit submission sends search terms off the device.
pub fn resolve(input: &str, engine: Search) -> Option<Url> {
    resolve_input(input, engine).map(|(url, _)| url)
}

/// Keep the original terms only when resolution actually chose a search.
pub fn resolve_input(input: &str, engine: Search) -> Option<(Url, Option<&str>)> {
    let text = input.trim();
    if text.is_empty() || text.chars().any(char::is_control) || text.len() > 8192 {
        return None;
    }
    // An incomplete URL or a pasted request header must not accidentally
    // become a search (and a durable entry in search history).
    if text.starts_with(['/', '\\'])
        || text.starts_with("~/")
        || [
            "bearer ",
            "authorization:",
            "cookie:",
            "set-cookie:",
            "proxy-authorization:",
        ]
        .iter()
        .any(|prefix| {
            text.get(..prefix.len())
                .is_some_and(|s| s.eq_ignore_ascii_case(prefix))
        })
    {
        return None;
    }
    let first = text.split(['/', '?', '#']).next()?;
    let local = first.split(':').next()?.eq_ignore_ascii_case("localhost")
        || first.starts_with("127.0.0.1:")
        || first.starts_with("[::1]");
    let mut terms = None;
    let url = if text.contains("://") {
        Url::parse(text).ok()?
    } else if !first.contains(' ') && (local || first.contains('.') || first.starts_with('[')) {
        let scheme = if local { "http" } else { "https" };
        Url::parse(&format!("{scheme}://{text}")).ok()?
    } else {
        if Url::parse(text).is_ok() || first.contains('@') {
            return None;
        }
        terms = Some(text);
        let mut search = Url::parse(engine.page()).ok()?;
        search.query_pairs_mut().append_pair("q", text);
        if engine == Search::Google {
            // Request UTF-8 without overriding the user's locale or result mode.
            search.query_pairs_mut().append_pair("ie", "UTF-8");
        }
        search
    };
    Some((destination(url)?, terms))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn resolve(input: &str) -> Option<Url> {
        super::resolve(input, Search::default())
    }

    #[test]
    fn external_links_only_accept_web_destinations() {
        for text in [
            "javascript:alert(1)",
            "data:text/html,test",
            "file:///tmp/test.html",
            "about:blank",
            "floe:settings",
            "blob:https://example.org/id",
            "https://user@example.org/",
        ] {
            assert!(destination(Url::parse(text).unwrap()).is_none(), "{text}");
        }
        for (input, expected) in [
            ("HTTP://example.org/a?b#c", "https://example.org/a?b#c"),
            ("https://example.org/", "https://example.org/"),
            ("http://localhost:8000/", "http://localhost:8000/"),
        ] {
            assert_eq!(
                destination(Url::parse(input).unwrap()).unwrap().as_str(),
                expected
            );
        }
    }

    #[test]
    fn frames_may_also_show_what_their_own_page_made() {
        for text in [
            "https://example.org/embed",
            "http://127.0.0.1:8000/",
            "about:blank",
            "about:srcdoc",
            "about:srcdoc#part",
            "data:text/html,test",
            "blob:https://example.org/id",
            "blob:null/id",
        ] {
            assert!(embeddable(text), "{text}");
            // Never as a page of its own, where it would look like a site.
            assert!(
                text.starts_with("http") || !permitted(&Url::parse(text).unwrap()),
                "{text}"
            );
        }
        for text in [
            "http://example.org/",
            "https://user@example.org/",
            "file:///tmp/test.html",
            "blob:file:///id",
            "blob:http://example.org/id",
            "javascript:alert(1)",
            "about:config",
            "floe:settings",
            "itms-apps://example.org",
            "",
        ] {
            assert!(!embeddable(text), "{text}");
        }
    }

    #[test]
    fn bare_hosts_and_local_dev() {
        assert_eq!(
            resolve(" example.org/docs ").unwrap().as_str(),
            "https://example.org/docs"
        );
        assert_eq!(
            resolve("localhost:8000").unwrap().as_str(),
            "http://localhost:8000/"
        );
        assert_eq!(
            resolve("http://[::1]:80").unwrap().as_str(),
            "http://[::1]/"
        );
    }

    #[test]
    fn remote_navigation_upgrades_input_and_rejects_downgrades() {
        let raw = "http://example.test/path?q=private";
        assert!(!permitted(&Url::parse(raw).unwrap()));
        assert_eq!(
            resolve(raw).unwrap().as_str(),
            "https://example.test/path?q=private"
        );
        for bad in [
            "http://localhost.test/",
            "ws://example.org/",
            "http://192.168.0.1/",
        ] {
            assert!(plaintext_remote(bad));
        }
        for ok in [
            "http://127.0.0.1:4000/",
            "ws://[::1]/",
            "https://example.org/",
        ] {
            assert!(!plaintext_remote(ok));
        }
    }

    #[test]
    fn the_http_address_is_kept_exactly_as_it_was_given() {
        for (input, http, https) in [
            (
                "http://example.test/a%20b?q=1&r=#part",
                "http://example.test/a%20b?q=1&r=#part",
                "https://example.test/a%20b?q=1&r=#part",
            ),
            (
                " HTTP://Example.test ",
                "http://example.test/",
                "https://example.test/",
            ),
            (
                "example.test/docs",
                "http://example.test/docs",
                "https://example.test/docs",
            ),
            (
                "http://example.test:8080/",
                "http://example.test:8080/",
                "https://example.test:8080/",
            ),
            (
                "http://192.168.0.1/",
                "http://192.168.0.1/",
                "https://192.168.0.1/",
            ),
        ] {
            let url = unsecured(input).unwrap();
            assert_eq!(url.as_str(), http);
            assert_eq!(secured(&url).unwrap().as_str(), https);
            assert_eq!(resolve(input).unwrap().as_str(), https);
        }
    }

    #[test]
    fn only_addresses_without_https_in_them_may_go_without() {
        for input in [
            "https://example.test/",
            "HTTPS://example.test/",
            "two words",
            "http://localhost:8000/",
            "127.0.0.1:8000",
            "http://user:secret@example.test/",
            "example.test/reset?token=private",
            "ftp://example.test/",
            "javascript:alert(1)",
            "//example.test/",
            "user@example.test",
            "",
        ] {
            assert!(unsecured(input).is_none(), "{input}");
        }
    }

    #[test]
    fn a_page_without_https_can_be_seen_but_is_not_trusted() {
        let plain = Url::parse("http://example.test/login").unwrap();
        assert!(viewable(&plain));
        assert!(!permitted(&plain));
        assert!(handoff(&plain).is_none());
        assert!(!embeddable(plain.as_str()));
        for text in [
            "http://user@example.test/",
            "ftp://example.test/",
            "file:///tmp/a.html",
            "data:text/html,x",
            "about:blank",
            "javascript:alert(1)",
        ] {
            assert!(!viewable(&Url::parse(text).unwrap()), "{text}");
        }
    }

    #[test]
    fn sensitive_return_parameters_are_detected_after_decoding() {
        for suffix in [
            "?%63ode=private",
            "#access_token=private",
            "#/finish?id_token=x",
            "?X-Amz-Signature=x",
            "?PASSWORD=x",
        ] {
            assert!(sensitive(
                &Url::parse(&format!("https://site.test/{suffix}")).unwrap()
            ));
        }
        assert!(!sensitive(
            &resolve("site.test/?q=penguin#heading").unwrap()
        ));
    }

    #[test]
    fn only_web_pages_are_handed_to_safari() {
        for text in [
            "javascript:alert(1)",
            "data:text/html,test",
            "file:///etc/hosts",
            "about:blank",
            "about:srcdoc",
            "floe:settings",
            "blob:https://example.org/id",
            "ftp://example.org/",
            "itms-apps://example.org/",
            "x-apple.systempreferences:com.apple.Passwords",
            "http://example.org/",
            "https://user@example.org/",
            "https://user:secret@example.org/",
        ] {
            assert!(handoff(&Url::parse(text).unwrap()).is_none(), "{text}");
        }
        for text in [
            "https://github.com/sessions/two-factor/webauthn",
            "https://github.com/login?return_to=%2Fsettings%2Fsecurity",
            "https://example.org/#/login",
            "http://localhost:8000/login",
        ] {
            assert_eq!(handoff(&Url::parse(text).unwrap()).unwrap().as_str(), text);
        }
    }

    #[test]
    fn codes_and_tokens_stay_out_of_safari() {
        for text in [
            "https://site.test/login/callback?code=private",
            "https://site.test/login?%73tate=private",
            "https://site.test/login#access_token=private",
            "https://site.test/#/finish?id_token=private",
            "https://site.test/login?return_to=%2Foauth%3Fstate%3Dprivate",
            "https://site.test/login?next=https%3A%2F%2Fother.test%2F%3Ftoken%3Dprivate",
        ] {
            assert_eq!(
                handoff(&Url::parse(text).unwrap()).unwrap().as_str(),
                "https://site.test/",
                "{text}"
            );
        }
    }

    #[test]
    fn google_keeps_terms_in_one_utf8_parameter() {
        let url = resolve("rust & webkit #1").unwrap();
        assert_eq!(
            url.as_str(),
            "https://www.google.com/search?q=rust+%26+webkit+%231&ie=UTF-8"
        );
        let url = resolve("雪 + ice &gbv=1").unwrap();
        let pairs: Vec<_> = url.query_pairs().collect();
        assert_eq!(pairs.len(), 2);
        assert_eq!(pairs[0].1, "雪 + ice &gbv=1");
    }

    #[test]
    fn every_engine_receives_the_same_terms() {
        for (engine, page) in [
            (
                Search::Google,
                "https://www.google.com/search?q=two+words&ie=UTF-8",
            ),
            (Search::Bing, "https://www.bing.com/search?q=two+words"),
            (Search::Duckduckgo, "https://duckduckgo.com/?q=two+words"),
            (Search::Brave, "https://search.brave.com/search?q=two+words"),
        ] {
            assert_eq!(super::resolve("two words", engine).unwrap().as_str(), page);
        }
        // An address never becomes a search, whichever engine is chosen.
        assert_eq!(
            super::resolve("example.org", Search::Brave)
                .unwrap()
                .as_str(),
            "https://example.org/"
        );
    }

    #[test]
    fn pasted_paths_and_credentials_do_not_fall_back_to_search() {
        for input in [
            "//internal/reset?token=x",
            r"\\server\share\private",
            "/Users/name/note",
            "~/private",
            "Bearer fixture",
            "AUTHORIZATION: Bearer fixture",
            "Cookie: id=fixture",
        ] {
            assert!(resolve(input).is_none());
        }
    }

    #[test]
    fn rejects_privileged_schemes_and_credentials() {
        for address in [
            " ",
            "file:///tmp/index.html",
            "javascript:alert(1)",
            "data:text/html,test",
            "https://alice:pwd@host.test/",
            "user@example.org",
            "example.org\nbad",
        ] {
            assert!(resolve(address).is_none(), "{address}");
        }
    }
}
