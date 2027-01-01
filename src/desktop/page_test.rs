//! What a page gets from its delegates. WebKit only answers on the main thread,
//! which `cargo test` keeps for itself, so `tests/mac_pages.rs` runs these. The
//! window is never ordered in, and the views keep their data in memory or in a
//! store that is made here and removed again.
use super::*;
use dialogs::canned::{Answer, ANSWERS, SEEN};
use objc2::{rc::Retained, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSBackingStoreType, NSWindow, NSWindowStyleMask,
};
use objc2_foundation::{
    NSDate, NSDefaultRunLoopMode, NSPoint, NSRect, NSRunLoop, NSSize, NSString, NSURL,
};
use tao::event_loop::{EventLoop, EventLoopBuilder};
use wry::{WebViewBuilderExtDarwin, WebViewExtMacOS};

const SITE: &str = "https://example.test/";

/// Launched by tests/password_redirect.py in a disposable home. Run the
/// real page, message handlers and palette, without opening a native vault.
pub fn login_redirect() {
    use tao::platform::run_return::EventLoopExtRunReturn;
    let home = std::path::PathBuf::from(std::env::var_os("HOME").unwrap());
    assert!(home.join("redirect-test").is_file());
    assert_eq!(backdrop_folder().unwrap(), home.join("profile"));
    keyring::set_default_credential_builder(keyring::mock::default_credential_builder());
    let source = std::env::args().nth(2).unwrap();
    let callback = std::env::args().nth(3).unwrap();
    let mut events = EventLoopBuilder::<Message>::with_user_event().build();
    NSApplication::sharedApplication(MainThreadMarker::new().unwrap())
        .setActivationPolicy(NSApplicationActivationPolicy::Prohibited);
    let shield = Rc::new(shield::Shield::default());
    platform::prepare_rules(&shield).unwrap();
    let prefs = Preferences {
        onboarded: true,
        ..Default::default()
    };
    let mut shell = new_shell(
        &events,
        events.create_proxy(),
        shield,
        Browser::first_run(),
        prefs,
        Some(format!("{source}/login")),
    )
    .unwrap();
    shell.motion = Some(true); // keep the test window off screen
    shell.launch().unwrap();
    let id = shell.model.current().active;
    let end = Instant::now() + Duration::from_secs(20);
    let (tx, rx) = std::sync::mpsc::channel();
    let mut submitted = false;
    let mut checking = false;
    let mut updating = false;
    let mut passed = false;
    let mut loaded = None;
    events.run_return(|event, _, flow| {
        *flow = ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(25));
        if let TaoEvent::UserEvent((_, event)) = event {
            if let Event::Loaded(tab, finished) = &event {
                if *tab == id {
                    loaded = finished.then(|| shell.pages[&id].view.url().unwrap());
                }
            }
            shell.handle(event).unwrap();
        }
        if Instant::now() > end {
            *flow = ControlFlow::Exit;
            return;
        }
        let Some(page) = shell.pages.get(&id) else {
            return;
        };
        if page.loading || !shell.on_screen(id) {
            return;
        }
        let Some(url) = loaded.as_deref() else { return };
        if !submitted && url == format!("{source}/login") {
            submitted = true;
            let value = if updating { "fixture-updated" } else { "fixture-password" };
            page.view
                .evaluate_script(&format!(r#"
                document.querySelector('[type=password]').focus();
                document.execCommand('insertText', false, '{value}');
                document.forms[0].requestSubmit();
            "#))
                .unwrap();
        }
        if !url.starts_with(&format!("{callback}/done?")) {
            return;
        }
        let Some(palette) = shell.palette.as_ref().filter(|p| p.ready && p.shown) else {
            return;
        };
        if !checking {
            checking = true;
            let tx = tx.clone();
            palette
                .view
                .evaluate_script_with_callback(
                    "[document.querySelector('.login-offer bdi')?.textContent,document.querySelector('#login-title')?.textContent]",
                    move |site| {
                        let _ = tx.send(site);
                    },
                )
                .unwrap();
        }
        if let Ok(fields) = rx.try_recv() {
            let title = if updating { "Update password?" } else { "Save password?" };
            assert_eq!(serde_json::from_str::<serde_json::Value>(&fields).unwrap(), json!([source, title]));
            let offer = shell.vault.prompt().unwrap();
            assert_eq!(offer["user"], "alice");
            assert_eq!(offer["save"], true);
            assert!(!offer.to_string().contains("fixture-"));
            shell
                .password_action(passwords::Action::Save(
                    offer["token"].as_str().unwrap().into(),
                    "alice".into(),
                ))
                .unwrap();
            let store = import::Store::for_profile(shell.model.current().profile).unwrap();
            assert_eq!(store.accounts(None).unwrap(), [(source.clone(), "alice".into())]);
            assert!(store.accounts(Some(&callback)).unwrap().is_empty());
            if !updating {
                updating = true;
                submitted = false;
                checking = false;
                loaded = None;
                shell.command(Command::Go(format!("{source}/login"))).unwrap();
                return;
            }
            passed = true;
            *flow = ControlFlow::Exit;
        }
    });
    assert!(
        passed,
        "no actionable save offer after redirect (submitted={submitted}, checking={checking}, updating={updating})"
    );
    println!("PASS WKWebView login, two redirects, save and update on the submitting origin only");
}

/// Sign-ins that ask for the name first and for the password later, driven by
/// tests/sign_in_steps.py in a disposable home with a mock keyring.
pub fn sign_in_steps() {
    const NAME: &str = "fixture-ada@yahoo.test";
    const OTHER: &str = "fixture-bob@yahoo.test";
    const SECRET: &str = "fixture-secret";
    keyring::set_default_credential_builder(keyring::mock::default_credential_builder());
    let args: Vec<String> = std::env::args().skip(2).collect();
    let [site, other] = &args[..] else {
        panic!("run tests/sign_in_steps.py")
    };
    let events = EventLoopBuilder::<Message>::with_user_event().build();
    NSApplication::sharedApplication(MainThreadMarker::new().unwrap())
        .setActivationPolicy(NSApplicationActivationPolicy::Prohibited);
    let shield = Rc::new(shield::Shield::default());
    platform::prepare_rules(&shield).unwrap();
    let prefs = Preferences {
        onboarded: true,
        ..Default::default()
    };
    let mut shell = new_shell(
        &events,
        events.create_proxy(),
        shield,
        Browser::first_run(),
        prefs,
        Some(format!("{site}/elsewhere")),
    )
    .unwrap();
    shell.motion = Some(true); // keep the test window off screen
    shell.launch().unwrap();
    let mut tour = Tour {
        events,
        shell,
        failed: 0,
    };
    let mut passed = 0;
    let mut say = |tour: &mut Tour, name: &str, got: serde_json::Value, want: serde_json::Value| {
        let ok = got == want;
        println!(
            "{} {name}{}",
            if ok { "PASS" } else { "FAIL" },
            if ok {
                String::new()
            } else {
                format!(" -> {got}, not {want}")
            }
        );
        passed += usize::from(ok);
        tour.failed += usize::from(!ok);
    };
    let titled = |tour: &mut Tour, title: &str| {
        let there = tour.run(8., |shell| {
            let id = shell.model.current().active;
            shell.model.tab(id).is_some_and(|t| t.title == title)
                && shell.pages.get(&id).is_some_and(|p| !p.loading)
                && shell.on_screen(id)
        });
        assert!(there, "no page called {title}");
    };
    let go = |tour: &mut Tour, url: String, title: &str| {
        tour.go(&url);
        titled(tour, title);
    };
    // Real mouse events, because a page can tell them from its own.
    let press = |tour: &mut Tour, selector: &str| {
        let at = tour.script(&format!(
            "(()=>{{const r=document.querySelector({}).getBoundingClientRect();return [r.x+r.width/2,r.y+r.height/2]}})()",
            json!(selector)
        ));
        let [x, y]: [f64; 2] = serde_json::from_str(&at).unwrap();
        let id = tour.shell.model.current().active;
        let view = tour.shell.pages[&id].view.webview();
        let at = view.convertPoint_toView(NSPoint::new(x, y), None);
        let number = view.window().unwrap().windowNumber();
        for (kind, down) in [(1usize, true), (2, false)] {
            let event: Retained<objc2_app_kit::NSEvent> = unsafe {
                objc2::msg_send![objc2::class!(NSEvent),
                    mouseEventWithType: kind, location: at, modifierFlags: 0usize,
                    timestamp: 0f64, windowNumber: number,
                    context: std::ptr::null::<objc2::runtime::AnyObject>(),
                    eventNumber: 0isize, clickCount: 1isize, pressure: 1f32]
            };
            if down {
                view.mouseDown(&event);
            } else {
                view.mouseUp(&event);
            }
        }
        tour.run(0.2, |_| false);
    };
    let fill = |tour: &mut Tour, selector: &str, text: &str| {
        tour.script(&format!(
            "document.querySelector({}).focus();document.execCommand('insertText',false,{});1",
            json!(selector),
            json!(text)
        ));
    };
    let step_one = "[autocomplete^=username]";
    let next = "#login-signin, #next";
    let name_step = |tour: &mut Tour, path: &str, name: &str| {
        go(tour, format!("{site}{path}"), "Name");
        tour.shell.hide_palette().unwrap();
        fill(tour, step_one, name);
        press(tour, next);
        titled(tour, "Password");
    };
    let card = |tour: &mut Tour, seconds: f64| {
        tour.run(seconds, |shell| {
            shell.vault.has_offer() && shell.palette.as_ref().is_some_and(|p| p.ready && p.shown)
        });
        tour.shell.vault.prompt().unwrap_or_default()
    };
    let password_step = |tour: &mut Tour| {
        tour.shell.hide_palette().unwrap();
        fill(tour, "[type=password]", SECRET);
        press(tour, next);
        titled(tour, "Complete");
        let card = card(tour, 5.);
        assert!(!card.to_string().contains(SECRET));
        card
    };
    for path in ["yahoo", "google"] {
        for keeps in ["field", "nothing"] {
            name_step(&mut tour, &format!("/{path}?keeps={keeps}"), NAME);
            if keeps == "nothing" {
                let seen = tour.script("JSON.stringify([document.documentElement.outerHTML,document.cookie,{...localStorage},{...sessionStorage},Object.keys(window)])");
                assert!(seen.contains("password"));
                say(
                    &mut tour,
                    &format!("{path}: the next step cannot read the name that floe remembers"),
                    json!(seen.contains(NAME)),
                    json!(false),
                );
            }
            let card = password_step(&mut tour);
            say(
                &mut tour,
                &format!("{path}: typed in step one, step two keeps {keeps}"),
                json!([card["save"], card["user"]]),
                json!([true, NAME]),
            );
        }
    }
    let text = format!("{site}/yahoo/password?keeps=text");
    let nothing = format!("{site}/yahoo/password?keeps=nothing");
    let elsewhere = format!("{other}/elsewhere");
    go(&mut tour, text.clone(), "Password");
    let shown = password_step(&mut tour);
    say(
        &mut tour,
        "yahoo: nothing typed, the account is only text",
        json!([shown["save"], shown["user"]]),
        json!([true, NAME]),
    );
    name_step(&mut tour, "/yahoo?keeps=nothing", NAME);
    go(&mut tour, elsewhere.clone(), "Elsewhere");
    go(&mut tour, nothing.clone(), "Password");
    let shown = password_step(&mut tour);
    say(
        &mut tour,
        "forgotten after another site",
        json!([shown["save"], shown["user"]]),
        json!([true, ""]),
    );
    name_step(&mut tour, "/yahoo?keeps=nothing", NAME);
    let old = tour.shell.model.current().active;
    tour.shell.command(Command::New).unwrap();
    tour.shell.command(Command::Close(old)).unwrap();
    go(&mut tour, nothing, "Password");
    let shown = password_step(&mut tour);
    say(
        &mut tour,
        "forgotten with its tab",
        json!([shown["save"], shown["user"]]),
        json!([true, ""]),
    );
    // Two accounts, one of them after a correction in the card.
    for (typed, saved) in [(NAME, NAME), ("fixture-typo", OTHER)] {
        name_step(&mut tour, "/yahoo?keeps=nothing", typed);
        let shown = password_step(&mut tour);
        say(
            &mut tour,
            "an account to save",
            shown["user"].clone(),
            json!(typed),
        );
        if let Some(token) = shown["token"].as_str() {
            tour.shell
                .password_action(passwords::Action::Save(token.into(), saved.into()))
                .unwrap();
        }
    }
    let store = import::Store::for_profile(tour.shell.model.current().profile).unwrap();
    let both = json!([[site, NAME], [site, OTHER]]);
    say(
        &mut tour,
        "both are saved, one with its name corrected",
        json!(store.accounts(None).unwrap()),
        both,
    );
    go(&mut tour, elsewhere, "Elsewhere");
    go(&mut tour, format!("{site}/yahoo?keeps=nothing"), "Name");
    tour.shell.hide_palette().unwrap();
    press(&mut tour, step_one);
    let shown = card(&mut tour, 3.);
    say(
        &mut tour,
        "later: the first step offers both names",
        shown["users"].clone(),
        json!([NAME, OTHER]),
    );
    if let Some(token) = shown["token"].as_str() {
        tour.shell
            .password_action(passwords::Action::Fill(token.into(), 1))
            .unwrap();
    }
    let value = format!("document.querySelector('{step_one}').value");
    let mut filled = String::new();
    for _ in 0..5 {
        filled = tour.script(&value);
        if filled.len() > 2 {
            break;
        }
        tour.run(0.2, |_| false);
    }
    say(
        &mut tour,
        "later: the chosen name is filled in",
        serde_json::from_str(&filled).unwrap(),
        json!(OTHER),
    );
    press(&mut tour, next);
    titled(&mut tour, "Password");
    press(&mut tour, "[type=password]");
    let shown = card(&mut tour, 3.);
    say(
        &mut tour,
        "later: the second step offers the login for that name",
        shown["users"].clone(),
        json!([OTHER]),
    );
    go(&mut tour, text, "Password");
    tour.shell.hide_palette().unwrap();
    press(&mut tour, "[type=password]");
    let shown = card(&mut tour, 3.);
    say(
        &mut tour,
        "later: a typed name goes before one in the page",
        shown["users"].clone(),
        json!([OTHER]),
    );
    println!("{passed} passed, {} failed", tour.failed);
    std::process::exit((tour.failed > 0).into());
}

/// The real shell, driven by tests/navigation.py in a disposable home.
struct Tour {
    events: EventLoop<Message>,
    shell: Shell,
    failed: usize,
}

impl Tour {
    /// Let the app run until `done`, or for so many seconds.
    fn run(&mut self, seconds: f64, mut done: impl FnMut(&mut Shell) -> bool) -> bool {
        use tao::platform::run_return::EventLoopExtRunReturn;
        let end = Instant::now() + Duration::from_secs_f64(seconds);
        let (shell, mut was) = (&mut self.shell, false);
        // A loop may still return for the end of the one before it.
        while !was && Instant::now() < end {
            self.events.run_return(|event, _, flow| {
                *flow = ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(20));
                if let TaoEvent::UserEvent((_, event)) = event {
                    shell.handle(event).unwrap();
                }
                shell.show_offer(Instant::now());
                shell.hurry(Instant::now());
                was = was || done(shell);
                if was || Instant::now() >= end {
                    *flow = ControlFlow::Exit;
                }
            });
        }
        was
    }

    fn go(&mut self, url: &str) {
        self.shell.command(Command::Go(url.into())).unwrap();
    }

    fn script(&mut self, code: &str) -> String {
        let (tell, heard) = std::sync::mpsc::channel();
        let id = self.shell.model.current().active;
        let Some(page) = self.shell.pages.get(&id) else {
            return String::new();
        };
        page.view
            .evaluate_script_with_callback(code, move |s| drop(tell.send(s)))
            .unwrap();
        let mut answer = String::new();
        self.run(3., |_| heard.try_recv().map(|s| answer = s).is_ok());
        answer
    }

    /// What the tab says, next to what the page is.
    fn expect(&mut self, name: &str, url: &str, title: &str, text: &str, loading: bool) {
        let id = self.shell.model.current().active;
        let says = |shell: &Shell| {
            let tab = shell.tab_state(shell.model.tab(id).unwrap());
            (
                tab["url"].clone(),
                tab["title"].clone(),
                tab["loading"].clone(),
            )
        };
        let want = (json!(url), json!(title), json!(loading));
        self.run(6., |shell| says(shell) == want);
        self.run(0.3, |_| false);
        let mut real = String::new();
        for _ in 0..4 {
            real = self
                .script("document.body?.innerText || ''")
                .replace("\\/", "/")
                .replace("\\n", "");
            if real.trim_matches('"').trim() == text {
                break;
            }
        }
        let tab = says(&self.shell);
        let ok = tab == want && real.trim_matches('"').trim() == text;
        println!(
            "{} {name}{}",
            if ok { "PASS" } else { "FAIL" },
            if ok {
                String::new()
            } else {
                format!(": tab {tab:?} page {real}")
            }
        );
        self.failed += usize::from(!ok);
    }
}

