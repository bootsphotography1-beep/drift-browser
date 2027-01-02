use super::{
    flow::{Leave, Memory, Task},
    manifest::{File, LARGEST, LIMIT},
    *,
};
use minisign::{KeyAlgorithm, KeyPair};

fn v(text: &str) -> Version {
    Version::parse(text).unwrap()
}

fn pair() -> KeyPair {
    KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519).unwrap()
}
fn keys(pairs: &[&KeyPair]) -> Keys {
    let lines: Vec<_> = pairs.iter().map(|p| p.pk.to_base64()).collect();
    Keys::read(&format!("A comment\n{}\n", lines.join("\n")))
}
fn sign(pair: &KeyPair, bytes: &[u8]) -> String {
    minisign::sign(None, &pair.sk, bytes, Some("floe test"), None)
        .unwrap()
        .into_string()
}

const TARGET: &str = "macos-arm64";
const BODY: &[u8] = b"a whole new floe";

fn file() -> File {
    File::describe(TARGET, "floe-0.3.0-macos-arm64.zip", &mut &*BODY).unwrap()
}
fn list(version: &str) -> Vec<u8> {
    serde_json::to_vec(&Manifest::new(&v(version), vec![file()]).unwrap()).unwrap()
}
fn offer(version: &str) -> Offer {
    Offer {
        version: v(version),
        file: file(),
        expires: u64::MAX,
    }
}

/* ---------- versions ---------- */

#[test]
fn versions_compare_by_number() {
    for (new, old) in [
        ("0.1.2", "0.1.1"),
        ("0.2.0", "0.1.99"),
        ("0.10.0", "0.9.0"),
        ("1.0.0", "0.99.99"),
        ("0.2.0", "0.2.0-beta.1"),
    ] {
        assert_eq!(newer(&v(new), &v(old)), Ok(()), "{new} after {old}");
    }
    for (new, old) in [
        ("0.1.1", "0.1.1"),
        ("0.1.0", "0.1.1"),
        ("0.9.0", "0.10.0"),
        ("0.1.1", "0.1.1+mac"),
    ] {
        assert_eq!(
            newer(&v(new), &v(old)),
            Err(Reason::Older),
            "{new} after {old}"
        );
    }
    for odd in ["0.9.0-beta", "0.9.0+1"] {
        assert_eq!(newer(&v(odd), &v("0.1.1")), Err(Reason::Malformed));
    }
}

#[test]
fn notes_and_files_are_only_ever_on_github() {
    assert_eq!(
        notes(&v("0.3.0")),
        "https://github.com/bootsphotography1-beep/drift-browser/releases/tag/v0.3.0"
    );
    assert_eq!(
        offer("0.3.0").url(),
        "https://github.com/bootsphotography1-beep/drift-browser/releases/download/v0.3.0/floe-0.3.0-macos-arm64.zip"
    );
}

/* ---------- the signed list ---------- */

#[test]
fn a_signed_list_is_an_offer() {
    let pair = pair();
    let bytes = list("0.3.0");
    let list = Manifest::open(&keys(&[&pair]), &bytes, &sign(&pair, &bytes)).unwrap();
    let mut expected = offer("0.3.0");
    expected.expires = list.expires;
    assert_eq!(list.offer(&v("0.1.1"), TARGET), Ok(expected));
    assert_eq!(list.offer(&v("0.1.1"), "windows-x64"), Err(Reason::Nothing));
}

#[test]
fn expiry_is_signed_required_and_checked() {
    let pair = pair();
    let mut list = Manifest::new(&v("0.3.0"), vec![file()]).unwrap();
    list.expires = 1;
    let bytes = serde_json::to_vec(&list).unwrap();
    let signature = sign(&pair, &bytes);
    let known = keys(&[&pair]);
    let expired = Manifest::open(&known, &bytes, &signature).unwrap();
    assert_eq!(expired.offer(&v("0.1.0"), TARGET), Err(Reason::Expired));
    list.expires = u64::MAX;
    assert_eq!(
        Manifest::open(&known, &serde_json::to_vec(&list).unwrap(), &signature),
        Err(Reason::Unsigned)
    );
    let mut value = serde_json::to_value(list).unwrap();
    value.as_object_mut().unwrap().remove("expires");
    let bytes = serde_json::to_vec(&value).unwrap();
    assert_eq!(
        Manifest::open(&known, &bytes, &sign(&pair, &bytes)),
        Err(Reason::Malformed)
    );
}

