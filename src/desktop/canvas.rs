//! Origin and token form one native credential. Never select a bearer token
//! destination from a separate, editable preferences file.
use floe::preferences;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    fs, io,
    net::{Ipv4Addr, Ipv6Addr},
    path::Path,
    time::Duration,
};
use ureq::{
    config::RedirectAuthHeaders,
    tls::{RootCerts, TlsConfig, TlsProvider},
};
use url::{Host, Url};
use zeroize::Zeroize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Request {
    Refresh,
    Connect(Account),
    Disconnect,
}

// Command and Event implement Debug. Neither the URL nor the token belongs in it.
impl std::fmt::Debug for Request {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Canvas request")
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Account {
    school: String,
    token: String,
}

impl Drop for Account {
    fn drop(&mut self) {
        self.token.zeroize();
    }
}

impl std::fmt::Debug for Account {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Canvas account")
    }
}

#[derive(Serialize, Debug)]
struct Item {
    title: String,
    course: String,
    points: Option<f64>,
    due: Option<String>,
    url: String,
}

#[derive(Serialize, Debug, Default)]
pub(super) struct Reply {
    connected: bool,
    items: Vec<Item>,
    error: Option<&'static str>,
}

const TODO_PATH: &str = "/api/v1/users/self/todo?per_page=100";
const MAX_ORIGIN_LEN: usize = 512;
const MAX_TOKEN_LEN: usize = 2048;
const MAX_BODY_BYTES: u64 = 8 * 1024 * 1024;
const MAX_ITEMS: usize = 100;

const SCHOOL: &str = "Enter your school’s HTTPS Canvas URL without a page path.";
const ACCESS: &str = "Canvas declined access. Check your school and token.";
const NETWORK: &str = "Can’t reach Canvas. Check your connection and try again.";
const FORMAT: &str = "This school didn’t return a Canvas to-do list.";
const BUSY: &str = "Canvas is busy. Try refreshing in a few minutes.";
const STORAGE: &str = "Can’t access your local Canvas settings.";

fn disallowed_ipv4(ip: Ipv4Addr) -> bool {
    ip.is_loopback()
        || ip.is_unspecified()
        || ip.is_link_local()
        || ip.is_multicast()
        || ip.is_broadcast()
}

fn disallowed_ipv6(ip: Ipv6Addr) -> bool {
    if let Some(mapped) = ip.to_ipv4_mapped() {
        return disallowed_ipv4(mapped);
    }
    ip.is_loopback()
        || ip.is_unspecified()
        || ip.is_multicast()
        || (ip.segments()[0] & 0xffc0) == 0xfe80
}

fn validate_origin_url(url: &Url) -> Result<Url, &'static str> {
    if url.scheme() != "https"
        || !url.has_host()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.path() != "/"
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(SCHOOL);
    }
    match url.host() {
        Some(Host::Domain(domain)) => {
            let lower = domain.trim_end_matches('.').to_ascii_lowercase();
            if lower.is_empty() || lower == "localhost" || lower.ends_with(".localhost") {
                return Err(SCHOOL);
            }
        }
        Some(Host::Ipv4(ip)) if disallowed_ipv4(ip) => return Err(SCHOOL),
        Some(Host::Ipv6(ip)) if disallowed_ipv6(ip) => return Err(SCHOOL),
        Some(_) => (),
        None => return Err(SCHOOL),
    }
    Url::parse(&format!("{}/", url.origin().ascii_serialization())).map_err(|_| SCHOOL)
}

fn origin(school: &str) -> Result<Url, &'static str> {
    let trimmed = school.trim();
    if trimmed.is_empty()
        || trimmed.len() > MAX_ORIGIN_LEN
        || trimmed
            .bytes()
            .any(|b| b.is_ascii_control() || b.is_ascii_whitespace())
    {
        return Err(SCHOOL);
    }
    let authority = trimmed
        .get(8..)
        .ok_or(SCHOOL)?
        .strip_suffix('/')
        .unwrap_or(&trimmed[8..]);
    if !trimmed[..8].eq_ignore_ascii_case("https://")
        || authority.contains(['/', '\\', '@', '?', '#'])
    {
        return Err(SCHOOL);
    }
    let url = Url::parse(trimmed).map_err(|_| SCHOOL)?;
    validate_origin_url(&url)
}