/// From a page that asks for a passkey to Safari, in the shell.
fn passkeys(tour: &mut Tour, other: &str) {
    let at_b = format!("{other}/b");
    let id = tour.shell.model.current().active;
    let ask = |tour: &mut Tour, how: &str| {
        tour.script(&format!(
            "navigator.credentials.{how}({{publicKey:{{challenge:new Uint8Array(32),timeout:1000}}}}).catch(()=>0);1"
        ));
    };
    let handed = || platform::HANDED.with_borrow(Vec::clone);
    let check = |tour: &mut Tour, name: &str, want: Passkey, given: &[&str]| {
        tour.run(3., |shell| shell.pages[&id].passkey == want);
        tour.run(0.4, |_| false); // and it stays that way
        let now = tour.shell.pages[&id].passkey;
        let tab = tour.shell.tab_state(tour.shell.model.tab(id).unwrap())["passkey"].clone();
        let ok = now == want && tab == json!(want) && handed() == given;
        println!(
            "{} {name}{}",
            if ok { "PASS" } else { "FAIL" },
            if ok {
                String::new()
            } else {
                format!(": {now:?} {tab} {:?}", handed())
            }
        );
        tour.failed += usize::from(!ok);
    };
    tour.go(&at_b);
    tour.run(6., |shell| {
        shell.model.tab(id).unwrap().url == at_b && !shell.pages[&id].loading
    });
    check(tour, "a page that asks for nothing", Passkey::None, &[]);
    ask(tour, "get");
    check(
        tour,
        "a page that asks for a passkey",
        Passkey::Offered,
        &[],
    );
    tour.shell
        .handle(Event::Offer(id, offer::Choice::Close))
        .unwrap();
    ask(tour, "create");
    check(tour, "an offer that was put away", Passkey::Dismissed, &[]);
    tour.shell.command(Command::Passkeys(false)).unwrap();
    check(tour, "help that was asked for", Passkey::Offered, &[]);
    tour.shell
        .handle(Event::Offer(TabId::MAX, offer::Choice::Safari))
        .unwrap();
    check(
        tour,
        "Safari for a tab that is not in front",
        Passkey::Offered,
        &[],
    );
    tour.shell
        .handle(Event::Offer(id, offer::Choice::Safari))
        .unwrap();
    check(tour, "the page in Safari", Passkey::Sent, &[&at_b]);
    comes_back(tour, id, &at_b);
    imports(tour, id);
    tour.shell.command(Command::Select(id)).unwrap();
    let private = format!("{other}/b?code=private");
    tour.go(&private);
    tour.run(6., |shell| {
        shell.model.tab(id).unwrap().url == private && !shell.pages[&id].loading
    });
    check(tour, "the next page starts afresh", Passkey::None, &[&at_b]);
    ask(tour, "create");
    check(
        tour,
        "a page that makes a passkey",
        Passkey::Offered,
        &[&at_b],
    );
    tour.shell
        .handle(Event::Offer(id, offer::Choice::Safari))
        .unwrap();
    let front = format!("{other}/");
    check(
        tour,
        "a private address stays in floe",
        Passkey::SentHome,
        &[&at_b, &front],
    );
    // Not even an address that the engine shows gets out unless it is a web page.
    tour.shell.command(Command::New).unwrap();
    let blank = tour.shell.model.current().active;
    tour.shell
        .handle(Event::Offer(blank, offer::Choice::Safari))
        .unwrap();
    tour.run(0.4, |_| false);
    let ok = handed().len() == 2;
    println!(
        "{} a new tab has nothing for Safari",
        if ok { "PASS" } else { "FAIL" }
    );
    tour.failed += usize::from(!ok);
}

