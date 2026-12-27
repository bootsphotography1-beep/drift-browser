//! Canvas credentials stay in the native host. Only sanitized rows and fixed
//! error messages cross back into the trusted chrome document.
use floe::preferences;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    fs,
    io::{self, Write},
    path::Path,
    time::Duration,
};
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
use url::Url;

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
pub(super) struct Account {
    school: String,
    token: String,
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

const SCHOOL: &str = "Enter your school’s HTTPS Canvas URL without a page path.";
const ACCESS: &str = "Canvas declined access. Check your school and token.";
const NETWORK: &str = "Can’t reach Canvas. Check your connection and try again.";
const FORMAT: &str = "This school didn’t return a Canvas to-do list.";
const STORAGE: &str = "Can’t access your local Canvas settings.";

fn origin(school: &str) -> Result<Url, &'static str> {
    let url = Url::parse(school.trim()).map_err(|_| SCHOOL)?;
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
    Ok(url)
}

fn parse(base: &Url, bytes: &[u8]) -> Result<Vec<Item>, &'static str> {
    let todos: Vec<Value> = serde_json::from_slice(bytes).map_err(|_| FORMAT)?;
    let mut items = Vec::new();
    for todo in todos {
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
            .filter(|u| {
                u.origin() == base.origin() && u.username().is_empty() && u.password().is_none()
            })
            .or_else(|| {
                base.join(&format!(
                    "/courses/{}/assignments/{}",
                    course_id?,
                    a["id"].as_u64()?
                ))
                .ok()
            });
        let Some(url) = link else { continue };
        let course = todo["context_name"]
            .as_str()
            .or_else(|| todo["course"]["name"].as_str())
            .map(String::from)
            .unwrap_or_else(|| {
                course_id.map_or_else(|| "Canvas".into(), |id| format!("Course {id}"))
            });
        items.push(Item {
            title: title.into(),
            course,
            url: url.into(),
            points: a["points_possible"].as_f64(),
            due: a["due_at"]
                .as_str()
                .or_else(|| todo["due_at"].as_str())
                .map(String::from),
        });
    }
    items.sort_by(|a, b| (a.due.is_none(), &a.due).cmp(&(b.due.is_none(), &b.due)));
    Ok(items)
}

fn fetch(account: &Account) -> Result<Vec<Item>, &'static str> {
    let base = origin(&account.school)?;
    fetch_todos(base, account.token.trim())
}

fn fetch_todos(base: Url, token: &str) -> Result<Vec<Item>, &'static str> {
    if token.is_empty() || !token.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(ACCESS);
    }
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .tls_config(
            TlsConfig::builder()
                .provider(TlsProvider::NativeTls)
                .root_certs(RootCerts::PlatformVerifier)
                .build(),
        )
        .timeout_global(Some(Duration::from_secs(15)))
        .max_redirects(0)
        .http_status_as_error(false)
        .build()
        .into();
    let endpoint = base
        .join("/api/v1/users/self/todo?per_page=100")
        .map_err(|_| SCHOOL)?;
    let mut auth =
        ureq::http::HeaderValue::from_str(&format!("Bearer {token}")).map_err(|_| ACCESS)?;
    auth.set_sensitive(true);
    let mut response = agent
        .get(endpoint.as_str())
        .header("Authorization", auth)
        .header("Accept", "application/json")
        .call()
        .map_err(|_| NETWORK)?;
    match response.status().as_u16() {
        200 => (),
        401 | 403 => return Err(ACCESS),
        429 => return Err("Canvas is busy. Try refreshing in a few minutes."),
        500..=599 => return Err(NETWORK),
        _ => return Err(FORMAT),
    }
    let body = response
        .body_mut()
        .with_config()
        .limit(8 * 1024 * 1024)
        .read_to_vec()
        .map_err(|_| NETWORK)?;
    parse(&base, &body)
}

