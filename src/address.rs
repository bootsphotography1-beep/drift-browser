//! Navigation is validated here, including links followed by the native view.
use crate::preferences::Search;
use url::Url;

pub fn permitted(url: &Url) -> bool {
    matches!(url.scheme(), "https" | "http")
        && url.has_host()
        && url.username().is_empty()
        && url.password().is_none()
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
    permitted(&url).then_some((url, terms))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn resolve(input: &str) -> Option<Url> {
        super::resolve(input, Search::default())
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