#[test]
fn a_signed_list_never_leads_back() {
    let pair = pair();
    let bytes = list("0.3.0");
    let list = Manifest::open(&keys(&[&pair]), &bytes, &sign(&pair, &bytes)).unwrap();
    for running in ["0.3.0", "0.3.1", "1.0.0"] {
        assert_eq!(
            list.offer(&v(running), TARGET),
            Err(Reason::Older),
            "{running}"
        );
    }
}

#[test]
fn every_changed_byte_breaks_the_signature() {
    let pair = pair();
    let bytes = list("0.3.0");
    let signature = sign(&pair, &bytes);
    let known = keys(&[&pair]);
    for at in 0..bytes.len() {
        let mut changed = bytes.clone();
        changed[at] ^= 1;
        assert_eq!(
            Manifest::open(&known, &changed, &signature),
            Err(Reason::Unsigned)
        );
    }
    for changed in [&bytes[..bytes.len() - 1], &[&bytes[..], b" "].concat(), b""] {
        assert_eq!(
            Manifest::open(&known, changed, &signature),
            Err(Reason::Unsigned)
        );
    }
}

#[test]
fn a_changed_signature_is_none() {
    let pair = pair();
    let bytes = list("0.3.0");
    let good = sign(&pair, &bytes);
    let known = keys(&[&pair]);
    let lines: Vec<_> = good.lines().collect();
    // The comment under the signature is signed as well.
    let comment = good.replace("floe test", "floe tess");
    let swapped = [lines[0], lines[3], lines[2], lines[1]].join("\n");
    let short = lines[..2].join("\n");
    let other = sign(&pair, &list("0.4.0"));
    for bad in [comment, swapped, short, other, String::new(), "{}".into()] {
        assert_eq!(
            Manifest::open(&known, &bytes, &bad),
            Err(Reason::Unsigned),
            "{bad}"
        );
    }
}

#[test]
fn only_a_known_key_counts() {
    let (ours, next, theirs) = (pair(), pair(), pair());
    let bytes = list("0.3.0");
    let foreign = sign(&theirs, &bytes);
    assert_eq!(
        Manifest::open(&keys(&[&ours]), &bytes, &foreign),
        Err(Reason::Unsigned)
    );
    // While a new key takes over, both are known.
    let both = keys(&[&ours, &next]);
    for pair in [&ours, &next] {
        assert!(Manifest::open(&both, &bytes, &sign(pair, &bytes)).is_ok());
    }
    assert_eq!(
        Manifest::open(&both, &bytes, &foreign),
        Err(Reason::Unsigned)
    );
    // Without a key nothing is accepted.
    let none = Keys::read("floe update key: none yet.\n");
    assert!(none.is_empty());
    assert_eq!(
        Manifest::open(&none, &bytes, &sign(&ours, &bytes)),
        Err(Reason::Unsigned)
    );
}

#[test]
fn a_signature_does_not_excuse_nonsense() {
    let pair = pair();
    let known = keys(&[&pair]);
    let good: serde_json::Value = serde_json::from_slice(&list("0.3.0")).unwrap();
    let open = |value: &serde_json::Value| {
        let bytes = serde_json::to_vec(value).unwrap();
        Manifest::open(&known, &bytes, &sign(&pair, &bytes)).map(|_| ())
    };
    assert_eq!(open(&good), Ok(()));
    let change = |path: &str, to: serde_json::Value| {
        let mut value = good.clone();
        *value.pointer_mut(path).unwrap() = to;
        value
    };
    let long = "a".repeat(200) + ".zip";
    for (path, to) in [
        ("/schema", serde_json::Value::from(2)),
        ("/app", "org.other.app".into()),
        ("/version", "latest".into()),
        ("/version", "0.3.0-beta".into()),
        ("/version", "0.3.0+1".into()),
        ("/version", "../../evil".into()),
        ("/files/0/name", "../floe.zip".into()),
        ("/files/0/name", "a/floe.zip".into()),
        ("/files/0/name", "a\\floe.zip".into()),
        ("/files/0/name", "floe..zip".into()),
        ("/files/0/name", ".floe.zip".into()),
        ("/files/0/name", "-floe.zip".into()),
        ("/files/0/name", "floe.zip?x=1".into()),
        ("/files/0/name", "floe.zip\u{0}".into()),
        ("/files/0/name", long.as_str().into()),
        ("/files/0/name", "".into()),
        ("/files/0/size", 0.into()),
        ("/files/0/size", (LARGEST + 1).into()),
        ("/files/0/sha256", "00".into()),
        ("/files/0/sha256", "A".repeat(64).into()),
        ("/files/0/target", "".into()),
    ] {
        assert_eq!(
            open(&change(path, to.clone())),
            Err(Reason::Malformed),
            "{path} {to}"
        );
    }
    // Two files for the same computer would leave the choice to chance.
    let mut twice = good.clone();
    let again = twice["files"][0].clone();
    twice["files"].as_array_mut().unwrap().push(again);
    assert_eq!(open(&twice), Err(Reason::Malformed));
    let huge = vec![b' '; LIMIT as usize + 1];
    assert_eq!(
        Manifest::open(&known, &huge, &sign(&pair, &huge)),
        Err(Reason::Malformed)
    );
}