fn validate_token(raw: &str) -> Result<&str, &'static str> {
    let token = raw.trim();
    if token.is_empty()
        || token.len() > MAX_TOKEN_LEN
        || !token.bytes().all(|b| b.is_ascii_graphic())
    {
        return Err(ACCESS);
    }
    Ok(token)
}

fn same_origin_https(base: &Url, candidate: &Url) -> bool {
    candidate.scheme() == "https"
        && candidate.origin() == base.origin()
        && !floe::address::sensitive(candidate)
        && candidate.username().is_empty()
        && candidate.password().is_none()
}

fn parse(base: &Url, bytes: &[u8]) -> Result<Vec<Item>, &'static str> {
    let todos: Vec<Value> = serde_json::from_slice(bytes).map_err(|_| FORMAT)?;
    let mut items = Vec::new();
    for todo in todos.into_iter().take(MAX_ITEMS) {
        let a = &todo["assignment"];
        let Some(title) = a["name"].as_str().or_else(|| todo["title"].as_str()) else {
            continue;
        };
        let course_id = todo["course_id"]
            .as_u64()
            .or_else(|| a["course_id"].as_u64());
        let link = a["html_url"]
            .as_str()
            .or_else(|| todo["html_url"].as_str())
            .and_then(|s| base.join(s).ok())
            .filter(|u| same_origin_https(base, u))
            .or_else(|| {
                base.join(&format!(
                    "/courses/{}/assignments/{}",
                    course_id?,
                    a["id"].as_u64()?
                ))
                .ok()
                .filter(|u| same_origin_https(base, u))
            });
        let Some(url) = link else { continue };
        let course = todo["context_name"]
            .as_str()
            .or_else(|| todo["course"]["name"].as_str())
            .map(String::from)
            .unwrap_or_else(|| {
                course_id.map_or_else(|| "Canvas".into(), |id| format!("Course {id}"))
            });
        let points = a["points_possible"]
            .as_f64()
            .filter(|p| p.is_finite() && *p >= 0.0);
        items.push(Item {
            title: title.into(),
            course,
            url: url.into(),
            points,
            due: a["due_at"]
                .as_str()
                .or_else(|| todo["due_at"].as_str())
                .map(String::from),
        });
    }
    items.sort_by(|a, b| (a.due.is_none(), &a.due).cmp(&(b.due.is_none(), &b.due)));
    Ok(items)
}

pub(super) fn build_agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .tls_config(
            TlsConfig::builder()
                .provider(TlsProvider::NativeTls)
                .root_certs(RootCerts::PlatformVerifier)
                .use_sni(true)
                .disable_verification(false)
                .build(),
        )
        .https_only(true)
        .max_redirects(0)
        .redirect_auth_headers(RedirectAuthHeaders::Never)
        .save_redirect_history(false)
        .user_agent("floe")
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_global(Some(Duration::from_secs(15)))
        .http_status_as_error(false)
        .build()
        .into()
}

fn fetch(account: &Account) -> Result<Vec<Item>, &'static str> {
    fetch_todos(&origin(&account.school)?, &account.token)
}

fn fetch_todos(base: &Url, token: &str) -> Result<Vec<Item>, &'static str> {
    let base = validate_origin_url(base)?;
    let token = validate_token(token)?;
    let agent = build_agent();
    send_todos_request(&agent, &base, token)
}

