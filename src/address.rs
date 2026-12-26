//! Navigation is validated here, including links followed by the native view.
use url::Url;

pub fn permitted(url: &Url) -> bool {
    matches!(url.scheme(), "https" | "http")
        && url.has_host()
        && url.username().is_empty()
        && url.password().is_none()
}

/// Only explicit submission sends search terms off the device.
pub fn resolve(input: &str) -> Option<Url> {
    let text = input.trim();
    if text.is_empty() || text.chars().any(char::is_control) || text.len() > 8192 {
        return None;
    }
    let first = text.split(['/', '?', '#']).next()?;
    let local = first.split(':').next()?.eq_ignore_ascii_case("localhost")
        || first.starts_with("127.0.0.1:")
        || first.starts_with("[::1]");
    let url = if text.contains("://") {
        Url::parse(text).ok()?
    } else if !first.contains(' ') && (local || first.contains('.') || first.starts_with('[')) {
        let scheme = if local { "http" } else { "https" };
        Url::parse(&format!("{scheme}://{text}")).ok()?
    } else {
        if Url::parse(text).is_ok() || first.contains('@') {
            return None;
        }
        let mut search = Url::parse("https://duckduckgo.com/").ok()?;
        search.query_pairs_mut().append_pair("q", text);
        search
    };
    permitted(&url).then_some(url)
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn search_is_one_query_parameter() {
        let url = resolve("rust & webkit #1").unwrap();
        assert_eq!(
            url.as_str(),
            "https://duckduckgo.com/?q=rust+%26+webkit+%231"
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