#[test]
fn review_rejects_names_that_alias_devices_or_updater_state() {
    for name in [
        "con.exe",
        "NUL.zip",
        "com1.zip",
        "LPT9.exe",
        "setup.exe.",
        "FLOE-update.json",
        "floe-update.json.minisig",
        "outcome.json",
        "helper",
        "before",
    ] {
        let mut item = file();
        item.name = name.into();
        assert_eq!(
            Manifest::new(&v("0.3.0"), vec![item]),
            Err(Reason::Malformed),
            "{name}"
        );
    }
}

#[test]
fn review_the_offline_verifier_enforces_the_network_signature_limit() {
    let pair = pair();
    let bytes = list("0.3.0");
    let mut signature = sign(&pair, &bytes);
    signature.insert_str(0, &" ".repeat(4096));
    assert!(Manifest::open(&keys(&[&pair]), &bytes, &signature).is_err());
}

#[test]
fn only_the_listed_file_matches() {
    let file = file();
    assert_eq!(file.matches(&mut &*BODY), Ok(()));
    for other in [
        &b"a whole new fl0e"[..],
        b"a whole new flo",
        b"a whole new floe!",
        b"",
    ] {
        assert_eq!(file.matches(&mut &*other), Err(Reason::Mismatch));
    }
}

/* ---------- the flow ---------- */

fn flow(running: &str) -> Flow {
    Flow::new(v(running), Memory::default(), None)
}
fn at(phase: Phase) -> Flow {
    let mut f = flow("0.1.1");
    f.found(offer("0.3.0"));
    assert!(f.approve(offer("0.3.0"), false).is_some());
    f.progress(5);
    if phase != (Phase::Downloading { got: 5 }) {
        f.downloaded();
    }
    match phase {
        Phase::Ready => f.checked(),
        Phase::Failed(why) => f.failed(why),
        _ => {}
    }
    assert_eq!(f.phase(), phase);
    f
}

#[test]
fn one_press_goes_all_the_way_to_ready_and_the_next_restarts() {
    let mut f = flow("0.1.1");
    assert_eq!((f.phase(), f.press(), f.leave()), (Phase::Idle, None, None));
    assert!(f.found(offer("0.3.0")));
    assert!(f.prompt());
    assert_eq!(f.press(), Some(Task::Confirm(offer("0.3.0"), false)));
    assert!(f.approve(offer("0.3.0"), false).is_some());
    assert!(!f.prompt(), "the button says the rest");
    assert_eq!(f.press(), None, "it is on its way already");
    assert!(
        f.progress(10) && !f.progress(10) && !f.progress(4),
        "never backwards"
    );
    assert_eq!(f.leave(), None);
    f.downloaded();
    assert_eq!(
        (f.phase(), f.press(), f.leave()),
        (Phase::Checking, None, None)
    );
    f.checked();
    assert_eq!(f.phase(), Phase::Ready);
    assert_eq!(f.press(), Some(Task::Restart));
    assert_eq!(
        f.leave(),
        Some(Leave {
            offer: offer("0.3.0"),
            reopen: true
        })
    );
}

