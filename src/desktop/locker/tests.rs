use super::*;
use watch::{Shown, Watch};

const SITE: &str = "https://floe-fixture.example";
const KEY: &str = "_floe_00000000-0000-4000-8000-000000000001";

fn scope() -> Scope {
    Some(*Uuid::new_v4().as_bytes())
}

#[test]
fn it_looks_for_a_vault_where_the_core_keeps_it() {
    let id = Uuid::from_bytes(scope().unwrap());
    let name = |scope| {
        let path = file(scope).unwrap();
        path.file_name().unwrap().to_str().unwrap().to_owned()
    };
    assert_eq!(name(None), "vault-personal.bin");
    assert_eq!(name(Some(id.into_bytes())), format!("vault-{id}.bin"));
    assert!(!exists(Some(id.into_bytes())));
    // Nothing to delete is no error, so a container without a vault can go.
    erase(Some(id.into_bytes())).unwrap();
}

#[test]
fn the_chrome_hears_what_it_shows_and_nothing_more() {
    let origin = Origin::parse(SITE).unwrap();
    // A row of the core needs a file, so take the fields of one.
    let login = Sort::Login("fixture-user".into());
    let card = sort_of_card("4242424242424242");
    assert_eq!(card, Sort::Card(Brand::Visa, "4242".into()));
    for (number, kind) in [
        ("5555555555554444", Brand::Mastercard),
        ("2223003122003222", Brand::Mastercard),
        ("378282246310005", Brand::Amex),
        ("6011111111111117", Brand::Discover),
        ("9", Brand::Other),
        ("", Brand::Other),
    ] {
        let Sort::Card(found, last) = sort_of_card(number) else {
            panic!("a card is a card")
        };
        assert_eq!(found, kind);
        assert!(last.len() <= 4);
    }
    assert!(origin.eligible());
    assert_ne!(login, card);
}