fn send_todos_request(
    agent: &ureq::Agent,
    base: &Url,
    token: &str,
) -> Result<Vec<Item>, &'static str> {
    let endpoint = base.join(TODO_PATH).map_err(|_| SCHOOL)?;
    if endpoint.scheme() != base.scheme()
        || endpoint.origin() != base.origin()
        || !endpoint.username().is_empty()
        || endpoint.password().is_some()
    {
        return Err(SCHOOL);
    }
    let header = zeroize::Zeroizing::new(format!("Bearer {token}"));
    let mut auth = ureq::http::HeaderValue::from_str(&header).map_err(|_| ACCESS)?;
    auth.set_sensitive(true);
    let mut response = agent
        .get(endpoint.as_str())
        .header("Authorization", auth)
        .header("Accept", "application/json")
        .header("Cache-Control", "no-store")
        .call()
        .map_err(|_| NETWORK)?;
    match response.status().as_u16() {
        200 => (),
        401 | 403 => return Err(ACCESS),
        429 => return Err(BUSY),
        500..=599 => return Err(NETWORK),
        _ => return Err(FORMAT),
    }
    if let Some(content_type) = response
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
    {
        let media_type = content_type.split(';').next().unwrap_or("").trim();
        if !media_type.eq_ignore_ascii_case("application/json") {
            return Err(FORMAT);
        }
    }
    let mut body = response
        .body_mut()
        .with_config()
        .limit(MAX_BODY_BYTES)
        .read_to_vec()
        .map_err(|_| NETWORK)?;
    let parsed = safe_reply(base, &body, token);
    body.zeroize();
    parsed
}

fn safe_reply(base: &Url, body: &[u8], token: &str) -> Result<Vec<Item>, &'static str> {
    let items = parse(base, body)?;
    // Do not relay an echoed bearer credential into the user interface.
    if items.iter().any(|item| {
        item.title.contains(token)
            || item.course.contains(token)
            || item.url.contains(token)
            || item.due.as_deref().is_some_and(|s| s.contains(token))
    }) {
        return Err(FORMAT);
    }
    Ok(items)
}

fn load(entry: &keyring::Entry) -> Result<Option<Account>, &'static str> {
    let mut secret = match entry.get_secret() {
        Ok(secret) => secret,
        Err(keyring::Error::NoEntry) => return Ok(None),
        Err(_) => return Err(STORAGE),
    };
    let result = serde_json::from_slice(&secret).map_err(|_| STORAGE);
    secret.zeroize();
    #[cfg(windows)]
    floe::profile::vault::keep_local(entry).map_err(|_| STORAGE)?;
    result.map(Some)
}

fn save(entry: &keyring::Entry, account: &Account) -> Result<(), &'static str> {
    let mut secret = serde_json::to_vec(account).map_err(|_| STORAGE)?;
    let result = floe::profile::vault::store_secret(entry, &mut secret).map_err(|_| STORAGE);
    secret.zeroize();
    result
}

// Old versions wrote plaintext. Never automatically send credentials from an
// untrusted file. Ask for a fresh connection after retiring that file.
fn retire_legacy(path: &Path) -> Result<bool, &'static str> {
    match fs::remove_file(path) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(_) => Err(STORAGE),
    }
}

fn run(entry: &keyring::Entry, request: Request) -> Result<Reply, &'static str> {
    match request {
        Request::Disconnect => {
            floe::profile::vault::delete(entry).map_err(|_| STORAGE)?;
            Ok(Reply::default())
        }
        Request::Connect(account) => {
            let base = origin(&account.school)?;
            let token = validate_token(&account.token)?;
            let normalized = Account {
                school: base.origin().ascii_serialization(),
                token: token.to_owned(),
            };
            let items = fetch_todos(&base, &normalized.token)?;
            save(entry, &normalized)?;
            Ok(Reply {
                connected: true,
                items,
                error: None,
            })
        }
        Request::Refresh => {
            let Some(account) = load(entry)? else {
                return Ok(Reply::default());
            };
            let items = fetch(&account)?;
            Ok(Reply {
                connected: true,
                items,
                error: None,
            })
        }
    }
}