#[test]
fn nothing_is_installed_that_was_not_checked() {
    for phase in [
        Phase::Downloading { got: 5 },
        Phase::Checking,
        Phase::Failed(Reason::Mismatch),
    ] {
        assert_eq!(at(phase).leave(), None, "{phase:?}");
    }
    // No other state turns into this one.
    let mut f = at(Phase::Downloading { got: 5 });
    f.checked();
    assert_eq!(f.phase(), Phase::Downloading { got: 5 });
    let mut f = at(Phase::Failed(Reason::Unsigned));
    f.downloaded();
    f.checked();
    assert_eq!(f.phase(), Phase::Failed(Reason::Unsigned));
}

#[test]
fn the_flow_refuses_what_is_not_newer() {
    for version in ["0.1.1", "0.1.0", "0.0.9", "0.9.0-beta"] {
        let mut f = flow("0.1.1");
        assert!(!f.found(offer(version)), "{version}");
        assert_eq!(
            (f.phase(), f.press(), f.postpone()),
            (Phase::Idle, None, None)
        );
    }
}

#[test]
fn a_failure_can_be_tried_again() {
    let mut f = at(Phase::Failed(Reason::Offline));
    assert_eq!(f.press(), Some(Task::Confirm(offer("0.3.0"), false)));
    assert!(f.approve(offer("0.3.0"), false).is_some());
    assert_eq!(f.phase(), Phase::Downloading { got: 0 });
    // A check that finds the same one again does not take the reason away.
    let mut f = at(Phase::Failed(Reason::Offline));
    assert!(!f.found(offer("0.3.0")));
    assert_eq!(f.phase(), Phase::Failed(Reason::Offline));
    assert!(f.found(offer("0.4.0")));
    assert_eq!(f.phase(), Phase::Available);
}

#[test]
fn a_newer_authenticated_release_invalidates_pending_approval() {
    for phase in [Phase::Downloading { got: 5 }, Phase::Checking, Phase::Ready] {
        let mut f = at(phase);
        assert!(f.found(offer("0.4.0")));
        assert_eq!(
            (f.phase(), f.offer()),
            (Phase::Available, Some(&offer("0.4.0")))
        );
        assert_eq!(f.leave(), None);
    }
    // One that was taken back does not replace the newer one.
    let mut f = flow("0.1.1");
    assert!(f.found(offer("0.3.0")) && !f.found(offer("0.2.0")));
}

#[test]
fn review_restart_preserves_the_highest_offer_seen() {
    let mut first = flow("0.1.0");
    assert!(first.found(offer("0.3.0")));
    // Persistence must not depend on the renderer acknowledging the prompt.
    assert!(!first.found(offer("0.2.0")));
    let mut next = Flow::new(v("0.1.0"), first.memory().clone(), None);
    assert!(!next.found(offer("0.2.0")));
    assert!(!next.found(offer("0.3.0")));
    assert!(next.found(offer("0.4.0")));
}

#[test]
fn approval_is_specific_and_lost_on_failure_or_a_higher_version() {
    let mut f = flow("0.1.1");
    let mut changed = offer("0.3.0");
    changed.file.sha256 = "0".repeat(64);
    assert!(f.found(offer("0.3.0")));
    assert!(f.approve(changed, false).is_none());
    assert!(f.found(offer("0.4.0")));
    assert!(f.approve(offer("0.3.0"), true).is_none());
    let mut f = at(Phase::Failed(Reason::Offline));
    f.press();
    f.downloaded();
    f.checked();
    assert!(f.leave().is_none());
    let mut f = at(Phase::Ready);
    assert!(f.observe(&v("0.4.0")));
    assert!(f.leave().is_none());
    let saved = serde_json::to_vec(f.memory()).unwrap();
    let mut next = Flow::new(v("0.1.1"), serde_json::from_slice(&saved).unwrap(), None);
    assert!(!next.found(offer("0.4.0")));
}