#[test]
fn only_known_actions_are_understood() {
    let read = |text: &str| serde_json::from_str::<Action>(text);
    assert!(matches!(read(r#""unlock""#), Ok(Action::Unlock)));
    assert!(matches!(read(r#"{"review":"t"}"#), Ok(Action::Review(t)) if t == "t"));
    assert!(matches!(
        read(r#"{"fill":["t",2]}"#),
        Ok(Action::Fill(_, 2))
    ));
    assert!(matches!(
        read(r#"{"copy":["t",0,"number"]}"#),
        Ok(Action::Copy(_, 0, Field::Number))
    ));
    assert!(matches!(
        read(r#"{"spot":["t",[1,2,3,4,5]]}"#),
        Ok(Action::Spot(..))
    ));
    assert!(matches!(
        read(r#"{"addLogin":["t","https://a.example","u"]}"#),
        Ok(Action::AddLogin(..))
    ));
    for what in ["passphrase", "backup", "restore", "migrate"] {
        assert!(read(&format!("\"{what}\"")).is_ok());
    }
    for wrong in [
        r#"{"addLogin":["t","https://a.example","u","p"]}"#,
        r#"{"editLogin":["t",0,"u","p"]}"#,
        r#""reveal""#,
        r#"{"fill":["t",-1]}"#,
        r#"{"fill":["t","0"]}"#,
        r#"{"copy":["t",0,"cvv"]}"#,
        r#"{"addCard":["t","https://a.example","n","4242424242424242",12,2040,"123"]}"#,
        r#"{"spot":["t",[1,2,3]]}"#,
        r#"{"export":"t"}"#,
    ] {
        assert!(read(wrong).is_err(), "{wrong}");
    }
}

#[test]
fn a_call_can_only_reach_its_own_document() {
    let script = call(SITE, KEY, "look", "");
    assert_eq!(
        script.as_str(),
        format!(
            r#"window===top && location.origin==="{SITE}" ? (window["{KEY}"]?.look() ?? null) : null"#
        )
    );
    let script = call(SITE, KEY, "", "'bm9uY2U=','Ym94'");
    assert!(script.contains("?.('bm9uY2U=','Ym94')"));
    assert_eq!(document(KEY), document(KEY));
    assert_ne!(
        document(KEY),
        document("_floe_00000000-0000-4000-8000-000000000002")
    );
    for wrong in ["", "_floe_", "_floe_1", "x", &KEY[1..]] {
        assert_eq!(document(wrong), None);
    }
}

#[test]
fn a_menu_stays_over_the_page_it_belongs_to() {
    let page = [250., 48., 900., 700.];
    let low = |b: &Bounds| b.y + b.height as i32;
    for spot in [
        [400., 200., 300., 40.],
        [0., 0., 0., 0.],
        [1e5, 1e5, 1e5, 200.],
        [260., 720., 200., 24.],
        [1140., 60., 20., 24.],
        [-500., -500., 9000., 10.],
    ] {
        for tall in [40., 72., 320., 480.] {
            let (b, _) = menu_bounds(spot, page, tall, 1160., 760.);
            assert!(b.x >= 250 && b.y >= 48, "{spot:?}");
            assert!(b.x + b.width as i32 <= 1150 && low(&b) <= 748, "{spot:?}");
            assert!(b.width >= 1 && b.height >= 1);
        }
    }
    let (b, up) = menu_bounds([400., 200., 300., 40.], page, 260., 1160., 760.);
    assert_eq!((b.x, b.y, b.width, up), (392, 236, 316, false));
    let (b, up) = menu_bounds([400., 700., 300., 40.], page, 260., 1160., 760.);
    assert!(up && low(&b) == 704);
}

#[test]
fn the_prompt_hangs_under_the_key_and_stays_in_the_window() {
    let b = prompt_bounds([300., 8., 600., 32.], 320., 1200., 800.);
    assert_eq!((b.x, b.y, b.width, b.height), (564, 38, 344, 320));
    // A narrow field in the sidebar.
    let b = prompt_bounds([12., 50., 200., 32.], 320., 1200., 800.);
    assert_eq!((b.x, b.y), (4, 80));
    for (w, h) in [(300., 200.), (1., 1.), (344., 120.)] {
        let b = prompt_bounds([9e4, 9e4, 10., 10.], 480., w, h);
        assert!(b.x >= 0 && b.y >= 0 && f64::from(b.width) <= w.max(1.));
    }
    assert_eq!(sane(f64::NAN), 0.);
    assert_eq!(sane(f64::INFINITY), 0.);
    assert_eq!(sane(-4.), 0.);
}

#[test]
fn a_picture_of_the_page_stays_in_place_while_the_menu_grows() {
    let page = [250, 48, 900, 700];
    // Downwards the upper edge stays, and upwards the lower one.
    for (up, small, tall) in [
        (false, [392, 236, 316, 84], [392, 236, 316, 308]),
        (true, [392, 620, 316, 84], [392, 396, 316, 308]),
    ] {
        assert!(covers(small, up, page));
        assert_eq!(seen_from(small, up, page), seen_from(tall, up, page));
    }
    assert_eq!(
        seen_from([392, 236, 316, 84], false, page),
        [-142, -188, 900, 700]
    );
    // Beside it, or under where it can ever get to.
    assert!(!covers([0, 100, 250, 84], false, page));
    assert!(!covers([300, 100, 300, 84], false, [250, 580, 900, 100]));
    assert!(covers([300, 500, 300, 84], true, [250, 105, 900, 100]));
}

#[test]
fn a_username_step_never_sends_a_password_to_the_renderer() {
    let marker = "synthetic-form-secret";
    let args = login_fields(true, "alice", marker, 7);
    assert_eq!(json!(args), json!(["alice", null, 7]));
    assert!(login_fields(false, "alice", marker, 7).1 == Some(marker));
}

fn submitted(vault: &Vault, scope: Scope, current: Option<&str>, new: Option<&str>) -> Watch {
    let target = Target::check(Frame {
        scope,
        tab: 7,
        document: 1,
        form: 1,
        visible_secure_main_frame: true,
        committed: SITE,
        sender: SITE,
        actions: &[SITE],
    })
    .unwrap();
    let fields = Fields {
        username: "fixture-user",
        current,
        new,
        confirm: None,
        edited: true,
    };
    let attempt = vault.submitted(target, 1, fields).unwrap();
    let user = Secret::new("fixture-user".into());
    Watch::new(1, 7, scope, 1, SITE.into(), user, attempt).unwrap()
}

/// The core lets a success stand for a moment before it counts.
fn later() {
    std::thread::sleep(Duration::from_millis(1250));
}

const GONE: Shown = Shown {
    form: false,
    said: false,
};

fn login() -> (std::sync::Arc<Vault>, Watch) {
    let scope = scope();
    let vault = Vault::for_container(scope).unwrap();
    let watch = submitted(&vault, scope, Some("synthetic-old-password"), None);
    (vault, watch)
}

#[test]
fn a_sign_in_is_offered_once_the_engine_has_seen_it_succeed() {
    let (vault, mut watch) = login();
    watch.session(1);
    watch.looked(GONE);
    watch.session(2);
    watch.weigh(&vault, SITE);
    // What was seen before the answer does not count.
    watch.answered(200, true, &vault, SITE);
    watch.weigh(&vault, SITE);
    // Nor does a page whose session is not known yet.
    watch.looked(GONE);
    watch.weigh(&vault, SITE);
    later();
    assert!(!watch.attempt.ready());
    watch.session(2);
    watch.weigh(&vault, SITE);
    assert!(!watch.attempt.ready(), "not at once");
    later();
    watch.weigh(&vault, SITE);
    assert!(watch.attempt.ready());
    // The page fails after all.
    watch.answered(500, true, &vault, SITE);
    assert!(!watch.attempt.ready());
}

#[test]
fn a_page_cannot_talk_a_failed_sign_in_into_an_offer() {
    let mut cases = Vec::new();
    let mut case = |what: &'static str, play: &dyn Fn(&Vault, &mut Watch)| {
        let (vault, mut watch) = login();
        play(&vault, &mut watch);
        cases.push((what, vault, watch));
    };
    case("the same session, and fine words", &|vault, watch| {
        watch.session(1);
        watch.answered(200, true, vault, SITE);
        watch.looked(Shown {
            form: false,
            said: true,
        });
        watch.session(1);
        watch.weigh(vault, SITE);
    });
    case("it asks for the password again", &|vault, watch| {
        watch.session(1);
        watch.answered(200, true, vault, SITE);
        watch.looked(Shown {
            form: true,
            said: false,
        });
        watch.session(2);
        watch.weigh(vault, SITE);
        watch.looked(GONE);
        watch.weigh(vault, SITE);
    });
    for status in [401, 403, 429, 500] {
        case("the server says no", &|vault, watch| {
            watch.session(1);
            watch.answered(status, true, vault, SITE);
            watch.answered(200, false, vault, SITE);
            watch.looked(GONE);
            watch.session(2);
            watch.weigh(vault, SITE);
        });
    }
    case("a session first read after the answer", &|vault, watch| {
        watch.answered(200, true, vault, SITE);
        watch.session(1);
        watch.looked(GONE);
        watch.session(2);
        watch.weigh(vault, SITE);
    });
    case("another site at the end", &|vault, watch| {
        watch.session(1);
        watch.answered(200, true, vault, SITE);
        watch.looked(GONE);
        watch.session(2);
        watch.weigh(vault, "https://other-fixture.example/");
    });
    later();
    for (what, _vault, watch) in cases {
        assert!(!watch.attempt.ready(), "{what}");
    }
}

#[test]
fn a_changed_password_needs_the_words_and_the_answer() {
    let (old, new) = ("synthetic-old-password", "synthetic-new-password");
    let play = |said| {
        let scope = scope();
        let vault = Vault::for_container(scope).unwrap();
        let mut watch = submitted(&vault, scope, Some(old), Some(new));
        watch.session(1);
        watch.answered(200, true, &vault, SITE);
        watch.looked(Shown { form: false, said });
        watch.session(2);
        watch.weigh(&vault, SITE);
        (vault, watch)
    };
    let (_silent, no) = play(false);
    let (vault, yes) = play(true);
    later();
    assert!(!no.attempt.ready());
    assert!(yes.attempt.ready());
    vault.lock();
    assert!(!yes.attempt.ready());
}

#[test]
fn two_windows_never_share_a_place_for_a_tab() {
    let (one, two) = (Locker::default(), Locker::default());
    assert_ne!(one.slot(3), two.slot(3));
    assert_ne!(one.slot(3), one.slot(4));
    assert_eq!(one.slot(3), one.slot(3));
}