/// Cookies that WebKit wrote for localhost.
fn jar() -> Vec<u8> {
    let mut jar = include_bytes!("../../tests/fixtures/webkit.binarycookies").to_vec();
    // The fixture has run out by now. Its cookies all end at the same moment.
    let end = 1_798_749_076_f64 - 978_307_200.;
    let later = (end + 1e9).to_le_bytes();
    let mut renewed = 0;
    for i in 0..jar.len() - 8 {
        if jar[i..i + 8] == end.to_le_bytes() {
            jar[i..i + 8].copy_from_slice(&later);
            renewed += 1;
        }
    }
    assert_eq!(renewed, 8);
    jar
}

/// Safari's file as macOS shows it to floe: closed, or open to be read.
fn allow(folder: &std::path::Path, open: bool) {
    use std::os::unix::fs::PermissionsExt;
    let mode = std::fs::Permissions::from_mode(if open { 0o600 } else { 0o0 });
    std::fs::set_permissions(folder.join("Cookies.binarycookies"), mode).unwrap();
}

/// What the interface was told last about an import.
fn imported() -> String {
    safari::test::SAID.with_borrow(|all| all.last().cloned().unwrap_or_default())
}

/// The last button of the screen that explains the switch.
fn leave_screen(tour: &mut Tour) {
    let mut prefs = tour.shell.prefs;
    prefs.onboarded = true;
    tour.shell.command(Command::Preferences(prefs)).unwrap();
}

/// Everything that Safari is signed in to, by the one button.
fn imports(tour: &mut Tour, id: TabId) {
    use platform::SETTINGS_OPENED;
    use safari::{test::SAID, Ask};
    let say = |tour: &mut Tour, name: &str, ok: bool| {
        let said = SAID.with_borrow(|all| all.join(", "));
        println!(
            "{} {name}{}",
            if ok { "PASS" } else { "FAIL" },
            if ok {
                String::new()
            } else {
                format!(": {said}")
            }
        );
        tour.failed += usize::from(!ok);
    };
    let ask = |tour: &mut Tour, ask: Ask, want: &str| {
        SAID.take();
        tour.shell.command(Command::FromSafari(ask)).unwrap();
        tour.run(6., |_| imported().starts_with(want));
        tour.run(0.3, |_| false);
        imported().starts_with(want)
    };
    let one = r#"done {"count":1,"into":null,"names":["localhost"]}"#;
    let cookies =
        "document.cookie.split('; ').filter(c => /^(plain|httponly|lax)=/.test(c)).sort().join()";
    let forget = "for (const n of ['plain','lax']) document.cookie = n + '=;Max-Age=0;path=/'; 1";
    let dir = tempfile::tempdir().unwrap();
    let write = |bytes: &[u8]| {
        std::fs::write(dir.path().join("Cookies.binarycookies"), bytes).unwrap();
    };
    write(&jar());
    allow(dir.path(), false);
    trip::test::FOLDER.set(Some(dir.path().into()));
    let gone = SETTINGS_OPENED.get();
    let opened = || SETTINGS_OPENED.get() - gone;
    tour.shell.command(Command::Select(id)).unwrap();
    tour.script(forget);

    SAID.take();
    tour.shell.command(Command::FromSafari(Ask::Allow)).unwrap();
    tour.shell.command(Command::FromSafari(Ask::Stop)).unwrap();
    tour.run(0.3, |_| false);
    let quiet = SAID.with_borrow(Vec::is_empty) && opened() == 0 && !tour.shell.setup;
    say(tour, "nothing begins without the button", quiet);

    let ok = ask(tour, Ask::Import, "closed");
    say(
        tour,
        "a closed file opens one screen, and nothing else",
        ok && opened() == 0 && tour.shell.setup && tour.shell.import_alone(),
    );
    let ok = ask(tour, Ask::Allow, "waiting") && opened() == 1;
    say(tour, "the button opens System Settings, and floe waits", ok);
    tour.shell.command(Command::FromSafari(Ask::Stop)).unwrap();
    allow(dir.path(), true);
    tour.run(0.5, |_| false);
    let there = tour.script(cookies);
    say(
        tour,
        "a step back calls it off",
        imported().starts_with("over") && there == "\"\"",
    );
    allow(dir.path(), false);
    let ok = ask(tour, Ask::Import, "closed") && ask(tour, Ask::Allow, "waiting");
    // Pressed twice, and what the first watcher had to say comes after that.
    let first = safari::test::number(&tour.shell);
    let ok = ok && ask(tour, Ask::Allow, "waiting");
    safari::test::late(&mut tour.shell, first);
    allow(dir.path(), true);
    tour.run(6., |_| imported().starts_with("done"));
    let there = tour.script(cookies);
    say(
        tour,
        "the switch is all it takes: the sign-ins come by themselves",
        ok && imported() == one && there == "\"lax=1,plain=1\"",
    );
    leave_screen(tour);
    say(
        tour,
        "the screen goes, and the same tab is there",
        !tour.shell.setup && !tour.shell.import_alone() && tour.shell.model.current().active == id,
    );
    tour.script(forget);
    let ok = ask(tour, Ask::Import, "done") && imported() == one;
    let there = tour.script(cookies);
    say(
        tour,
        "a second import needs no screen",
        ok && !tour.shell.setup && opened() == 3 && there == "\"lax=1,plain=1\"",
    );
    write(b"cook\0\0\0\0");
    let ok = ask(tour, Ask::Import, "none");
    say(tour, "a Safari without sign-ins is called that", ok);
    write(b"another format");
    let ok = ask(tour, Ask::Import, "unread");
    say(tour, "a file that floe cannot read is called that", ok);
    write(&jar());
    tour.shell
        .command(Command::FromSafari(Ask::Import))
        .unwrap();
    let late = std::time::Instant::now() + std::time::Duration::from_secs(600);
    tour.shell.expire_import(late);
    tour.run(1., |_| false);
    say(
        tour,
        "a copy that never ends is given up, and nothing comes of it later",
        imported().starts_with("unread"),
    );
    tour.script(forget);
    tour.shell
        .command(Command::FromSafari(Ask::Import))
        .unwrap();
    safari::test::slept(&mut tour.shell);
    tour.run(6., |_| imported().starts_with("unread"));
    let there = tour.script(cookies);
    say(
        tour,
        "nothing lands after a Mac slept in the middle of it",
        imported().starts_with("unread") && there == "\"\"",
    );
    // macOS closes floe when the switch is turned on, and opens it again.
    SAID.take();
    safari::test::reopened(&mut tour.shell, None, 60);
    tour.shell.resume_import().unwrap();
    tour.run(6., |_| imported().starts_with("done"));
    say(
        tour,
        "floe goes on after it was opened again",
        imported() == one && tour.shell.setup && opened() == 3,
    );
    safari::test::reopened(&mut tour.shell, Some("example.org"), 60);
    tour.shell.resume_import().unwrap();
    tour.run(6., |_| imported().starts_with("none"));
    say(
        tour,
        "one site never turns into all of them",
        imported().starts_with("none"),
    );
    let ok = ask(tour, Ask::Import, "none");
    say(tour, "and not when it is tried again either", ok);
    // The file is open by now, but the press was too long ago to count.
    SAID.take();
    tour.script(forget);
    safari::test::reopened(&mut tour.shell, None, 16 * 60);
    tour.shell.resume_import().unwrap();
    tour.run(6., |_| imported().starts_with("closed"));
    tour.run(0.5, |_| false);
    let there = tour.script(cookies);
    say(
        tour,
        "a press counts for a quarter of an hour, and nothing is imported after",
        imported().starts_with("closed") && there == "\"\"",
    );
    let gone = SETTINGS_OPENED.get();
    let ok = ask(tour, Ask::Allow, "done") && SETTINGS_OPENED.get() == gone;
    say(tour, "another press is enough then, without Settings", ok);
    tour.shell
        .command(Command::FromSafari(Ask::Import))
        .unwrap();
    tour.shell.command(Command::FromSafari(Ask::Stop)).unwrap();
    tour.run(1., |_| false);
    say(
        tour,
        "whoever leaves in the middle is told that it is over",
        imported().starts_with("over"),
    );
    leave_screen(tour);
    tour.shell.command(Command::Select(id)).unwrap();
}