// A fresh floe data directory must not discover another installation's
// account merely because both processes run under the same OS login.
fn account_id(path: &Path, create: bool) -> Result<Option<uuid::Uuid>, &'static str> {
    match super::local_profile().map_err(|_| STORAGE)?.read(path, 16) {
        Ok(bytes) => uuid::Uuid::from_slice(&bytes)
            .map(Some)
            .map_err(|_| STORAGE),
        Err(e) if e.kind() == io::ErrorKind::NotFound && create => {
            let id = uuid::Uuid::new_v4();
            super::session::write_atomic(path, id.as_bytes()).map_err(|_| STORAGE)?;
            Ok(Some(id))
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(STORAGE),
    }
}

pub(super) fn respond(request: Request) -> Reply {
    let mut connected = false;
    let act = || {
        let root = preferences::path().ok_or(STORAGE)?;
        let id = account_id(
            &root.with_file_name("canvas.id"),
            matches!(request, Request::Connect(_)),
        )?;
        let retired = retire_legacy(&root.with_file_name("canvas.json"))?;
        let Some(id) = id else {
            if retired && matches!(request, Request::Refresh) {
                return Err("Reconnect Canvas to save your token in the system credential store.");
            }
            return Ok(Reply::default());
        };
        let entry =
            keyring::Entry::new("org.floe.browser.canvas", &id.to_string()).map_err(|_| STORAGE)?;
        connected = !matches!(request, Request::Connect(_));
        run(&entry, request)
    };
    act().unwrap_or_else(|error| Reply {
        connected,
        error: Some(error),
        items: vec![],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_agent() -> ureq::Agent {
        ureq::Agent::config_builder()
            .proxy(None)
            .max_redirects(0)
            .redirect_auth_headers(RedirectAuthHeaders::Never)
            .save_redirect_history(false)
            .user_agent("floe")
            .timeout_connect(Some(Duration::from_secs(5)))
            .timeout_global(Some(Duration::from_secs(5)))
            .http_status_as_error(false)
            .build()
            .into()
    }

    #[test]
    fn canvas_reply_drops_secret_links_and_refuses_reflected_bearers() {
        let base = origin("https://school.example").unwrap();
        let reflected = br#"[{"title":"fixture","html_url":"/courses/7"}]"#;
        assert_eq!(safe_reply(&base, reflected, "fixture").unwrap_err(), FORMAT);
        let private_link = br#"[{"title":"read","html_url":"/courses/7?access_token=private"}]"#;
        assert!(safe_reply(&base, private_link, "fixture")
            .unwrap()
            .is_empty());
    }

    #[test]
    fn canvas_agent_enforces_https_only_tls_and_no_redirects() {
        let agent = build_agent();
        let cfg = agent.config();
        assert!(cfg.https_only());
        assert_eq!(cfg.max_redirects(), 0);
        assert_eq!(cfg.redirect_auth_headers(), RedirectAuthHeaders::Never);
        assert!(!cfg.save_redirect_history());
        assert!(cfg.tls_config().use_sni());
        assert!(!cfg.tls_config().disable_verification());
    }

    #[test]
    fn canvas_fetch_todos_refuses_plaintext_http_even_on_loopback() {
        let base = Url::parse("http://127.0.0.1:9/").unwrap();
        assert_eq!(fetch_todos(&base, "fixture-token").unwrap_err(), SCHOOL);
    }

    #[test]
    fn canvas_transport_requests_todos_and_refuses_redirects_bad_type_and_auth_errors() {
        use std::io::{BufRead, BufReader, Write};
        use std::net::TcpListener;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = Url::parse(&format!("http://{}/", listener.local_addr().unwrap())).unwrap();
        let server = std::thread::spawn(move || {
            let responses = [
                ("200 OK", "application/json; charset=utf-8", "[]"),
                ("200 OK", "text/html; charset=utf-8", "<html>login</html>"),
                ("302 Found", "application/json", "[]"),
                ("401 Unauthorized", "application/json", "{}"),
                ("403 Forbidden", "application/json", "{}"),
                ("429 Too Many Requests", "application/json", "{}"),
                ("500 Internal Server Error", "application/json", "{}"),
            ];
            for (status, content_type, body) in responses {
                let (mut conn, _) = listener.accept().unwrap();
                let mut lines = BufReader::new(&conn).lines().map(Result::unwrap);
                assert_eq!(
                    lines.next().unwrap(),
                    "GET /api/v1/users/self/todo?per_page=100 HTTP/1.1"
                );
                let headers: Vec<String> = lines.take_while(|line| !line.is_empty()).collect();
                assert!(!headers.iter().any(|line| {
                    let line = line.to_ascii_lowercase();
                    line.starts_with("referer:") || line.starts_with("cookie:")
                }));
                assert!(headers
                    .iter()
                    .any(|line| line.eq_ignore_ascii_case("Authorization: Bearer fixture")));
                assert!(headers
                    .iter()
                    .any(|line| line.eq_ignore_ascii_case("Accept: application/json")));
                assert!(headers
                    .iter()
                    .any(|line| line.eq_ignore_ascii_case("Cache-Control: no-store")));
                assert!(headers
                    .iter()
                    .any(|line| line.eq_ignore_ascii_case("User-Agent: floe")));
                write!(
                    conn,
                    "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nLocation: https://other.invalid/login\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            }
        });
        let agent = test_agent();
        assert!(send_todos_request(&agent, &base, "fixture")
            .unwrap()
            .is_empty());
        assert_eq!(
            send_todos_request(&agent, &base, "fixture").unwrap_err(),
            FORMAT
        );
        assert_eq!(
            send_todos_request(&agent, &base, "fixture").unwrap_err(),
            FORMAT
        );
        assert_eq!(
            send_todos_request(&agent, &base, "fixture").unwrap_err(),
            ACCESS
        );
        assert_eq!(
            send_todos_request(&agent, &base, "fixture").unwrap_err(),
            ACCESS
        );
        assert_eq!(
            send_todos_request(&agent, &base, "fixture").unwrap_err(),
            BUSY
        );
        assert_eq!(
            send_todos_request(&agent, &base, "fixture").unwrap_err(),
            NETWORK
        );
        server.join().unwrap();
    }

    #[test]
    fn canvas_todos_use_assignment_links_and_sort_undated_last() {
        let base = origin("https://school.instructure.com").unwrap();
        let items = parse(&base, br#"[
          {"title":"Read","html_url":"/courses/1/pages/read","course":{"name":"Art"}},
          {"context_name":"Physics","course_id":3,"assignment":{"id":7,"name":"Lab","points_possible":0,"due_at":"2026-12-31T20:00:00Z"}},
          {"assignment":{"name":"Essay","html_url":"/assignments/2","points_possible":2.5,"due_at":"2026-12-28T09:00:00Z"},"html_url":"/wrong"},
          {"title":"External","html_url":"https://other.invalid"},
          {"title":"Downgrade","html_url":"http://school.instructure.com/courses/1"},
          {"title":"Userinfo","html_url":"https://u:p@school.instructure.com/courses/1"},
          {"title":"Unsafe","html_url":"javascript:alert(1)"}, {}
        ]"#).unwrap();
        assert_eq!(items.len(), 3);
        assert_eq!(items[0].title, "Essay");
        assert_eq!(items[0].points, Some(2.5));
        assert!(items[0].url.ends_with("/assignments/2"));
        assert_eq!(items[1].course, "Physics");
        assert_eq!(items[1].points, Some(0.));
        assert_eq!(
            items[1].url,
            "https://school.instructure.com/courses/3/assignments/7"
        );
        assert_eq!(items[2].course, "Art");
        assert!(parse(&base, b"[]").unwrap().is_empty());
        assert!(parse(&base, b"{}").is_err());

        let http_base = Url::parse("http://school.instructure.com/").unwrap();
        assert!(parse(
            &http_base,
            br#"[{"title":"Read","html_url":"/courses/1/pages/read"}]"#
        )
        .unwrap()
        .is_empty());
    }

    #[test]
    fn canvas_rejects_ambiguous_origins_bad_tokens_and_redacts_credentials() {
        for bad in [
            "http://school.edu",
            "ftp://school.edu",
            "https://a:b@school.edu",
            "https://a@school.edu",
            "https://school.edu/login",
            "https://school.edu//",
            "https://school.edu?redirect=x",
            "https://school.edu?",
            "https://school.edu#frag",
            "https://school.edu#",
            "https://localhost",
            "https://sub.localhost",
            "https://127.0.0.1",
            "https://0.0.0.0",
            "https://169.254.169.254",
            "https://[::1]",
            "https://[fe80::1]",
            "https://[::ffff:127.0.0.1]",
            "https://school.edu/..",
        ] {
            assert!(origin(bad).is_err(), "expected rejection for {bad}");
        }
        assert_eq!(
            origin("https://SCHOOL.INSTRUCTURE.COM:443/")
                .unwrap()
                .as_str(),
            "https://school.instructure.com/"
        );
        assert_eq!(
            origin("https://canvas.school.edu:8443").unwrap().as_str(),
            "https://canvas.school.edu:8443/"
        );
        let long_origin = format!("https://{}.edu", "a".repeat(MAX_ORIGIN_LEN));
        assert!(origin(&long_origin).is_err());

        let long_token = "t".repeat(MAX_TOKEN_LEN + 1);
        for bad_token in ["", "   ", "a b", "a\nb", "a\rb", "t\u{0000}", &long_token] {
            assert!(validate_token(bad_token).is_err());
        }
        assert_eq!(validate_token("  valid-token  ").unwrap(), "valid-token");

        let account = Account {
            school: "https://private-school.example".into(),
            token: "private-test".into(),
        };
        assert!(!format!("{account:?}").contains("private-test"));
        assert!(!format!("{account:?}").contains("private-school"));
        let request = Request::Connect(account);
        assert!(!format!("{request:?}").contains("private-test"));
        assert!(!format!("{request:?}").contains("private-school"));
    }

    #[test]
    fn fresh_data_directories_do_not_share_canvas_accounts() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("one/canvas.id");
        let other = dir.path().join("two/canvas.id");
        assert_eq!(account_id(&path, false).unwrap(), None);
        let first = account_id(&path, true).unwrap().unwrap();
        assert_eq!(account_id(&path, false).unwrap(), Some(first));
        assert_ne!(account_id(&other, true).unwrap(), Some(first));
        assert_ne!(fs::read(&path).unwrap(), first.as_bytes());
        fs::write(&path, "invalid").unwrap();
        assert_eq!(account_id(&path, true).unwrap_err(), STORAGE);
    }

    #[test]
    fn canvas_disconnect_and_storage_hygiene() {
        let entry =
            keyring::Entry::new_with_credential(Box::<keyring::mock::MockCredential>::default());
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("canvas.json");
        fs::write(
            &path,
            br#"{"school":"https://old.example","token":"fixture"}"#,
        )
        .unwrap();
        assert!(retire_legacy(&path).unwrap());
        assert!(!path.exists());
        assert!(load(&entry).unwrap().is_none());
        let account = Account {
            school: "https://school.example".into(),
            token: "private-fixture".into(),
        };
        save(&entry, &account).unwrap();
        let restored = load(&entry).unwrap().unwrap();
        assert_eq!(restored.school, account.school);
        assert_eq!(restored.token, account.token);
        assert!(dir.path().read_dir().unwrap().next().is_none());
        entry
            .set_secret(br#"{"school":"http://school.test","token":"fixture"}"#)
            .unwrap();
        assert_eq!(run(&entry, Request::Refresh).unwrap_err(), SCHOOL);
        entry.set_secret(b"private-fixture").unwrap();
        assert_eq!(load(&entry).unwrap_err(), STORAGE);
        run(&entry, Request::Disconnect).unwrap();
        assert!(load(&entry).unwrap().is_none());
    }
}