#[test]
fn the_prompt_comes_once_for_each_version() {
    let mut f = flow("0.1.1");
    f.found(offer("0.3.0"));
    assert_eq!(f.shown(), Some(Task::Save));
    assert!(f.prompt(), "it stays until it is answered");
    assert_eq!(f.shown(), None);
    f.dismiss();
    assert!(!f.prompt());
    assert_eq!(f.phase(), Phase::Available, "the button stays");

    let mut again = Flow::new(v("0.1.1"), f.memory().clone(), None);
    assert!(!again.found(offer("0.3.0")) && !again.prompt());
    assert!(
        again.found(offer("0.4.0")) && again.prompt(),
        "another version"
    );
}

#[test]
fn next_launch_installs_without_a_restart() {
    let quiet = Some(Leave {
        offer: offer("0.3.0"),
        reopen: false,
    });
    let mut f = flow("0.1.1");
    f.found(offer("0.3.0"));
    assert_eq!(f.postpone(), Some(Task::Confirm(offer("0.3.0"), true)));
    assert!(f.approve(offer("0.3.0"), true).is_some());
    f.progress(1);
    f.downloaded();
    f.checked();
    assert!(f.later());
    assert_eq!(f.leave(), quiet);
    // Ready, and chosen afterwards. Or floe was just closed.
    let mut f = at(Phase::Ready);
    assert_eq!(f.leave(), quiet);
    assert_eq!(f.postpone(), None);
    assert!(f.later());
    // It can still be had at once.
    assert_eq!(f.press(), Some(Task::Restart));
    assert!(f.leave().unwrap().reopen);
}

#[test]
fn the_note_after_an_update_comes_once() {
    assert!(!flow("0.3.0").fresh(), "a new profile was not updated");
    let ran = |version| Memory {
        ran: Some(v(version)),
        prompted: Some(v("0.3.0")),
        highest: None,
    };
    let mut f = Flow::new(v("0.3.0"), ran("0.1.1"), None);
    assert!(f.fresh());
    assert_eq!(f.memory().ran, Some(v("0.3.0")));
    assert!(!Flow::new(v("0.3.0"), f.memory().clone(), None).fresh());
    f.dismiss();
    assert!(!f.fresh());
    assert!(
        !Flow::new(v("0.3.0"), ran("0.4.0"), None).fresh(),
        "not after going back"
    );
}

#[test]
fn an_installation_that_broke_is_told_after_the_start() {
    let broke = Some((v("0.3.0"), Reason::Install));
    let mut f = Flow::new(v("0.1.1"), Memory::default(), broke.clone());
    assert_eq!(f.phase(), Phase::Idle);
    f.found(offer("0.3.0"));
    assert_eq!(f.phase(), Phase::Failed(Reason::Install));
    assert!(!f.prompt());
    // It went in after all, or there is a newer one by now.
    let mut f = Flow::new(v("0.3.0"), Memory::default(), broke.clone());
    f.found(offer("0.4.0"));
    assert_eq!(f.phase(), Phase::Available);
    let mut f = Flow::new(v("0.1.1"), Memory::default(), broke);
    f.found(offer("0.4.0"));
    assert_eq!(f.phase(), Phase::Available);
}

/* ---------- the network ---------- */

#[cfg(any(target_os = "windows", target_os = "macos"))]
mod network {
    use super::{super::fetch::*, *};
    use std::{
        collections::HashMap,
        io::{BufRead, BufReader, Write},
        net::TcpListener,
        sync::{Arc, Mutex},
    };
    use url::Url;

    #[test]
    fn only_the_places_of_github_releases_are_allowed() {
        for fine in [
            "https://GiThUb.Com:443/a",
            "https://github\u{3002}com/a",
            "https://%67ithub.com/a",
            "https://github.com/bootsphotography1-beep/drift-browser/releases/latest/download/a",
            "https://objects.githubusercontent.com/a?token=1",
            "https://release-assets.githubusercontent.com/a?token=1",
        ] {
            assert!(pinned(&Url::parse(fine).unwrap()), "{fine}");
        }
        for bad in [
            "https://github.com./a",
            "https://github.com%2e/a",
            "https://g\u{456}thub.com/a",
            "https://:pass@github.com/a",
            "https://objects.githubusercontent.com:444/a",
            "https://release-assets.githubusercontent.com./a",
            "http://github.com/a",
            "https://github.com:8443/a",
            "https://github.com.evil.test/a",
            "https://evilgithub.com/a",
            "https://raw.githubusercontent.com/a",
            "https://github.com@evil.test/a",
            "https://user@github.com/a",
            "https://gist.github.com/a",
            "https://api.github.com/a",
            "https://127.0.0.1/a",
            "file:///github.com/a",
        ] {
            assert!(!pinned(&Url::parse(bad).unwrap()), "{bad}");
        }
    }