/// From Safari to the tab, by the card that floats over Safari. The page is in
/// Safari already. Its cookies are those that WebKit wrote for the fixture.
fn comes_back(tour: &mut Tour, id: TabId, at: &str) {
    use trip::test::{press, FOLDER, TOLD};
    let say = |tour: &mut Tour, name: &str, ok: bool| {
        let (state, told) = (
            tour.shell.pages.get(&id).map(|p| p.passkey),
            TOLD.with_borrow(Clone::clone),
        );
        println!(
            "{} {name}{}",
            if ok { "PASS" } else { "FAIL" },
            if ok {
                String::new()
            } else {
                format!(": {state:?} {told}")
            }
        );
        tour.failed += usize::from(!ok);
    };
    let told = |part: &str| TOLD.with_borrow(|t| t.contains(part));
    // The guard of a card that just came.
    let again = |tour: &mut Tour| {
        TOLD.take();
        tour.run(0.6, |_| false);
        press(&tour.shell, true)
    };
    let cookies =
        "document.cookie.split('; ').filter(c => /^(plain|httponly|lax)=/.test(c)).sort().join()";
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("Cookies.binarycookies"), jar()).unwrap();
    allow(dir.path(), false);
    // Safari was opened again for this, because the card is older than that.
    let no = tour.shell.trip.as_ref().unwrap().no();
    tour.shell.departed(id, no, Passkey::Sent).unwrap();
    let there = press(&tour.shell, true);
    tour.run(0.3, |_| false);
    let quiet = imported().is_empty() && platform::FORWARD.get() == 0;
    say(
        tour,
        "a click that comes with the card does nothing",
        there && quiet,
    );
    let before = tour.script(cookies);
    // Somebody else's tab is in front by now.
    tour.shell.command(Command::New).unwrap();
    let elsewhere = tour.shell.model.current().active;
    FOLDER.set(Some(dir.path().into()));
    let pressed = again(tour);
    tour.run(3., |_| imported().starts_with("closed"));
    let state = tour.shell.pages[&id].passkey;
    let front = tour.shell.model.current().active == id && platform::FORWARD.get() == 1;
    say(
        tour,
        "the card over Safari brings floe and the same tab to the front",
        pressed && front && !press(&tour.shell, true),
    );
    say(
        tour,
        "a closed file opens the screen that explains it, and nothing is copied",
        imported().starts_with("closed") && tour.shell.setup && tour.shell.import_alone(),
    );
    leave_screen(tour);
    say(
        tour,
        "whoever closes that screen has the card again",
        !tour.shell.setup && state == Passkey::Sent && tour.shell.away(id),
    );
    // From here on with the card in the page.
    let card = |tour: &mut Tour| {
        TOLD.take();
        tour.run(3., |shell| {
            shell.pages[&id].passkey == Passkey::Sent
                && offer::test::says(shell)[0].starts_with("Bring")
        });
        tour.run(1., |_| false);
        offer::test::press(&tour.shell, true);
        tour.run(0.1, |_| false);
    };
    safari::test::SAID.take();
    card(tour);
    tour.run(3., |_| imported().starts_with("closed"));
    tour.shell
        .command(Command::FromSafari(safari::Ask::Allow))
        .unwrap();
    allow(dir.path(), true);
    let came = tour.run(6., |_| told("What Safari has saved for localhost"));
    let counted = imported().contains(r#""names":["localhost"]"#);
    leave_screen(tour);
    tour.run(6., |shell| {
        !shell.pages[&id].going && !shell.pages[&id].loading
    });
    let after = tour.script(cookies);
    say(
        tour,
        "the sign-in of the site is there once the switch is on",
        came && counted && before == "\"\"" && after == "\"lax=1,plain=1\"",
    );
    say(tour, "the tab loaded its page again", {
        let tab = tour.shell.model.tab(id).unwrap();
        tab.url == at && tour.shell.trip.is_none() && tour.shell.pages[&id].passkey == Passkey::None
    });
    // The site asks once more, so that was not enough for it.
    tour.script("navigator.credentials.get({publicKey:{challenge:new Uint8Array(32),timeout:1000}}).catch(()=>0);1");
    tour.run(3., |shell| offer::test::says(shell)[1].contains("stayed"));
    say(
        tour,
        "a site that still asks is not promised anything",
        offer::test::says(&tour.shell)[1].contains("stayed in Safari"),
    );
    // The file is open now. Another trip needs no screen, and one can be called off.
    let away = |tour: &mut Tour| {
        tour.run(1., |_| false);
        tour.shell
            .handle(Event::Offer(id, offer::Choice::Safari))
            .unwrap();
        tour.run(3., |shell| shell.pages[&id].passkey == Passkey::Sent);
    };
    away(tour);
    let there = press(&tour.shell, false);
    tour.run(1., |shell| shell.trip.is_none());
    say(
        tour,
        "its close button calls it off",
        there && tour.shell.trip.is_none() && tour.shell.pages[&id].passkey == Passkey::Dismissed,
    );
    std::fs::write(dir.path().join("Cookies.binarycookies"), b"cook\0\0\0\0").unwrap();
    away(tour);
    let pressed = again(tour);
    tour.run(3., |_| told("no sign-in"));
    say(
        tour,
        "a site without cookies in Safari is called that",
        pressed
            && !tour.shell.setup
            && told("Safari has saved no sign-in for localhost")
            && tour.shell.trip.is_none(),
    );
    std::fs::write(dir.path().join("Cookies.binarycookies"), b"another format").unwrap();
    away(tour);
    let pressed = again(tour);
    tour.run(3., |_| told("could not be read"));
    say(
        tour,
        "a file that floe cannot read is not called a missing sign-in",
        pressed && told("could not be read") && tour.shell.trip.is_none(),
    );
    // One window has one way back. The first tab must not go on offering it.
    away(tour);
    tour.shell.command(Command::Select(elsewhere)).unwrap();
    tour.go(at);
    tour.run(6., |shell| {
        shell.model.tab(elsewhere).unwrap().url == at && !shell.pages[&elsewhere].loading
    });
    tour.shell
        .handle(Event::Offer(elsewhere, offer::Choice::Safari))
        .unwrap();
    tour.run(3., |shell| shell.pages[&elsewhere].passkey == Passkey::Sent);
    say(
        tour,
        "a second tab that goes to Safari takes the way back with it",
        tour.shell.away(elsewhere) && tour.shell.pages[&id].passkey == Passkey::Dismissed,
    );
    // Unloaded to save memory, and closed after that.
    tour.shell.command(Command::Select(id)).unwrap();
    tour.shell.pages.remove(&elsewhere);
    tour.run(0.3, |_| false);
    let waits = tour.shell.trip.is_some();
    tour.shell.command(Command::Close(elsewhere)).unwrap();
    tour.run(0.3, |_| false);
    say(
        tour,
        "the card over Safari goes with its tab",
        waits && tour.shell.trip.is_none(),
    );
    // The small window of Safari in front of floe, where macOS has one to give.
    use sheet::test::{close, count, ready, SHOWN, THERE};
    let handed = || platform::HANDED.with_borrow(Vec::len);
    let gone = handed();
    let real = ready(&tour.shell.window);
    say(tour, "macOS would begin the session that floe makes", real);
    THERE.set(true);
    away(tour);
    let shown = SHOWN.with_borrow(|all| all.last().map(|(url, _)| url.clone()));
    say(
        tour,
        "a small window of Safari takes the page, and nobody leaves floe",
        shown.as_deref() == Some(at) && handed() == gone && tour.shell.away(id),
    );
    close();
    TOLD.take();
    tour.run(0.3, |_| false);
    say(
        tour,
        "a closed window copies nothing by itself and leaves the offer",
        TOLD.with_borrow(String::is_empty) && tour.shell.away(id) && !press(&tour.shell, true),
    );
    tour.shell
        .handle(Event::Offer(id, offer::Choice::Stop))
        .unwrap();
    away(tour);
    let open = count();
    let pressed = again(tour);
    tour.run(3., |_| told("could not be read"));
    say(
        tour,
        "bringing it back closes the window",
        open == 1 && pressed && count() == 0 && told("could not be read"),
    );
    away(tour);
    let open = count();
    press(&tour.shell, false);
    tour.run(1., |shell| shell.trip.is_none());
    say(
        tour,
        "calling it off closes the window",
        open == 1 && count() == 0 && tour.shell.trip.is_none(),
    );
    THERE.set(false);
    let gone = handed();
    away(tour);
    say(
        tour,
        "without that window Safari itself opens",
        count() == 0 && handed() == gone + 1 && tour.shell.away(id),
    );
    tour.shell
        .command(Command::Go("http://127.0.0.1:1/".into()))
        .unwrap();
    tour.shell.model.tab_mut(id).unwrap().url = "https://example.org/".into();
    tour.shell.leave_offer(id);
    say(
        tour,
        "a tab that went to another site is left alone",
        tour.shell.trip.is_none() && !press(&tour.shell, true),
    );
    platform::HANDED.with_borrow_mut(|all| all.truncate(1));
}

