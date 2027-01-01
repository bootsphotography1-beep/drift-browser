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
                hint: String::new(),
                secret: Secret::new("synthetic-password".into()),
                place: About::default(),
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

fn message(kind: &str, user: &str, password: &str, hint: Option<&str>) -> Option<Form> {
    let key = format!("_floe_{}", Uuid::new_v4());
    let mut data = vec![SITE, &key, kind, user, password];
    data.extend(hint);
    form(SITE, &format!("view:{}", json!(data)), "view")
}

#[test]
fn registrable_domains_follow_the_public_suffix_list() {
    for (url, site) in [
        ("https://login.yahoo.com/a", "https://yahoo.com"),
        ("https://yahoo.com", "https://yahoo.com"),
        ("https://login.example.co.uk:8443", "https://example.co.uk"),
        ("https://ada.github.io", "https://ada.github.io"),
        ("https://github.io", "https://github.io"),
        ("https://192.0.2.7", "https://192.0.2.7"),
        ("https://[2001:db8::7]", "https://[2001:db8::7]"),
        ("http://127.0.0.1:8080", "http://127.0.0.1"),
        ("http://localhost:8080", "http://localhost"),
    ] {
        assert_eq!(registrable(url).as_deref(), Some(site), "{url}");
    }
    for url in ["http://yahoo.com", "about:blank", "https://a@yahoo.com", ""] {
        assert!(registrable(url).is_none(), "{url}");
    }
}

#[test]
fn a_typed_name_stays_with_its_tab_and_site_for_a_short_time() {
    let mut names = Names::default();
    names.note(3, "https://login.yahoo.com", "ada");
    names.note(4, SITE, "bob");
    assert_eq!(names.get(3, "https://www.yahoo.com/password"), Some("ada"));
    for (tab, page) in [
        (5, "https://login.yahoo.com"),
        (4, "https://login.yahoo.com"),
        (3, SITE),
        (3, "https://yahoo.com.evil.test"),
        (3, "http://login.yahoo.com"),
        (3, "about:blank"),
    ] {
        assert!(names.get(tab, page).is_none(), "{tab} {page}");
    }
    // Another page of the site keeps it. Another site, or no page, does not.
    names.expire(|_| Some("https://mail.yahoo.com".into()));
    assert!(names.0.contains_key(&3) && !names.0.contains_key(&4));
    names.expire(|_| None);
    assert!(names.0.is_empty());
    names.note(3, SITE, "ada");
    names.0.get_mut(&3).unwrap().since -= NAME_LIFETIME;
    assert!(names.get(3, SITE).is_none());
    names.expire(|_| Some(SITE.into()));
    assert!(names.0.is_empty());
    // The last one counts, and an emptied field takes it back.
    names.note(3, SITE, "ada");
    names.note(3, SITE, "bob");
    assert_eq!(names.get(3, SITE), Some("bob"));
    names.note(3, SITE, "");
    assert!(names.0.is_empty());
    names.note(3, SITE, "ada\u{202e}");
    assert!(names.0.is_empty());
    names.note(3, SITE, "ada");
    let mut vault = Vault {
        names,
        ..Vault::default()
    };
    vault.forget(3);
    assert!(vault.names.0.is_empty());
}

#[test]
fn the_name_comes_from_the_form_then_the_last_step_then_the_page() {
    let mut names = Names::default();
    let hint = Some("shown@example.org");
    let all = message("save", "form", "synthetic-password", hint).unwrap();
    let bare = message("save", "", "synthetic-password", hint).unwrap();
    let none = message("save", "", "synthetic-password", None).unwrap();
    assert_eq!(names.whose(3, &bare), "shown@example.org");
    assert_eq!(names.whose(3, &none), "");
    names.note(3, SITE, "typed");
    assert_eq!(names.whose(3, &all), "form");
    assert_eq!(names.whose(3, &bare), "typed");
    assert_eq!(names.whose(3, &none), "typed");
    assert_eq!(names.whose(4, &none), "");
    // A password in the wrong field is never shown as a name.
    names.note(3, SITE, "synthetic-password");
    assert_eq!(names.whose(3, &bare), "shown@example.org");
}

#[test]
fn names_travel_without_a_password_and_a_bad_hint_costs_nothing() {
    let name = message("name", "ada", "", None).unwrap();
    assert!(name.kind == Kind::Name && !format!("{name:?}").contains("ada"));
    assert!(message("name", "ada", "synthetic-password", None).is_none());
    assert!(message("account", "", "", None).is_some());
    let long = format!("{}@example.org", "a".repeat(import::MAX_USERNAME_BYTES));
    for hint in ["", "ada", "a@b\u{202e}", "synthetic@password", &long] {
        let form = message("save", "", "synthetic@password", Some(hint)).unwrap();
        assert!(form.hint.is_empty(), "{hint}");
    }
}

#[test]
fn a_known_name_narrows_the_saved_logins() {
    let users = || vec!["ada@example.org".to_string(), "bob@example.org".into()];
    assert_eq!(matching(users(), "BOB@example.org"), ["bob@example.org"]);
    assert_eq!(matching(users(), "someone"), users());
    assert_eq!(matching(users(), ""), users());
}

#[test]
fn a_name_offer_belongs_to_one_document_and_says_what_it_is() {
    let offer = Offer {
        tab: 3,
        space: 4,
        token: String::new(),
        since: Instant::now(),
        form: message("account", "", "", None).unwrap(),
        users: vec!["ada".into()],
    };
    assert!(offer.remains(3, 4, Some(SITE), false));
    assert!(!offer.remains(3, 4, Some(SITE), true));
    assert!(!offer.remains(3, 4, Some("https://login.example.org"), false));
    let vault = Vault {
        offer: Some(offer),
        ..Vault::default()
    };
    let prompt = vault.prompt().unwrap();
    assert_eq!(
        (&prompt["name"], &prompt["save"]),
        (&json!(true), &json!(false))
    );
}