    #[test]
    fn a_build_without_a_key_or_a_test_build_looks_for_nothing() {
        let quiet = Source {
            keys: keys(&[&pair()]),
            stand_in: None,
        };
        assert!(!quiet.ready());
        let keyless = Source {
            keys: Keys::read(""),
            stand_in: Url::parse("http://127.0.0.1:9/").ok(),
        };
        assert!(!keyless.ready());
    }

    type Web = HashMap<String, (u16, Vec<u8>)>;

    /// A stand-in for GitHub. The body of a redirect is where it leads.
    fn serve(web: Web) -> (Url, Arc<Mutex<Vec<String>>>) {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://127.0.0.1:{}/", server.local_addr().unwrap().port());
        let heard = Arc::new(Mutex::new(Vec::new()));
        let log = heard.clone();
        std::thread::spawn(move || {
            for stream in server.incoming() {
                let mut stream = stream.unwrap();
                let mut lines = BufReader::new(stream.try_clone().unwrap()).lines();
                let request: Vec<_> = (lines.by_ref().map_while(|l| l.ok()))
                    .take_while(|l| !l.is_empty())
                    .collect();
                let Some(first) = request.first() else {
                    continue;
                };
                let path = first.split(' ').nth(1).unwrap().to_owned();
                log.lock().unwrap().push(request.join("\n"));
                let (status, body) = web.get(&path).cloned().unwrap_or((404, vec![]));
                let (to, body) = match status {
                    302 => (
                        format!("Location: {}\r\n", String::from_utf8(body).unwrap()),
                        vec![],
                    ),
                    _ => (String::new(), body),
                };
                let head = format!(
                    "HTTP/1.1 {status} X\r\n{to}Content-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(&body);
            }
        });
        (Url::parse(&base).unwrap(), heard)
    }

    const AT: &str = "/bootsphotography1-beep/drift-browser/releases/";
    const NAME: &str = "floe-0.3.0-test.zip";

    fn release(pair: &KeyPair, version: &str, place: &str) -> Web {
        let file = File::describe(manifest::TARGET, NAME, &mut &*BODY).unwrap();
        let mut list = Manifest::new(&v(version), vec![file]).unwrap();
        list.expires = u64::MAX;
        let bytes = serde_json::to_vec(&list).unwrap();
        let signature = sign(pair, &bytes).into_bytes();
        HashMap::from([
            (format!("{AT}{place}/{MANIFEST}"), (200, bytes)),
            (format!("{AT}{place}/{SIGNATURE}"), (200, signature)),
            (format!("{AT}{place}/{NAME}"), (200, BODY.to_vec())),
        ])
    }
    fn source(pair: &KeyPair, base: Url) -> Source {
        Source {
            keys: keys(&[pair]),
            stand_in: Some(base),
        }
    }

    #[test]
    fn review_metadata_bodies_are_bounded_before_parsing() {
        let pair = pair();
        for (name, limit) in [(MANIFEST, LIMIT as usize), (SIGNATURE, 4096)] {
            let mut web = release(&pair, "0.3.0", "latest/download");
            web.insert(
                format!("{AT}latest/download/{name}"),
                (200, vec![b' '; limit + 1]),
            );
            let (base, heard) = serve(web);
            assert_eq!(
                source(&pair, base).check(&v("0.1.1")),
                Err(Reason::Malformed)
            );
            assert_eq!(
                heard.lock().unwrap().len(),
                if name == MANIFEST { 1 } else { 2 }
            );
        }
    }

    #[test]
    fn a_second_signed_list_cannot_change_the_approved_bytes() {
        let pair = pair();
        let mut web = release(&pair, "0.3.0", "latest/download");
        let other = File::describe(manifest::TARGET, NAME, &mut &b"a whole new fl0e"[..]).unwrap();
        let mut changed = Manifest::new(&v("0.3.0"), vec![other]).unwrap();
        changed.expires = u64::MAX;
        let bytes = serde_json::to_vec(&changed).unwrap();
        let signature = sign(&pair, &bytes);
        web.insert(format!("{AT}download/v0.3.0/{MANIFEST}"), (200, bytes));
        web.insert(
            format!("{AT}download/v0.3.0/{SIGNATURE}"),
            (200, signature.into_bytes()),
        );
        let (base, _) = serve(web);
        let source = source(&pair, base);
        let running = v("0.1.1");
        let offered = source.check(&running).unwrap();
        assert_eq!(
            source.list(&running, &offered, |_| panic!()),
            Err(Reason::Mismatch)
        );
    }

    #[test]
    fn a_release_is_found_and_brought_here() {
        let pair = pair();
        let mut web = release(&pair, "0.3.0", "latest/download");
        web.extend(release(&pair, "0.3.0", "download/v0.3.0"));
        // GitHub sends every download on to another address.
        let file = format!("{AT}download/v0.3.0/{NAME}");
        web.insert("/elsewhere".into(), (200, BODY.to_vec()));
        web.insert(file, (302, b"/elsewhere".to_vec()));
        let (base, heard) = serve(web);
        let source = source(&pair, base);
        assert_eq!(source.ready(), super::super::ENABLED);
        let offer = source.check(&v("0.1.1")).unwrap();
        assert_eq!(offer.version, v("0.3.0"));
        assert_eq!(source.check(&v("0.3.0")), Err(Reason::Older));
        source.list(&v("0.1.1"), &offer, |_| panic!()).unwrap();

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("floe.zip");
        let mut told = vec![];
        source
            .download(&offer, &path, |got| told.push(got))
            .unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), BODY);
        assert_eq!(told.last(), Some(&(BODY.len() as u64)));
        // It replaces nothing that is there already.
        assert_eq!(source.download(&offer, &path, |_| {}), Err(Reason::Storage));