/// Where the native card hangs, for a page that plays along and one that does not.
fn offers(tour: &mut Tour, other: &str) {
    use floe::anchor::{field, place, Rect};
    use offer::{test as card, Choice, Hint};
    let id = tour.shell.model.current().active;
    let at_b = format!("{other}/b");
    let fresh = |tour: &mut Tour, url: &str| {
        tour.go(url);
        tour.run(6., |shell| {
            shell.model.tab(id).unwrap().url == url && !shell.pages[&id].loading
        });
    };
    let put = |tour: &mut Tour, [x, y, w, h]: [i32; 4], more: &str| {
        tour.script(&format!(
            "document.body.innerHTML = `<form><button type=button id=key style='position:fixed;margin:0;left:{x}px;top:{y}px;width:{w}px;height:{h}px'>Passkey</button></form>`;
             {more}; key.focus(); 1"
        ));
    };
    let ask = |tour: &mut Tour| {
        tour.script("navigator.credentials.get({publicKey:{challenge:new Uint8Array(32),timeout:1000}}).catch(()=>0);1");
        tour.run(3., |shell| {
            card::seen(shell).is_some_and(|(.., at)| at >= 1.)
        });
        card::seen(&tour.shell)
    };
    let say = |tour: &mut Tour, name: &str, ok: bool, what: String| {
        println!(
            "{} {name}{}",
            if ok { "PASS" } else { "FAIL" },
            if ok {
                String::new()
            } else {
                format!(": {what}")
            }
        );
        tour.failed += usize::from(!ok);
    };
    let inside = |at: Rect, room: [f64; 2]| {
        at.x >= 0. && at.y >= 0. && at.x + at.w <= room[0] && at.y + at.h <= room[1]
    };

    // Under the field, wherever that is, and never out of the page.
    let (wide, high) = {
        let bounds = tour
            .shell
            .placed
            .iter()
            .find(|p| p.id == id)
            .unwrap()
            .bounds;
        (bounds.width as i32, bounds.height as i32)
    };
    for (name, at) in [
        ("a card under its field", [340, 120, 220, 32]),
        ("a field in the corner", [wide - 50, high - 40, 40, 30]),
        ("a field that has left the page", [-900, -700, 200, 30]),
    ] {
        fresh(tour, &at_b);
        put(tour, at, "");
        let seen = ask(tour);
        let left = f64::from(
            tour.shell
                .placed
                .iter()
                .find(|p| p.id == id)
                .unwrap()
                .bounds
                .clip[0],
        );
        let ok = seen.is_some_and(|(now, room, _)| {
            let want = field(at.map(f64::from), 1.).unwrap().moved(-left, 0.);
            now == place(want, room, [now.w, now.h], None).0 && inside(now, room)
        });
        say(
            tour,
            name,
            ok,
            format!("{seen:?} for {at:?}, {left} covered"),
        );
    }
    // What a page can send later is still only a hint.
    for at in [
        [1e9, 0., 100., 30.],
        [f64::NAN, 0., 100., 30.],
        [0., 0., 9e6, 30.],
        [9e6, -9e6, 80., 30.],
    ] {
        tour.shell
            .handle(Event::Anchor(id, Hint::Moved(at)))
            .unwrap();
        tour.run(0.1, |_| false);
        let seen = card::seen(&tour.shell);
        say(
            tour,
            "a hint that is no place",
            seen.is_some_and(|(now, room, _)| inside(now, room)),
            format!("{seen:?} for {at:?}"),
        );
    }

    // The page's own objects say nothing about it, and it cannot reach the script.
    fresh(tour, &at_b);
    put(tour, [340, 120, 220, 32], "
        const lie = () => ({ x: 5, y: 500, left: 5, top: 500, width: 90, height: 20 });
        Element.prototype.getBoundingClientRect = lie; key.getBoundingClientRect = lie;
        Element.prototype.closest = () => null; Array.prototype.map = () => [1, 2, 3, 4];
        Object.defineProperty(document, 'activeElement', { get: () => null });
        document.forms[0].insertAdjacentHTML('beforeend', '<input name=getBoundingClientRect><input name=closest>')");
    let seen = ask(tour);
    let left = f64::from(
        tour.shell
            .placed
            .iter()
            .find(|p| p.id == id)
            .unwrap()
            .bounds
            .clip[0],
    );
    say(
        tour,
        "a page that lies about its field",
        seen.is_some_and(|(now, ..)| now.y == 158. && now.x == 340. - left),
        format!("{seen:?}"),
    );
    let reach = tour.script("[typeof floeAnchor, typeof webkit.messageHandlers.floeAnchor, document.querySelectorAll('*').length, document.body.innerText.includes('Safari')].join()");
    say(
        tour,
        "a page cannot reach or see the card",
        reach.starts_with("\"undefined,undefined,") && reach.ends_with(",false\""),
        reach,
    );

    // Whatever lies on the card belongs to floe. Beside it the page is as before.
    let (now, ..) = seen.unwrap();
    let hits = [
        card::owns(&tour.shell, now.x + 60., now.y + 20.),
        card::owns(&tour.shell, now.x + now.w - 16., now.y + 29.),
        card::owns(&tour.shell, now.x + 2., now.y + 2.),
        card::owns(&tour.shell, now.x - 3., now.y + 20.),
        card::owns(&tour.shell, now.x + 60., now.y + now.h + 3.),
        card::owns(&tour.shell, now.x + 60., now.y - 3.),
    ];
    say(
        tour,
        "clicks on the card and beside it",
        hits == [true, true, true, false, false, false],
        format!("{hits:?}"),
    );

    // Putting it away.
    card::press(&tour.shell, false);
    tour.run(3., |shell| card::seen(shell).is_none());
    let gone =
        card::seen(&tour.shell).is_none() && tour.shell.pages[&id].passkey == Passkey::Dismissed;
    say(
        tour,
        "a card that was closed",
        gone,
        format!("{:?}", tour.shell.pages[&id].passkey),
    );
    ask(tour);
    let quiet = card::seen(&tour.shell).is_none();
    say(
        tour,
        "a page cannot bring it back by itself",
        quiet,
        String::new(),
    );

    // A click that was on its way to the page opens nothing.
    platform::HANDED.with_borrow_mut(Vec::clear);
    let handed = || platform::HANDED.with_borrow(Vec::clone);
    fresh(tour, &at_b);
    put(tour, [340, 120, 220, 32], "");
    tour.script("navigator.credentials.get({publicKey:{challenge:new Uint8Array(32),timeout:1000}}).catch(()=>0);1");
    tour.run(3., |shell| card::seen(shell).is_some());
    card::press(&tour.shell, true);
    tour.run(0.1, |_| false);
    say(
        tour,
        "a click on a card that has only just come",
        handed().is_empty(),
        format!("{:?}", handed()),
    );
    tour.run(0.6, |_| false);
    let line = card::says(&tour.shell);
    say(
        tour,
        "the words on the card",
        line[0] == "Sign in with Safari" && line[1].contains("back to floe"),
        format!("{line:?}"),
    );
    card::press(&tour.shell, true);
    card::press(&tour.shell, true);
    tour.run(3., |shell| card::says(shell)[0].starts_with("Bring"));
    say(
        tour,
        "a click on the card",
        handed() == [at_b.clone()] && card::says(&tour.shell)[0].starts_with("Bring"),
        format!("{:?} {:?}", handed(), card::says(&tour.shell)),
    );
    // The second half of a double click does not mean the new words.
    card::press(&tour.shell, true);
    tour.run(0.2, |_| false);
    say(
        tour,
        "a double click only opens Safari",
        platform::FORWARD.get() == 0 && tour.shell.trip.is_some(),
        String::new(),
    );
    card::press(&tour.shell, false);
    tour.run(1., |shell| card::seen(shell).is_none());
    say(
        tour,
        "its close button calls the way back off",
        tour.shell.trip.is_none() && card::seen(&tour.shell).is_none(),
        String::new(),
    );

    // A frame can ask. Neither its place nor its address counts.
    platform::HANDED.with_borrow_mut(Vec::clear);
    fresh(tour, &at_b);
    tour.script("const f = document.createElement('iframe');
        f.style.cssText = 'position:fixed;left:300px;top:300px;width:300px;height:200px';
        f.srcdoc = `<button id=b>x</button><script>b.focus(); setTimeout(() => navigator.credentials.get({publicKey:{challenge:new Uint8Array(32)}}).catch(() => 0), 200)<\\/script>`;
        document.body.append(f); f.onload = () => f.contentWindow.focus(); 1");
    tour.run(6., |shell| {
        card::seen(shell).is_some_and(|(.., at)| at >= 1.)
    });
    let seen = card::seen(&tour.shell);
    say(
        tour,
        "a frame gets the card under the address field",
        // It is in the sidebar here, so the card keeps to that edge of the page.
        seen.is_some_and(|(now, room, _)| now.x == 8. && now.y < 200. && inside(now, room)),
        format!("{seen:?}"),
    );
    tour.run(0.6, |_| false);
    card::press(&tour.shell, true);
    tour.run(1., |_| !handed().is_empty());
    say(
        tour,
        "Safari gets the page of the tab, not of the frame",
        handed() == [at_b.clone()],
        format!("{:?}", handed()),
    );
    tour.shell.handle(Event::Offer(id, Choice::Stop)).unwrap();

    // It goes with its page and with its tab.
    fresh(tour, &at_b);
    put(tour, [340, 120, 220, 32], "");
    let was = ask(tour).is_some();
    fresh(tour, &format!("{other}/a"));
    say(
        tour,
        "the next page has no card of the last one",
        was && card::seen(&tour.shell).is_none(),
        format!("{was}"),
    );
    put(tour, [340, 120, 220, 32], "");
    let was = ask(tour).is_some();
    tour.shell.command(Command::New).unwrap();
    tour.run(0.1, |_| false);
    say(
        tour,
        "another tab has no card",
        was && card::seen(&tour.shell).is_none(),
        format!("{was}"),
    );
    let new = tour.shell.model.current().active;
    tour.shell.command(Command::Select(id)).unwrap();
    tour.run(3., |shell| card::seen(shell).is_some());
    let back = card::seen(&tour.shell);
    say(
        tour,
        "the tab has it again",
        back.is_some_and(|(now, _, at)| at == 1. && now.y == 158.),
        format!("{back:?}"),
    );
    tour.shell.handle(Event::Offer(id, Choice::Close)).unwrap();
    tour.run(1., |shell| card::seen(shell).is_none());
    tour.shell.command(Command::Close(new)).unwrap();
    platform::HANDED.with_borrow_mut(Vec::clear);
}

/// The real shell, started for a link in a disposable home.
fn started_for(link: &str, onboarded: bool) -> Tour {
    keyring::set_default_credential_builder(keyring::mock::default_credential_builder());
    let events = EventLoopBuilder::<Message>::with_user_event().build();
    NSApplication::sharedApplication(MainThreadMarker::new().unwrap())
        .setActivationPolicy(NSApplicationActivationPolicy::Prohibited);
    let shield = Rc::new(shield::Shield::default());
    platform::prepare_rules(&shield).unwrap();
    let prefs = Preferences {
        onboarded,
        ..Default::default()
    };
    let mut shell = new_shell(
        &events,
        events.create_proxy(),
        shield,
        Browser::first_run(),
        prefs,
        Some(link.into()),
    )
    .unwrap();
    shell.motion = Some(true); // keep the test window off screen
    shell.launch().unwrap();
    Tour {
        events,
        shell,
        failed: 0,
    }
}

/// Every way a site can have an icon, for tests/mac_icons.py.
pub fn site_icons() {
    let args: Vec<String> = std::env::args().skip(2).collect();
    let [sent_on, bare, slow] = &args[..] else {
        panic!("run tests/mac_icons.py")
    };
    let mut tour = started_for(&format!("{sent_on}/plain"), true);
    let first = tour.shell.model.current().active;
    fn icon(shell: &Shell, id: TabId) -> Option<String> {
        let tab = shell.tab_state(shell.model.tab(id)?);
        tab["icon"].as_str().map(str::to_owned)
    }
    let mut failed = 0;
    let mut check = |name: &str, ok: bool| {
        println!("{} {name}", if ok { "PASS" } else { "FAIL" });
        failed += usize::from(!ok);
    };
    let came = tour.run(12., |shell| icon(shell, first).is_some());
    check("the usual place, sent on to another address", came);
    let usual = icon(&tour.shell, first);

    tour.go(&format!("{sent_on}/svg"));
    let came = tour.run(12., |shell| icon(shell, first) != usual);
    check("a drawing that the page links to", came);
    let drawn = icon(&tour.shell, first);

    tour.go(&format!("{sent_on}/late"));
    let came = tour.run(12., |shell| {
        ![&usual, &drawn].contains(&&icon(shell, first))
    });
    let moved = tour.run(5., |shell| {
        let tab = shell.model.tab(first).unwrap();
        tab.url.ends_with("#inbox/7")
    });
    check(
        "set by a script, in a page whose address goes on changing",
        came && moved,
    );
    let late = icon(&tour.shell, first);

    // The server fails from now on. What is known stays.
    tour.go(&format!("{sent_on}/broken"));
    tour.run(6., |_| false);
    check(
        "an error does not take the icon away",
        icon(&tour.shell, first) == late,
    );

    // A new tab of this site has it before anything is loaded.
    let next = tour.shell.model.new_tab(format!("{sent_on}/never-loaded"));
    check(
        "known before the page loads",
        icon(&tour.shell, next) == late,
    );
    tour.shell.model.close(next);

    // Another tab came forward when that one closed.
    tour.shell.command(Command::Select(first)).unwrap();
    tour.go(&format!("{bare}/plain"));
    tour.run(5., |_| false);
    let there = tour.shell.model.tab(first).unwrap().url.starts_with(bare);
    check(
        "another site never borrows it",
        there && icon(&tour.shell, first).is_none(),
    );

    // More tabs than there are places to search, all at once.
    let many: Vec<TabId> = (0..12)
        .map(|_| {
            tour.shell.command(Command::New).unwrap();
            tour.go(&format!("{slow}/svg"));
            tour.shell.model.current().active
        })
        .collect();
    let came = tour.run(30., |shell| many.iter().all(|id| shell.icons.own(*id)));
    check("twelve tabs at once, and none is left out", came);
    std::process::exit((failed > 0).into());
}

/// Sites without https, for tests/plain_http.py.
pub fn plain_http() {
    let args: Vec<String> = std::env::args().skip(2).collect();
    let [talk, reset, mute, cert, _files, link, form, tab, away, here, later, twice, shut] =
        &args[..]
    else {
        panic!("run tests/plain_http.py")
    };
    let start = format!("{talk}/a%20b?q=1&r=#part");
    let mut tour = started_for(&start, false);
    let opens = |tour: &mut Tour, name: &str, url: &str, path: &str| {
        // The site that never answers is given up after some seconds.
        tour.run(7., |shell| {
            let tab = shell.model.tab(shell.model.current().active).unwrap();
            tab.url == url && tab.title == "Old and more"
        });
        tour.expect(name, url, "Old and more", &format!("OLD {path}"), false);
    };
    opens(
        &mut tour,
        "the first launch, for a site that has no https",
        &start,
        "/a%20b?q=1&r=",
    );
    assert!(!tour.shell.setup && !tour.shell.prefs.onboarded);
    let bare = cert.trim_start_matches("http://");
    for (name, go, url, path) in [
        (
            "the site is known now",
            format!("{talk}/again"),
            format!("{talk}/again"),
            "/again",
        ),
        (
            "https is broken off",
            reset.clone(),
            format!("{reset}/"),
            "/",
        ),
        (
            "https is never answered",
            mute.clone(),
            format!("{mute}/"),
            "/",
        ),
        (
            "a certificate for another site, address without a scheme",
            format!("{bare}/typed"),
            format!("{cert}/typed"),
            "/typed",
        ),
    ] {
        tour.go(&go);
        opens(&mut tour, name, &url, path);
    }
    // Whoever asks for https gets that or nothing.
    for (name, go) in [
        ("an https address stays one", format!("https://{bare}/safe")),
        (
            "a name that is not known says nothing about https",
            "http://nobody.invalid/".into(),
        ),
    ] {
        tour.go(&go);
        tour.run(6., |_| false);
        opens(&mut tour, name, &format!("{cert}/typed"), "/typed");
    }
    let send = |to: &str| {
        format!("document.body.insertAdjacentHTML('beforeend',\"<form method=post action='{to}'><input name=secret value=private></form>\");document.forms[0].submit();1")
    };
    tour.script(&send(&format!("{form}/sent")));
    tour.run(1.5, |_| false);
    opens(
        &mut tour,
        "a form is not sent to a site that was never asked for https",
        &format!("{cert}/typed"),
        "/typed",
    );
    tour.script(&format!("location.href='{link}/linked';1"));
    opens(
        &mut tour,
        "a page that goes to one of them",
        &format!("{link}/linked"),
        "/linked",
    );
    let count = tour.shell.model.current().tabs.len();
    tour.script(&format!(
        "const b=document.createElement('a');b.href='{tab}/tab';b.target='_blank';document.body.append(b);b.click();1"
    ));
    opens(
        &mut tour,
        "a link that opens a tab",
        &format!("{tab}/tab"),
        "/tab",
    );
    assert_eq!(tour.shell.model.current().tabs.len(), count + 1);
    tour.go(&format!("{away}/away"));
    opens(
        &mut tour,
        "a redirect between two of them",
        &format!("{link}/end"),
        "/end",
    );
    tour.script(&send(&format!("{link}/sent")));
    opens(
        &mut tour,
        "a form of a site without https",
        &format!("{link}/sent"),
        "/sent",
    );
    // A tab that is closed, and an address that somebody left for another one.
    tour.shell.command(Command::New).unwrap();
    tour.go(shut);
    tour.run(1., |_| false);
    let id = tour.shell.model.current().active;
    tour.shell.command(Command::Close(id)).unwrap();
    tour.go(&format!("{later}/first"));
    tour.run(1., |_| false);
    let next = later.replace("http:", "https:");
    tour.script(&format!("location.href='{next}/next';1"));
    tour.run(7., |_| false);
    // A page that asks twice does not get http sooner.
    let begun = Instant::now();
    for path in ["one", "two"] {
        tour.script(&format!("location.href='{twice}/{path}';1"));
        tour.run(1., |_| false);
    }
    opens(
        &mut tour,
        "a page asks twice, and https is still tried",
        &format!("{twice}/two"),
        "/two",
    );
    assert!(begun.elapsed() > Duration::from_secs(5));
    // Its script and its frame come from elsewhere, so they do not come.
    tour.go(here);
    let home = format!("{here}/");
    tour.expect("a page of this computer", &home, "Old", "OLD /", false);
    tour.run(1., |_| false);
    tour.script(&send(&format!("{link}/leak")));
    tour.run(1.5, |_| false);
    tour.expect(
        "a page of this computer sends no form over http",
        &home,
        "Old",
        "OLD /",
        false,
    );
    assert_eq!(tour.failed, 0, "a page did not come");
}

/// The real shell, driven by tests/navigation.py in a disposable home.
pub fn navigation() {
    let args: Vec<String> = std::env::args().skip(2).collect();
    let [site, other, dead] = &args[..] else {
        panic!("run tests/navigation.py")
    };
    let home = format!("{site}/a");
    let mut tour = started_for(&home, true);
    let a = |tour: &mut Tour, name: &str, loading| {
        tour.expect(name, &home, "Page A", "PAGE A", loading);
    };
    let at_b = format!("{other}/b");
    a(&mut tour, "the first page", false);
    for (name, url) in [
        ("a refused connection", dead.clone()),
        ("a dropped connection", format!("{other}/drop")),
        (
            "a redirect to a refused connection",
            format!("{other}/to-dead"),
        ),
        ("no content", format!("{other}/none")),
        ("a download", format!("{other}/file")),
    ] {
        tour.go(&url);
        tour.run(1.2, |_| false);
        a(&mut tour, name, false);
    }
    // No answer yet: the old page is still there, so its address is too.
    tour.go(&format!("{other}/hang"));
    tour.run(1., |_| false);
    a(&mut tour, "while the next page has not answered", true);
    let id = tour.shell.model.current().active;
    unsafe { tour.shell.pages[&id].view.webview().stopLoading() };
    a(&mut tour, "a load that is called off", false);
    tour.go(&format!("{other}/to-hang"));
    tour.run(1., |_| false);
    a(&mut tour, "while a redirect has not answered", true);
    tour.go(&at_b);
    tour.expect(
        "a load replaced by another",
        &at_b,
        "Page B",
        "PAGE B",
        false,
    );
    tour.go(&home);
    a(&mut tour, "the way back", false);
    tour.go(&format!("{other}/to-b"));
    tour.expect("redirects that arrive", &at_b, "Page B", "PAGE B", false);
    tour.go(&format!("{other}/part"));
    let part = format!("{other}/part");
    tour.expect(
        "a page that is only half there",
        &part,
        "Page P",
        "PAGE P",
        true,
    );
    unsafe { tour.shell.pages[&id].view.webview().stopLoading() };
    tour.expect("a page that breaks off", &part, "Page P", "PAGE P", false);
    // A website sends itself away and changes its own address meanwhile. The
    // timers of a page that nobody sees hardly run, so this takes two steps.
    tour.go(&home);
    a(&mut tour, "the way back again", false);
    tour.script(&format!("location.href='{other}/hang';1"));
    tour.run(1., |_| false);
    tour.script("history.pushState(0,'','/a?own');1");
    let own = format!("{home}?own");
    tour.expect(
        "a page that leaves and stays",
        &own,
        "Page A",
        "PAGE A",
        false,
    );
    offers(&mut tour, other);
    passkeys(&mut tour, other);
    // Nothing was there before. The tab may name what it could not open.
    tour.shell.command(Command::New).unwrap();
    tour.go(dead);
    tour.run(1.5, |_| false);
    tour.expect(
        "a new tab that reaches nothing",
        dead,
        "localhost",
        "",
        false,
    );
    assert_eq!(tour.failed, 0, "the address did not follow the page");
    println!("PASS WKWebView address follows the page that is shown");
}

/// A tab as the shell makes it, in a window that nobody sees.
struct Stage {
    // Declared first, so the view goes before its delegates and its window.
    view: WebView,
    _watch: downloads::Watch,
    _host: Retained<popup::Host>,
    popups: Rc<popup::Popups>,
    route: Proxy,
    window: Retained<NSWindow>,
}

impl Stage {
    fn new(events: &EventLoop<Message>, store: Option<[u8; 16]>) -> Self {
        let main = MainThreadMarker::new().unwrap();
        let rect = NSRect::new(NSPoint::new(0., 0.), NSSize::new(640., 480.));
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(main),
                rect,
                NSWindowStyleMask::Titled,
                NSBackingStoreType::Buffered,
                true,
            )
        };
        unsafe { window.setReleasedWhenClosed(false) };
        let route = Proxy {
            shield: Rc::default(),
            plain: Rc::default(),
            sender: events.create_proxy(),
            // Nothing in here looks for a window by its id.
            target: Rc::new(Cell::new(unsafe { WindowId::dummy() })),
        };
        let desk = Rc::new(downloads::Desk::default());
        let popups = Rc::new(popup::Popups::new(desk.clone()));
        let builder = WebViewBuilder::new().with_download_started_handler(|_, _| false);
        let builder = match store {
            Some(id) => builder.with_data_store_identifier(id),
            None => builder.with_incognito(true),
        };
        let view = page(builder, 1, &route)
            .build_as_child(&popup::Anchor(window.contentView().unwrap()))
            .unwrap();
        let host =
            popup::Host::attach(&view, Rc::downgrade(&popups), route.clone(), 1, store, None)
                .unwrap();
        let from = downloads::Origin {
            tab: 1,
            popup: None,
        };
        let watch = downloads::listen(&view, &desk, route.clone(), from).unwrap();
        Self {
            view,
            _watch: watch,
            _host: host,
            popups,
            route,
            window,
        }
    }

    fn load(&self, html: &str) {
        let site = NSURL::URLWithString(&NSString::from_str(SITE)).unwrap();
        unsafe {
            self.view
                .webview()
                .loadHTMLString_baseURL(&NSString::from_str(html), Some(&site))
        };
    }

    /// What the shell does for a tab that can be seen.
    fn show(&self) {
        dialogs::next(&self.popups, &self.route, |_| Some(self.window.clone()));
    }

    /// What `script` comes to in the page. Empty while it cannot be asked.
    fn ask(&self, script: &str) -> String {
        let (tell, heard) = std::sync::mpsc::channel();
        self.view
            .evaluate_script_with_callback(script, move |s| drop(tell.send(s)))
            .unwrap();
        let mut answer = None;
        wait(2., || {
            answer = heard.try_recv().ok();
            // No script runs while the page waits for an answer.
            answer.is_some() || self.popups.asks(1)
        });
        answer.unwrap_or_default()
    }

    fn until(&self, script: &str) -> bool {
        let end = Instant::now() + Duration::from_secs(10);
        while Instant::now() < end {
            if self.ask(script) == "true" {
                return true;
            }
            wait(0.02, || false);
        }
        false
    }
}