fn save(path: &Path, account: &Account) -> io::Result<()> {
    let mut options = fs::OpenOptions::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let tmp = path.with_extension(uuid::Uuid::new_v4().to_string());
    let mut file = options.write(true).create_new(true).open(&tmp)?;
    let written = file.write_all(&serde_json::to_vec(account)?);
    drop(file);
    let result = written.and_then(|_| fs::rename(&tmp, path));
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}

fn run(path: &Path, request: Request) -> Result<Reply, &'static str> {
    match request {
        Request::Disconnect => {
            match fs::remove_file(path) {
                Ok(()) => (),
                Err(e) if e.kind() == io::ErrorKind::NotFound => (),
                Err(_) => return Err(STORAGE),
            }
            Ok(Reply::default())
        }
        Request::Connect(account) => {
            let items = fetch(&account)?;
            save(path, &account).map_err(|_| STORAGE)?;
            Ok(Reply {
                connected: true,
                items,
                error: None,
            })
        }
        Request::Refresh => {
            let data = match fs::read(path) {
                Ok(data) => data,
                Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Reply::default()),
                Err(_) => return Err(STORAGE),
            };
            let account = serde_json::from_slice(&data).map_err(|_| STORAGE)?;
            let items = fetch(&account)?;
            Ok(Reply {
                connected: true,
                items,
                error: None,
            })
        }
    }
}

pub(super) fn respond(request: Request) -> Reply {
    let Some(path) = preferences::path().map(|p| p.with_file_name("canvas.json")) else {
        return Reply {
            error: Some(STORAGE),
            ..Reply::default()
        };
    };
    run(&path, request).unwrap_or_else(|error| Reply {
        connected: path.exists(),
        error: Some(error),
        items: vec![],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canvas_transport_requests_todos_and_refuses_redirects_and_auth_errors() {
        use std::io::{BufRead, BufReader};
        use std::net::TcpListener;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = Url::parse(&format!("http://{}", listener.local_addr().unwrap())).unwrap();
        let server = std::thread::spawn(move || {
            for status in ["200 OK", "302 Found", "401 Unauthorized"] {
                let (mut conn, _) = listener.accept().unwrap();
                let mut lines = BufReader::new(&conn).lines().map(Result::unwrap);
                assert_eq!(
                    lines.next().unwrap(),
                    "GET /api/v1/users/self/todo?per_page=100 HTTP/1.1"
                );
                assert!(lines
                    .take_while(|line| !line.is_empty())
                    .any(|line| line.eq_ignore_ascii_case("Authorization: Bearer fixture")));
                write!(conn,"HTTP/1.1 {status}\r\nLocation: /login\r\nContent-Length: 2\r\nConnection: close\r\n\r\n[]").unwrap();
            }
        });
        assert!(fetch_todos(base.clone(), "fixture").unwrap().is_empty());
        assert_eq!(fetch_todos(base.clone(), "fixture").unwrap_err(), FORMAT);
        assert_eq!(fetch_todos(base, "fixture").unwrap_err(), ACCESS);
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
    }

    #[test]
    fn canvas_rejects_ambiguous_origins_and_redacts_credentials() {
        for bad in [
            "http://school.edu",
            "https://a:b@school.edu",
            "https://school.edu/login",
            "https://school.edu?redirect=x",
        ] {
            assert!(origin(bad).is_err());
        }
        let request = Request::Connect(Account {
            school: "invalid".into(),
            token: "private-test".into(),
        });
        assert!(!format!("{request:?}").contains("private-test"));
    }

    #[test]
    fn canvas_disconnect_removes_local_credentials() {
        let path = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        assert!(!run(&path, Request::Refresh).unwrap().connected);
        save(
            &path,
            &Account {
                school: "https://school.test".into(),
                token: "test".into(),
            },
        )
        .unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(&path).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        assert!(!run(&path, Request::Disconnect).unwrap().connected);
        assert!(!path.exists());
    }
}