        // Nothing in a request tells one reader from another.
        for request in heard.lock().unwrap().iter() {
            let request = request.to_lowercase();
            assert!(request.contains("user-agent: floe"), "{request}");
            for word in [
                "cookie",
                "referer",
                "authorization",
                "0.1.1",
                "windows",
                "mac",
            ] {
                let name = request.replace(&NAME.to_lowercase(), "");
                assert!(!name.contains(word), "{word} in {request}");
            }
        }
    }

    #[test]
    fn a_file_that_was_changed_is_removed_again() {
        let pair = pair();
        let file = format!("{AT}download/v0.3.0/{NAME}");
        for (status, body, why) in [
            (200, b"a whole new fl0e".to_vec(), Reason::Mismatch),
            (200, b"a whole new floe and more".to_vec(), Reason::Mismatch),
            (200, b"a whole".to_vec(), Reason::Offline),
            (404, vec![], Reason::Nothing),
            (500, vec![], Reason::Offline),
            (
                302,
                b"https://example.org/floe.zip".to_vec(),
                Reason::Elsewhere,
            ),
            (302, file.clone().into_bytes(), Reason::Elsewhere),
        ] {
            let mut web = release(&pair, "0.3.0", "latest/download");
            web.insert(file.clone(), (status, body));
            let (base, _) = serve(web);
            let source = source(&pair, base);
            let offer = source.check(&v("0.1.1")).unwrap();
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("floe.zip");
            assert_eq!(source.download(&offer, &path, |_| {}), Err(why));
            assert!(!path.exists());
        }
    }

    #[test]
    fn a_list_nobody_signed_or_of_another_version_is_refused() {
        let (ours, theirs) = (pair(), pair());
        let (base, _) = serve(release(&theirs, "0.3.0", "latest/download"));
        assert_eq!(
            source(&ours, base).check(&v("0.1.1")),
            Err(Reason::Unsigned)
        );
        // An old list, signed once, put under a new tag.
        let (base, _) = serve(release(&ours, "0.2.0", "download/v0.3.0"));
        let found = source(&ours, base).list(&v("0.1.1"), &offer("0.3.0"), |seen| {
            assert_eq!(seen, v("0.2.0"))
        });
        assert_eq!(found.map(|_| ()), Err(Reason::Mismatch));
        // No list at all, as in the releases before this one.
        let (base, _) = serve(HashMap::new());
        assert_eq!(source(&ours, base).check(&v("0.1.1")), Err(Reason::Nothing));
    }
}