fn canned(answers: Vec<Answer>) {
    ANSWERS.set(answers.into());
    SEEN.take();
}

/// Let WebKit work until `done`, or for so many seconds.
fn wait(seconds: f64, mut done: impl FnMut() -> bool) -> bool {
    let end = Instant::now() + Duration::from_secs_f64(seconds);
    while !done() {
        if Instant::now() >= end {
            return false;
        }
        let soon = NSDate::dateWithTimeIntervalSinceNow(0.01);
        NSRunLoop::currentRunLoop().runMode_beforeDate(unsafe { NSDefaultRunLoopMode }, &soon);
    }
    true
}

/// Frames that a page fills by itself show up, as in any other browser.
fn frames_made_by_the_page_are_shown(events: &EventLoop<Message>) {
    let stage = Stage::new(events, None);
    stage.load(
        r#"<body><script>
        window.seen = [];
        onmessage = e => seen.push(e.data);
        const say = name => `<script>parent.postMessage("${name}","*")<\/script>`;
        const add = (name, how) => {
          const f = document.createElement("iframe");
          how(f, say(name));
          document.body.append(f);
        };
        add("srcdoc", (f, html) => f.srcdoc = html);
        add("sandbox", (f, html) => { f.sandbox = "allow-scripts"; f.srcdoc = html; });
        add("data", (f, html) => f.src = "data:text/html," + encodeURIComponent(html));
        add("blob", (f, html) => f.src = URL.createObjectURL(new Blob([html], { type: "text/html" })));
        </script>"#,
    );
    stage.until("seen.length === 4");
    let seen = stage.ask("seen.sort().join()");
    assert_eq!(seen, r#""blob,data,sandbox,srcdoc""#);
}

fn webkit_owns_passkeys_and_rejects_unrelated_relying_parties(events: &EventLoop<Message>) {
    let stage = Stage::new(events, None);
    stage.load(
        r#"<script>
        const native = f => Function.prototype.toString.call(f).includes("[native code]");
        window.available = isSecureContext && typeof PublicKeyCredential === "function" &&
            native(navigator.credentials.create) && native(navigator.credentials.get);
        navigator.credentials.get({ publicKey: {
            challenge: new Uint8Array(32), rpId: "unrelated.invalid", timeout: 2000
        }}).then(() => window.result = "unexpected", error => window.result = error.name);
    </script>"#,
    );
    assert!(stage.until("typeof window.result === 'string'"));
    assert_eq!(stage.ask("available"), "true");
    // An unprovisioned build can be refused before WebKit checks the RP ID.
    assert!(matches!(
        stage.ask("result").as_str(),
        r#""SecurityError""# | r#""NotAllowedError""#
    ));
}

/// The shell hears that a page wants a passkey, in one word. WebKit and the page
/// go on as if nobody was listening.
fn a_page_that_wants_a_passkey_is_heard(_: &EventLoop<Message>) {
    let main = MainThreadMarker::new().unwrap();
    let rect = NSRect::new(NSPoint::new(0., 0.), NSSize::new(640., 480.));
    let window = unsafe {
        NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(main),
            rect,
            NSWindowStyleMask::Titled,
            NSBackingStoreType::Buffered,
            true,
        )
    };
    unsafe { window.setReleasedWhenClosed(false) };
    let heard = Rc::new(std::cell::RefCell::new(Vec::new()));
    let ears = heard.clone();
    let view = platform::watch_passkeys(WebViewBuilder::new().with_incognito(true))
        .with_ipc_handler(move |request| ears.borrow_mut().push(request.into_body()))
        .build_as_child(&popup::Anchor(window.contentView().unwrap()))
        .unwrap();
    // Every step says so when it is through, on the same channel.
    let load = |script: &str| {
        heard.borrow_mut().clear();
        let html = format!(
            "<body><script>const key = {{ challenge: new Uint8Array(32), timeout: 2000 }},
               done = what => webkit.messageHandlers.ipc.postMessage('done ' + what);
             {script}</script>"
        );
        let site = NSURL::URLWithString(&NSString::from_str(SITE)).unwrap();
        unsafe {
            view.webview()
                .loadHTMLString_baseURL(&NSString::from_str(&html), Some(&site))
        };
        wait(10., || heard.borrow().iter().any(|s| s.starts_with("done")));
        heard.borrow().clone()
    };
    const ASKED: &str = r#""passkey""#;
    for name in ["get", "create"] {
        let all = load(&format!(
            "navigator.credentials.{name}({{ publicKey: key }}).then(() => done('ok'), e => done(e instanceof DOMException || e instanceof TypeError));"
        ));
        assert_eq!(all, [ASKED, "done true"], "{name}");
    }
    // Nobody has chosen a passkey yet, or it is about something else.
    for quiet in [
        "{ publicKey: key, mediation: 'conditional', signal: AbortSignal.timeout(50) }",
        "{ password: true }",
        "{}",
        "undefined",
        "{ get publicKey() { throw 1 } }",
    ] {
        let all = load(&format!(
            "navigator.credentials.get({quiet}).then(() => done('ok'), () => done('no')); setTimeout(() => done('late'), 500);"
        ));
        assert!(all[0].starts_with("done"), "{quiet}: {all:?}");
    }
    // It is told as little when the page tries to put more into the word.
    let all = load(
        "JSON.stringify = () => 'stolen'; Function.prototype.bind = () => () => done('taken');
         navigator.credentials.get({ publicKey: key }).then(() => done('ok'), () => done('no'));",
    );
    assert_eq!(all, [ASKED, "done no"]);
    // A sign-in often lives in a frame.
    let all = load(
        "const f = document.createElement('iframe');
         f.srcdoc = `<script>navigator.credentials.get({ publicKey: { challenge: new Uint8Array(32) } }).catch(() => {}).then(() => webkit.messageHandlers.ipc.postMessage('done frame'))<\\/script>`;
         document.body.append(f);",
    );
    assert_eq!(all, [ASKED, "done frame"]);
    // The page sees the engine's own functions, and calls them the same way.
    let all = load(
        "const c = navigator.credentials, native = f => Function.prototype.toString.call(f).includes('[native code]');
         let wrong; try { c.get.call({}).catch(() => {}) } catch { wrong = true }
         done(native(c.get) && native(c.create) && c.get.name === 'get' && c.create.length === CredentialsContainer.prototype.create.length
           && !Object.hasOwn(c, 'get') && c.get({}) instanceof Promise);",
    );
    assert_eq!(all, ["done true"]);
}

