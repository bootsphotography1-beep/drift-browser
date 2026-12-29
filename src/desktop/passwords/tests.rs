use super::*;

const SITE: &str = "https://example.org";

#[test]
fn only_https_and_two_explicit_http_loopbacks() {
    for url in [
        "https://example.org/login",
        "http://localhost:8443",
        "http://127.0.0.1",
    ] {
        assert!(origin(url).is_some());
    }
    for url in [
        "http://example.org",
        "file:///example",
        "http://localhost.evil.test",
        "http://127.0.0.2",
        "http://[::1]",
        "https://user@example.org",
        "data:text/plain,example",
    ] {
        assert!(origin(url).is_none());
    }
}

#[test]
fn native_sender_rejects_foreign_frames_and_forged_or_malformed_messages() {
    let data = json!([
        SITE,
        format!("_floe_{}", Uuid::new_v4()),
        "save",
        "alice",
        "synthetic-password"
    ]);
    let body = format!("view:{data}");
    let accepted = form("https://EXAMPLE.org:443/login", &body, "view").unwrap();
    assert!(!format!("{accepted:?}").contains("synthetic-password"));
    assert!(form(SITE, &body, "other-view").is_none());
    for frame in [
        "about:srcdoc",
        "https://example.org.evil.test",
        "https://child.example.org",
        "https://example.org:8443",
        "http://example.org",
    ] {
        assert!(form(frame, &body, "view").is_none());
    }
    assert!(form(SITE, &body.replace("save", "fill"), "view").is_none());
    assert!(form(SITE, &body.replace("synthetic-password", ""), "view").is_none());
    assert!(form(SITE, &body.replace("alice", "synthetic-password"), "view").is_none());
}

fn request(op: Operation) -> Request {
    Request {
        tab: 3,
        space: 4,
        id: Uuid::new_v4(),
        since: Instant::now(),
        op,
        account: (SITE.into(), "alice".into()),
    }
}

#[test]
fn no_action_survives_denial_stale_confirmation_or_wrong_context() {
    for op in [
        Operation::Unlock,
        Operation::Import,
        Operation::Copy,
        Operation::Edit("alice".into(), Secret::new("fixture-new".into())),
        Operation::Delete,
        Operation::Reveal("list".into(), 0),
        Operation::Fill("field".into()),
    ] {
        let page = matches!(op, Operation::Fill(_));
        let url = if page { SITE } else { SETTINGS };
        let mut r = request(op);
        assert!(r.authorize(r.id, true, 3, 4, url).is_some());
        assert!(r.authorize(r.id, false, 3, 4, url).is_none());
        assert!(r.authorize(Uuid::new_v4(), true, 3, 4, url).is_none());
        assert!(r.authorize(r.id, true, 5, 4, url).is_none());
        assert!(r.authorize(r.id, true, 3, 5, url).is_none());
        assert!(r
            .authorize(r.id, true, 3, 4, if page { SETTINGS } else { SITE })
            .is_none());
        r.since -= LIFETIME;
        assert!(r.authorize(r.id, true, 3, 4, url).is_none());
    }
}

#[test]
fn fill_rechecks_exact_scheme_host_and_port_after_verification() {
    let r = request(Operation::Fill("field".into()));
    for url in [
        "https://example.org:444",
        "https://accounts.example.org",
        "https://example.org.evil.test",
        "http://example.org",
        "https://example.org@evil.test",
        "https://exаmple.org",
        "about:blank",
    ] {
        assert!(r.authorize(r.id, true, 3, 4, url).is_none());
    }
    assert!(r
        .authorize(r.id, true, 3, 4, "https://example.org:443/path")
        .is_some());
}

#[test]
fn save_offer_has_a_bounded_review_window_and_no_secret_in_chrome() {
    let mut vault = Vault {
        offer: Some(Offer {
            tab: 3,
            space: 4,
            token: Uuid::new_v4().to_string(),
            since: Instant::now() - LIFETIME,
            form: Form {
                site: SITE.into(),
                key: String::new(),
                kind: Kind::Save,
                user: "alice".into(),
                secret: Secret::new("synthetic-password".into()),
            },
            users: vec![],
        }),
        ..Vault::default()
    };
    let prompt = vault.prompt().unwrap();
    assert_eq!(prompt["user"], "alice");
    assert!(!prompt.to_string().contains("synthetic-password"));
    let offer = vault.offer.as_mut().unwrap();
    assert!(!offer.expired());
    for page in [
        "https://idp.example.org",
        "https://callback.example.org:8443",
    ] {
        assert!(offer.remains(3, 4, Some(page), true));
        assert!(offer.remains(3, 4, Some(page), false));
        assert_eq!(offer.form.site, SITE);
    }
    assert!(!offer.remains(3, 5, Some(SITE), false));
    assert!(!offer.remains(4, 4, Some(SITE), false));
    assert!(!offer.remains(3, 4, None, false));
    assert!(!offer.remains(3, 4, Some(SETTINGS), false));
    offer.form.kind = Kind::Focus;
    assert!(offer.expired());
    offer.since = Instant::now();
    assert!(offer.remains(3, 4, Some(SITE), false));
    assert!(!offer.remains(3, 4, Some(SITE), true));
    assert!(!offer.remains(3, 4, Some("https://idp.example.org"), false));
    offer.form.kind = Kind::Save;
    offer.since = Instant::now() - SAVE_LIFETIME;
    assert!(offer.expired());
    assert!(!offer.remains(3, 4, Some(SITE), false));
}

#[test]
fn container_delete_requires_fresh_approval_in_the_original_window_context() {
    let mut r = request(Operation::DeleteContainer(12, [3; 16]));
    assert!(r.authorize(r.id, true, 3, 4, SITE).is_some());
    assert!(r.authorize(r.id, false, 3, 4, SITE).is_none());
    assert!(r.authorize(r.id, true, 3, 5, SITE).is_none());
    assert!(r.authorize(Uuid::new_v4(), true, 3, 4, SITE).is_none());
    r.since -= LIFETIME;
    assert!(r.authorize(r.id, true, 3, 4, SITE).is_none());
}