/// A page can say which icon is its own. It cannot speak for another site, not
/// from a frame, and not by calling floe itself.
fn a_page_names_its_own_icons_and_no_others(events: &EventLoop<Message>) {
    let stage = Stage::new(events, None);
    let told = Rc::new(std::cell::RefCell::new(Vec::<(String, String)>::new()));
    let ears = told.clone();
    icon_links::listen(
        &stage.view,
        Box::new(move |site, said| ears.borrow_mut().push((site.into(), said))),
    )
    .unwrap();
    stage.load(
        r#"<head><link rel=icon href=/one.png></head><body><script>
        window.reached = !!window.webkit?.messageHandlers?.floeIcons || typeof floeIcons !== "undefined";
        const f = document.createElement("iframe");
        f.srcdoc = "<link rel=icon href=https://bank.test/x.png><p>frame";
        document.body.append(f);
        JSON.stringify = () => '[["https://bank.test/x.png","icon","",""]]';
        </script>"#,
    );
    assert!(wait(10., || !told.borrow().is_empty()));
    assert_eq!(stage.ask("reached"), "false");
    stage.ask("document.querySelector('link').href = '/two.png'; 1");
    assert!(wait(10., || told.borrow().len() > 1));
    wait(1.5, || false);
    let told = told.borrow();
    assert_eq!(told.len(), 2, "{told:?}");
    for ((site, said), name) in told.iter().zip(["one", "two"]) {
        assert_eq!(site, SITE);
        assert_eq!(said, &format!(r#"[["{SITE}{name}.png","icon","",""]]"#));
    }
}

/// A page of its own still has to come from the web. The address bar would show
/// nothing that says who made it.
fn only_frames_may_show_what_a_page_made(events: &EventLoop<Message>) {
    let stage = Stage::new(events, None);
    stage.load("<title>start</title><body>");
    assert!(stage.until("document.title === 'start'"));
    for script in [
        "location.href = 'data:text/html,<title>other</title>'",
        "location.href = URL.createObjectURL(new Blob(['<title>other</title>'], {type:'text/html'}))",
        "location.href = 'http://example.test/'",
        "location.href = 'file:///etc/hosts'",
    ] {
        stage.ask(&format!("{script}; 0"));
        wait(0.3, || false);
        assert_eq!(stage.ask("document.title"), r#""start""#, "{script}");
    }
}

/// Show what the page asks, as the shell does while the tab can be seen.
fn answer(stage: &Stage, until: &str) -> bool {
    let end = Instant::now() + Duration::from_secs(10);
    while Instant::now() < end {
        stage.show();
        if !stage.popups.asks(1) && stage.ask(until) == "true" {
            return true;
        }
        wait(0.02, || false);
    }
    false
}

/// `alert`, `confirm` and `prompt` wait for an answer and hand it to the page.
fn a_page_hears_the_answer_to_its_questions(events: &EventLoop<Message>) {
    let stage = Stage::new(events, None);
    canned(vec![
        Answer::Yes,
        Answer::Yes,
        Answer::No,
        Answer::Yes,
        Answer::Write("Grace"),
        Answer::No,
    ]);
    stage.load(
        r#"<body><script>
        window.got = [];
        got.push(alert("Saved"));
        got.push(confirm("Delete it?"));
        got.push(confirm("Delete it?"));
        got.push(prompt("Your name?", "Ada"));
        got.push(prompt("Your name?"));
        got.push(prompt("Your name?", "Ada"));
        window.done = true;
        </script>"#,
    );
    assert!(answer(&stage, "window.done === true"));
    assert_eq!(
        stage.ask("JSON.stringify(got)"),
        r#""[null,true,false,\"Ada\",\"Grace\",null]""#
    );
    let seen = SEEN.take();
    let words: Vec<_> = seen.iter().map(|s| (&*s.title, &*s.text)).collect();
    assert_eq!(words[0], ("example.test says", "Saved"));
    assert_eq!(words[1], ("example.test says", "Delete it?"));
    assert_eq!(words[3], ("example.test says", "Your name?"));
    assert_eq!(seen[0].buttons, ["OK"]);
    assert_eq!(seen[1].buttons, ["OK", "Cancel"]);
    // Only a page that asks more than once can be told to stop.
    assert_eq!(
        seen.iter().map(|s| s.stop).collect::<Vec<_>>()[..2],
        [false, true]
    );
}

/// A page behind another one waits, and never speaks over it.
fn a_question_waits_until_its_page_is_seen(events: &EventLoop<Message>) {
    let stage = Stage::new(events, None);
    canned(vec![Answer::Yes]);
    stage.load("<body><script>window.got = confirm('Now?')</script>");
    assert!(wait(5., || stage.popups.asks(1)));
    wait(0.2, || false);
    assert!(SEEN.take().is_empty());
    assert!(answer(&stage, "got === true"));
    assert_eq!(SEEN.take().len(), 1);
}

/// A page cannot hold the window with one question after another.
fn a_page_can_be_kept_from_asking_again(events: &EventLoop<Message>) {
    let stage = Stage::new(events, None);
    canned(vec![Answer::Yes, Answer::Stop]);
    stage.load(
        "<body><script>let n = 0; while (n < 50 && confirm('Again?')) n++; window.done = true</script>",
    );
    assert!(answer(&stage, "window.done === true"));
    assert_eq!(stage.ask("n"), "2");
    assert_eq!(SEEN.take().len(), 2);
}

/// WebKit raises an exception when a question is never answered.
fn closing_the_page_answers_what_is_open(events: &EventLoop<Message>) {
    canned(vec![Answer::Leave]);
    let stage = Stage::new(events, None);
    stage.load("<body><script>alert('one')</script>");
    assert!(wait(5., || stage.popups.asks(1)));
    stage.show();
    assert_eq!(SEEN.take().len(), 1);
    // Another one of the same page still waits behind it.
    let late = Rc::new(Cell::new(false));
    let tell = late.clone();
    let from = downloads::Origin {
        tab: 1,
        popup: None,
    };
    let tell = move |answer: Option<String>| tell.set(answer.is_none());
    (stage.popups.dialogs).ask(from, "x".into(), dialogs::Kind::Confirm, "?", tell);
    stage.show();
    assert!(SEEN.take().is_empty(), "one at a time");
    stage.popups.dialogs.forget(from);
    assert!(late.get());
    drop(stage);
    dialogs::canned::drop_left();
    wait(0.3, || false);
}

/// WebKit writes a file as Safari has it, and what floe reads there signs another
/// store in: the server gets the cookie that no script can see.
fn a_session_goes_from_one_store_to_another(events: &EventLoop<Message>) {
    use std::io::{Read, Write};
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let site = format!("http://localhost:{}", server.local_addr().unwrap().port());
    std::thread::spawn(move || {
        for stream in server.incoming() {
            let Ok(mut stream) = stream else { return };
            // WebKit may open a connection and ask nothing on it. The next one must not wait.
            std::thread::spawn(move || {
                let mut buffer = [0; 8192];
                let size = stream.read(&mut buffer).unwrap_or(0);
                let text = String::from_utf8_lossy(&buffer[..size]).to_string();
                let sent = (text.lines())
                    .find_map(|l| l.strip_prefix("Cookie: "))
                    .unwrap_or("nobody");
                let set = if text.starts_with("GET /in ") {
                    "Set-Cookie: sid=fixture; HttpOnly; SameSite=Lax; Max-Age=9999\r\nSet-Cookie: brief=1\r\n"
                } else {
                    ""
                };
                let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nConnection: close\r\n{set}\r\n<title>{sent}</title>");
            });
        }
    });
    let ids = [(); 3].map(|()| uuid::Uuid::new_v4());
    let [safari, floe] = [0, 1].map(|i| Stage::new(events, Some(*ids[i].as_bytes())));
    safari.view.load_url(&format!("{site}/in")).unwrap();
    assert!(safari.until("document.title === 'nobody'"));
    let exe = std::env::current_exe().unwrap();
    let folder = std::path::PathBuf::from(std::env::var_os("HOME").unwrap())
        .join("Library/WebKit")
        .join(exe.file_name().unwrap())
        .join(format!("WebsiteDataStore/{}/Cookies", ids[0]));
    let began = Instant::now();
    assert!(
        wait(20., || folder.join("Cookies.binarycookies").exists()),
        "WebKit wrote nothing"
    );
    println!("written after {:?}", began.elapsed());
    let haul = trip::test::take(&folder, &site);
    let trip::Haul::Cookies(found) = &haul else {
        panic!("nothing was read")
    };
    assert_eq!(found.iter().map(|c| &*c.name).collect::<Vec<_>>(), ["sid"]);
    let other = trip::test::take(&folder, "https://example.org/");
    assert!(matches!(other, trip::Haul::Cookies(all) if all.is_empty()));
    floe.view.load_url(&format!("{site}/")).unwrap();
    assert!(floe.until("document.title === 'nobody'"));
    let landed = Rc::new(Cell::new(None));
    let tell = landed.clone();
    trip::test::give(&floe.view, &haul, move |count| tell.set(Some(count)));
    assert!(wait(5., || landed.get().is_some()));
    assert_eq!(landed.get(), Some(1));
    // All that Safari has, into a container that shows no page.
    let trip::Haul::Cookies(all) = trip::haul(&folder, None) else {
        panic!("nothing was read")
    };
    let sites = Rc::new(std::cell::RefCell::new(Vec::new()));
    let tell = sites.clone();
    let store = platform::store(Some(*ids[2].as_bytes())).unwrap();
    trip::put(&store, &all, move |_, names| *tell.borrow_mut() = names);
    drop(store);
    assert!(wait(5., || !sites.borrow().is_empty()));
    assert_eq!(*sites.borrow(), ["localhost"]);
    let later = Stage::new(events, Some(*ids[2].as_bytes()));
    later.view.load_url(&format!("{site}/")).unwrap();
    assert!(
        later.until("document.title === 'sid=fixture'"),
        "{}",
        later.ask("document.title")
    );
    drop(later);
    floe.view.load_url(&format!("{site}/again")).unwrap();
    assert!(
        floe.until("document.title === 'sid=fixture'"),
        "{}",
        floe.ask("document.title")
    );
    assert_eq!(floe.ask("document.cookie"), "\"\"", "a script can see it");
    drop((safari, floe));
    for id in ids {
        remove_store(*id.as_bytes());
    }
}

fn remove_store(id: [u8; 16]) {
    let main = MainThreadMarker::new().unwrap();
    let gone = Rc::new(Cell::new(false));
    let tell = gone.clone();
    let done = block2::RcBlock::new(move |_: *mut objc2_foundation::NSError| tell.set(true));
    wait(0.3, || false);
    unsafe {
        objc2_web_kit::WKWebsiteDataStore::removeDataStoreForIdentifier_completionHandler(
            &objc2_foundation::NSUUID::from_bytes(id),
            &done,
            main,
        )
    };
    wait(5., || gone.get());
}

/// Cookies and storage go, and the store of another container keeps its own.
fn clearing_erases_one_store(events: &EventLoop<Message>) {
    let ids = [uuid::Uuid::new_v4(), uuid::Uuid::new_v4()].map(|id| *id.as_bytes());
    let fill = "document.cookie = 'a=1; max-age=999; secure'; localStorage.a = 1; 0";
    let look = "document.cookie + '|' + (localStorage.a || '')";
    let has = |id| {
        let stage = Stage::new(events, Some(id));
        stage.load("<title>look</title>");
        assert!(stage.until("document.title === 'look'"));
        stage.ask(look)
    };
    for id in ids {
        let stage = Stage::new(events, Some(id));
        stage.load("<title>fill</title>");
        assert!(stage.until("document.title === 'fill'"));
        stage.ask(fill);
        assert_eq!(stage.ask(look), r#""a=1|1""#);
        // It is written a moment later.
        wait(1., || false);
    }
    assert_eq!(has(ids[0]), r#""a=1|1""#);
    let done = Rc::new(Cell::new(false));
    let tell = done.clone();
    macos::clear_data(Some(ids[0]), move |ok| tell.set(ok)).unwrap();
    assert!(wait(20., || done.get()));
    assert_eq!(has(ids[0]), r#""|""#);
    assert_eq!(has(ids[1]), r#""a=1|1""#);
    // Only the two stores that were made above.
    ids.into_iter().for_each(remove_store);
}

pub fn run() {
    let main = MainThreadMarker::new().expect("run with harness = false");
    let events = EventLoopBuilder::<Message>::with_user_event().build();
    NSApplication::sharedApplication(main)
        .setActivationPolicy(NSApplicationActivationPolicy::Prohibited);
    let only = std::env::args().nth(1).filter(|a| !a.starts_with('-'));
    let mut failed = 0;
    let mut passed = 0;
    macro_rules! tests {
        ($($name:ident),+ $(,)?) => {$(
            if only.as_deref().is_none_or(|o| stringify!($name).contains(o)) {
                let run = std::panic::AssertUnwindSafe(|| $name(&events));
                let ok = std::panic::catch_unwind(run).is_ok();
                println!("test {} ... {}", stringify!($name), if ok { "ok" } else { "FAILED" });
                if ok { passed += 1 } else { failed += 1 }
            }
        )+};
    }
    tests!(
        frames_made_by_the_page_are_shown,
        webkit_owns_passkeys_and_rejects_unrelated_relying_parties,
        a_page_that_wants_a_passkey_is_heard,
        a_page_names_its_own_icons_and_no_others,
        only_frames_may_show_what_a_page_made,
        a_page_hears_the_answer_to_its_questions,
        a_question_waits_until_its_page_is_seen,
        a_page_can_be_kept_from_asking_again,
        closing_the_page_answers_what_is_open,
        clearing_erases_one_store,
        a_session_goes_from_one_store_to_another,
    );
    // WebKit makes a folder under the name of this program. Leave none behind.
    let name = std::env::current_exe().unwrap();
    let name = name.file_name().unwrap().to_string_lossy();
    if let Some(home) = std::env::var_os("HOME").filter(|_| name.starts_with("mac_pages-")) {
        for part in ["WebKit", "Caches", "HTTPStorages"] {
            let made = std::path::Path::new(&home).join("Library").join(part);
            let _ = std::fs::remove_dir_all(made.join(&*name));
        }
    }
    println!("\ntest result: {passed} passed; {failed} failed\n");
    std::process::exit(i32::from(failed > 0));
}
