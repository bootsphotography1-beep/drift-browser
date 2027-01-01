use super::*;
#[path = "transfer_tests.rs"]
mod transfer_tests;
use std::{
    fs,
    sync::atomic::{AtomicBool, AtomicUsize},
};
use zeroize::Zeroizing;

const SITE: &str = "https://vault-fixture.example";
const USER: &str = "fixture-user@example.invalid";
const PASS: &str = "synthetic-vault-secret-8b11";
const NEW: &str = "synthetic-vault-replacement-7c45";
const CARD: &str = "4242424242424242";
const NAME: &str = "Floe Fixture Only";

#[derive(Default)]
struct Device {
    allowed: AtomicBool,
    calls: AtomicUsize,
    during: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    item: Mutex<Option<(String, Key)>>,
}

impl Device {
    fn allow(&self, allow: bool) {
        self.allowed.store(allow, Ordering::Relaxed);
    }
    fn check(&self) -> Result<()> {
        self.calls.fetch_add(1, Ordering::Relaxed);
        if self.allowed.load(Ordering::Relaxed) {
            Ok(())
        } else {
            Err(Error::Denied)
        }
    }
}

impl Keystore for Arc<Device> {
    fn discard_unpublished(&self, _: &str) {
        self.item.lock().unwrap().take();
    }
    fn create(&self, name: &str, _: &Gesture) -> Result<Key> {
        self.check()?;
        let key = crypto::new_key()?;
        *self.item.lock().unwrap() = Some((name.into(), key.clone()));
        if let Some(hook) = self.during.lock().unwrap().take() {
            hook();
        }
        Ok(key)
    }
    fn load(&self, name: &str, _: &str, auth: &Gesture) -> Result<Key> {
        self.check()?;
        if let Some(hook) = self.during.lock().unwrap().take() {
            hook();
        }
        auth.check(AUTH_WINDOW)?;
        self.item
            .lock()
            .unwrap()
            .as_ref()
            .filter(|(n, _)| n == name)
            .map(|(_, k)| k.clone())
            .ok_or(Error::Unavailable)
    }
}

struct Fixture {
    dir: tempfile::TempDir,
    device: Arc<Device>,
    vault: Arc<Vault>,
}
fn unconfigured() -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let device = Arc::new(Device::default());
    let vault = Arc::new(Vault {
        scope: None,
        path: dir.path().join("vault-personal.bin"),
        keys: Box::new(device.clone()),
        epoch: AtomicU64::new(0),
        pending: Arc::default(),
    });
    Fixture { dir, device, vault }
}

#[test]
fn interrupted_setup_discards_only_the_unpublished_key() {
    let f = unconfigured();
    f.device.allow(true);
    let owner = f.vault.clone();
    *f.device.during.lock().unwrap() = Some(Box::new(move || owner.lock()));
    assert_eq!(f.vault.gesture().create(), Err(Error::Stale));
    assert!(!f.vault.path.exists() && f.device.item.lock().unwrap().is_none());
}

fn fixture() -> Fixture {
    let Fixture { dir, device, vault } = unconfigured();
    assert_eq!(vault.gesture().create(), Err(Error::Denied));
    assert!(!vault.path.exists());
    device.allow(true);
    vault.gesture().create().unwrap();
    Fixture { dir, device, vault }
}
impl Vault {
    fn gesture(self: &Arc<Self>) -> Gesture {
        self.user_gesture(
            #[cfg(windows)]
            1,
        )
    }
}
impl Gesture {
    fn fill(
        self,
        selection: Selection,
        target: &Target,
        code: Option<Zeroizing<String>>,
        live: impl FnOnce() -> Option<Target>,
        insert: impl FnOnce(Fill<'_>) -> Result<()>,
    ) -> Result<Event> {
        let Preparation::Ready(permit) = self.prepare_fill(selection, target.clone(), code)? else {
            panic!()
        };
        let current = live().ok_or(Error::UnsafeSite)?;
        permit
            .dispatch(&current, |approved, values| {
                assert!(approved == target);
                insert(values)
            })?
            .finish(&current, true)
    }
}
fn site() -> Origin {
    Origin::parse(SITE).unwrap()
}
fn login(password: &str) -> Entry<'_> {
    Entry::Login {
        username: USER,
        password,
    }
}
fn card() -> Entry<'static> {
    Entry::Card {
        name: NAME,
        number: CARD,
        month: 12,
        year: 2042,
    }
}
fn frame() -> Frame<'static> {
    Frame {
        scope: None,
        tab: 7,
        document: 1,
        form: 2,
        visible_secure_main_frame: true,
        committed: SITE,
        sender: SITE,
        actions: &[SITE],
    }
}
fn target() -> Target {
    Target::check(frame()).unwrap()
}

#[test]
fn psl_exact_host_port_idna_and_lookalikes() {
    let a = Origin::parse("https://LOGIN.example.co.uk:443/sign-in").unwrap();
    assert!(a.matches(&Origin::parse("https://login.example.co.uk/elsewhere").unwrap()));
    for other in [
        "https://login.example.co.uk:8443",
        "https://example.co.uk",
        "https://other.example.co.uk",
        "https://login.example.co.uk.phish.test",
    ] {
        assert!(!a.matches(&Origin::parse(other).unwrap()));
    }
    for url in [
        "http://localhost",
        "https:vault-fixture.example",
        "https:///vault-fixture.example",
        "http://127.0.0.1",
        "http://vault-fixture.example",
        "file:///vault",
        "data:,",
        "https://co.uk",
        "https://github.io",
        "https://foo.test.",
        "https://user@evil.test",
        "https://bad..test",
        "https://a.test\\@b.test",
        "https://foo_bar.test",
    ] {
        assert!(Origin::parse(url).is_err());
    }
    let private = Origin::parse("https://one.github.io").unwrap();
    assert!(!private.matches(&Origin::parse("https://two.github.io").unwrap()));
    let idn = Origin::parse("https://bücher.test").unwrap();
    assert!(idn.matches(&Origin::parse("https://xn--bcher-kva.test").unwrap()));
    assert!(idn.warns_about(&a));
    for name in [
        "https://examp1e.co.uk",
        "https://example.co.uk.evil.test",
        "https://exampel.co.uk",
        "https://example.net",
    ] {
        assert!(Origin::parse(name).unwrap().warns_about(&a));
    }
}

#[test]
fn no_iframes_insecure_sites_or_form_overrides() {
    for f in [
        Frame {
            visible_secure_main_frame: false,
            ..frame()
        },
        Frame {
            actions: &[],
            ..frame()
        },
        Frame {
            actions: &[SITE, "https://elsewhere.test"],
            ..frame()
        },
        Frame {
            sender: "https://frame.example",
            ..frame()
        },
        Frame {
            committed: "http://vault-fixture.example",
            ..frame()
        },
    ] {
        assert!(Target::check(f).is_err());
    }
}

#[test]
fn all_actions_reauthenticate_and_lock_invalidates_gestures() {
    let f = fixture();
    let v = &f.vault;
    let id = v.gesture().save(&site(), login(PASS)).unwrap();
    let card_id = v.gesture().save(&site(), card()).unwrap();
    v.gesture().unlock(|_| {}).unwrap();
    f.device.allow(false);
    assert_eq!(v.gesture().unlock(|_| panic!()), Err(Error::Denied));
    assert_eq!(v.gesture().reveal(id, |_| panic!()), Err(Error::Denied));
    assert!(matches!(
        v.gesture().edit(id, &site(), login(NEW)),
        Err(Error::Denied)
    ));
    assert!(matches!(
        v.gesture().save(&site(), card()),
        Err(Error::Denied)
    ));
    assert_eq!(v.gesture().delete(id), Err(Error::Denied));
    for sel in [id, card_id] {
        assert_eq!(
            v.gesture()
                .fill(sel, &target(), None, || Some(target()), |_| panic!()),
            Err(Error::Denied)
        );
    }
    f.device.allow(true);
    let stale = v.gesture();
    v.lock();
    assert_eq!(stale.delete(id), Err(Error::Stale));
    let mut stale = v.gesture();
    stale.started -= GESTURE_WINDOW;
    assert_eq!(stale.delete(id), Err(Error::Stale));
    assert_eq!(
        v.gesture().fill(
            id,
            &target(),
            None,
            || {
                v.lock();
                Some(target())
            },
            |_| panic!()
        ),
        Err(Error::Stale)
    );
    v.gesture()
        .reveal(id, |e| {
            assert!(matches!(e, Entry::Login { password: PASS, .. }))
        })
        .unwrap();
    assert_eq!(v.gesture().delete(id), Ok(Event::Deleted));
    assert_eq!(v.gesture().reveal(id, |_| panic!()), Err(Error::Stale));
}

#[test]
fn fill_rechecks_document_tab_scope_form_and_origin_after_approval() {
    let f = fixture();
    let v = &f.vault;
    let id = v.gesture().save(&site(), login(PASS)).unwrap();
    for frame in [
        Frame {
            document: 2,
            ..frame()
        },
        Frame { form: 1, ..frame() },
        Frame { tab: 2, ..frame() },
        Frame {
            scope: Some([2; 16]),
            ..frame()
        },
    ] {
        assert_eq!(
            v.gesture().fill(
                id,
                &target(),
                None,
                || Target::check(frame).ok(),
                |_| panic!()
            ),
            Err(Error::UnsafeSite)
        );
    }
    let mut wrong = target();
    wrong.origin = Origin::parse("https://vault-fixtur3.example").unwrap();
    assert_eq!(
        v.gesture().suggestions(&wrong, |_| panic!()),
        Ok(Some(Event::Lookalike))
    );
    assert_eq!(
        v.gesture()
            .fill(id, &wrong, None, || Some(wrong.clone()), |_| panic!()),
        Err(Error::UnsafeSite)
    );
    assert_eq!(
        v.gesture().fill(
            id,
            &target(),
            None,
            || Some(target()),
            |entry| {
                assert!(matches!(
                    entry,
                    Fill::Login {
                        username: USER,
                        password: PASS
                    }
                ));
                Ok(())
            }
        ),
        Ok(Event::Filled)
    );
}

#[test]
fn cards_have_only_brand_and_last_four_in_lists_and_need_a_fresh_code() {
    let f = fixture();
    let v = &f.vault;
    let id = v.gesture().save(&site(), card()).unwrap();
    let mut seen = false;
    v.gesture().unlock(|row|{
        assert!(matches!(row.summary,Summary::Card(Mask{brand:Brand::Visa,last_four}) if last_four==*b"4242"));
        seen=true;
    }).unwrap();
    assert!(seen);
    assert!(matches!(
        v.gesture().prepare_fill(id, target(), None),
        Ok(Preparation::RequestCardCode)
    ));
    assert_eq!(
        v.gesture().fill(
            id,
            &target(),
            Some(Zeroizing::new("abc".into())),
            || Some(target()),
            |_| panic!()
        ),
        Err(Error::Invalid)
    );
    let before = fs::read(&v.path).unwrap();
    v.gesture()
        .fill(
            id,
            &target(),
            Some(Zeroizing::new("123".into())),
            || Some(target()),
            |entry| {
                assert!(matches!(
                    entry,
                    Fill::Card {
                        number: CARD,
                        name: NAME,
                        month: 12,
                        year: 2042,
                        cvv: "123"
                    }
                ));
                Ok(())
            },
        )
        .unwrap();
    assert!(before == fs::read(&v.path).unwrap());
    assert!(Entry::Card {
        name: NAME,
        number: "4242424242424243",
        month: 12,
        year: 2042
    }
    .validate()
    .is_err());
}

#[test]
fn missing_key_corruption_and_concurrent_writes_never_reset_the_store() {
    let f = fixture();
    let v = &f.vault;
    let step = v.gesture();
    let (snapshot, db) = step.open("test").unwrap();
    let id = v.gesture().save(&site(), login(PASS)).unwrap();
    assert_eq!(step.publish(Some(snapshot), db), Err(Error::Stale));
    let mut bytes = fs::read(&v.path).unwrap();
    *bytes.last_mut().unwrap() ^= 1;
    fs::write(&v.path, &bytes).unwrap();
    assert_eq!(v.gesture().delete(id), Err(Error::Corrupt));
    assert_eq!(v.gesture().create(), Err(Error::Conflict));
    f.device.item.lock().unwrap().take();
    assert_eq!(v.gesture().unlock(|_| panic!()), Err(Error::Unavailable));
    assert!(fs::read(&v.path).unwrap() == bytes);
}

fn fields(password: &str) -> Fields<'_> {
    Fields {
        username: USER,
        current: Some(password),
        new: None,
        confirm: None,
        edited: true,
    }
}
fn success() -> Evidence<'static> {
    Evidence {
        transaction: 18,
        scope: None,
        tab: 7,
        final_url: SITE,
        status: 200,
        form_visible: false,
        rejected: false,
        session_changed: true,
        confirmed: false,
    }
}
fn ready(v: &Arc<Vault>, fields: Fields<'_>) -> Attempt {
    let a = v.submitted(target(), 18, fields).unwrap();
    v.observe(Evidence {
        confirmed: true,
        ..success()
    });
    assert!(!a.ready());
    a.settle();
    assert!(a.ready());
    a
}
fn offer(v: &Arc<Vault>, fields: Fields<'_>) -> Offer {
    let Review::Offer(o) = v.gesture().review(ready(v, fields)).unwrap() else {
        panic!()
    };
    o
}

#[test]
fn successful_sign_up_login_changed_login_and_password_reset() {
    let f = fixture();
    let v = &f.vault;
    let signup = Fields {
        current: None,
        new: Some(PASS),
        confirm: Some(PASS),
        ..fields(PASS)
    };
    let first = ready(v, signup);
    assert_eq!(first.kind(), Some(FormKind::SignUp));
    let Review::Offer(o) = v.gesture().review(first).unwrap() else {
        panic!()
    };
    assert_eq!(o.prompt(), Prompt::SavePassword);
    assert_eq!(o.origin().as_str(), SITE);
    assert_eq!(v.gesture().accept(o), Ok(Event::Saved));
    assert!(matches!(
        v.gesture().review(ready(v, fields(PASS))),
        Ok(Review::Unchanged)
    ));
    let o = offer(v, fields(NEW));
    assert_eq!(o.prompt(), Prompt::UpdatePassword);
    assert_eq!(v.gesture().accept(o), Ok(Event::Updated));
    let change = Fields {
        username: "",
        new: Some(PASS),
        confirm: Some(PASS),
        ..fields(NEW)
    };
    let a = ready(v, change);
    assert_eq!(a.kind(), Some(FormKind::Change));
    let Review::Offer(o) = v.gesture().review(a).unwrap() else {
        panic!()
    };
    assert!(o.username().is_some_and(|u| *u == USER));
    assert_eq!(o.prompt(), Prompt::UpdatePassword);
    assert_eq!(v.gesture().accept(o), Ok(Event::Updated));
    assert!(matches!(
        v.gesture().review(ready(v, fields(PASS))),
        Ok(Review::Unchanged)
    ));
}

#[test]
fn failed_or_ambiguous_attempts_do_not_offer_or_prompt_for_auth() {
    let f = fixture();
    let v = &f.vault;
    let calls = f.device.calls.load(Ordering::Relaxed);
    for e in [
        Evidence {
            status: 401,
            ..success()
        },
        Evidence {
            rejected: true,
            ..success()
        },
        Evidence {
            transaction: 19,
            ..success()
        },
        Evidence {
            tab: 8,
            ..success()
        },
        Evidence {
            session_changed: false,
            ..success()
        },
        Evidence {
            form_visible: true,
            ..success()
        },
        Evidence {
            status: 302,
            ..success()
        },
        Evidence {
            final_url: "https://callback.test",
            ..success()
        },
        Evidence {
            final_url: "http://vault-fixture.example",
            ..success()
        },
    ] {
        let a = v.submitted(target(), 18, fields(PASS)).unwrap();
        v.observe(e);
        a.settle();
        assert!(!a.ready());
        assert!(matches!(v.gesture().review(a), Err(Error::Stale)));
    }
    let a = v.submitted(target(), 18, fields(PASS)).unwrap();
    v.observe(success());
    v.observe(Evidence {
        rejected: true,
        ..success()
    });
    v.observe(success());
    a.settle();
    assert!(!a.ready());
    for invalid in [
        Fields {
            edited: false,
            ..fields(PASS)
        },
        Fields {
            new: Some(NEW),
            confirm: Some(PASS),
            ..fields(PASS)
        },
        fields(""),
        fields(USER),
    ] {
        assert!(v.submitted(target(), 18, invalid).is_err());
    }
    assert_eq!(calls, f.device.calls.load(Ordering::Relaxed));
}

#[test]
fn stale_denied_and_cross_vault_offers_cannot_overwrite() {
    let f = fixture();
    let v = &f.vault;
    let other = fixture();
    assert_eq!(
        other.vault.gesture().accept(offer(v, fields(PASS))),
        Err(Error::Stale)
    );
    let duplicate = offer(v, fields(NEW));
    let original = v.gesture().save(&site(), login(PASS)).unwrap();
    assert_eq!(v.gesture().accept(duplicate), Err(Error::Conflict));

    let denied = offer(v, fields(NEW));
    f.device.allow(false);
    assert_eq!(v.gesture().accept(denied), Err(Error::Denied));
    assert!(matches!(
        v.gesture().review(ready(v, fields(NEW))),
        Err(Error::Denied)
    ));
    f.device.allow(true);
    let stale = offer(v, fields(NEW));
    v.gesture().edit(original, &site(), login(NEW)).unwrap();
    assert_eq!(v.gesture().accept(stale), Err(Error::Stale));
    let expired = offer(v, fields(PASS));
    v.lock();
    assert!(expired.expired() && expired.username().is_none());
    assert_eq!(v.gesture().accept(expired), Err(Error::Stale));
}

#[test]
fn no_plaintext_in_vault_or_diagnostics() {
    let f = fixture();
    let v = &f.vault;
    let id = v.gesture().save(&site(), login(PASS)).unwrap();
    let id = v.gesture().edit(id, &site(), login(NEW)).unwrap();
    v.gesture().save(&site(), card()).unwrap();
    f.device.allow(false);
    let denied = v.gesture().delete(id).unwrap_err();
    fs::write(
        f.dir.path().join("vault.log"),
        format!("{denied:?} {:?} {:?}", Event::Saved, Prompt::UpdatePassword),
    )
    .unwrap();
    let mut files = 0;
    for entry in fs::read_dir(f.dir.path()).unwrap() {
        let path = entry.unwrap().path();
        let bytes = fs::read(&path).unwrap();
        for marker in [SITE, USER, PASS, NEW, NAME, CARD] {
            let utf16: Vec<_> = marker.encode_utf16().flat_map(u16::to_le_bytes).collect();
            for needle in [marker.as_bytes(), utf16.as_slice()] {
                assert!(
                    !bytes.windows(needle.len()).any(|w| w == needle),
                    "plaintext marker detected"
                );
            }
        }
        files += 1;
        if let Some(dir) = std::env::var_os("FLOE_VAULT_TEST_PROOF") {
            let dest = PathBuf::from(dir).join(path.file_name().unwrap());
            fs::copy(path, dest).unwrap();
        }
    }
    assert_eq!(files, 2);
    println!("vault + diagnostics: 2 files, 6 synthetic markers, UTF-8 and UTF-16LE, 0 matches");
}

#[test]
fn parser_properties_for_arbitrary_bytes_and_canonical_urls() {
    // Repeatable corpus of lengths, binary values and URL delimiters.
    let mut accepted = 0;
    for i in 0..4096_u32 {
        let mut data = Vec::new();
        for j in 0..(i % 97) {
            data.push((i.wrapping_mul(1777) ^ (j.wrapping_mul(107) + i / 13)) as u8);
        }
        if i % 3 != 0 {
            let text = format!("example-password-{i}");
            data = if i % 2 == 0 { login(&text) } else { card() }
                .encode()
                .unwrap()
                .to_vec();
            if i % 3 == 1 {
                let idx = i as usize % data.len();
                data[idx] ^= 1 << (i % 8);
            }
        }
        for card in [false, true] {
            if let Ok(e) = Entry::decode(&data, card) {
                accepted += 1;
                assert!(e.encode().unwrap()[..] == data);
            }
        }
        let raw = String::from_utf8_lossy(&data);
        for s in [
            format!("https://{raw}.example"),
            format!("https://vault.example/{raw}"),
        ] {
            if let Ok(o) = Origin::parse(&s) {
                assert!(o.as_str().starts_with("https://"));
                assert!(Origin::parse(o.as_str()).unwrap().matches(&o));
            }
        }
    }
    assert!(accepted >= 1300);
}

#[test]
fn worker_handoff_and_auth_cancellation_are_bound_to_the_original_gesture() {
    let f = fixture();
    let v = &f.vault;
    let gesture = v.gesture();
    let before = f.device.calls.load(Ordering::Relaxed);
    v.lock();
    let result = std::thread::spawn(move || gesture.unlock(|_| panic!()))
        .join()
        .unwrap();
    assert_eq!(result, Err(Error::Stale));
    assert_eq!(f.device.calls.load(Ordering::Relaxed), before);
    let owner = v.clone();
    *f.device.during.lock().unwrap() = Some(Box::new(move || owner.lock()));
    assert_eq!(v.gesture().unlock(|_| panic!()), Err(Error::Stale));
    let mut stale = v.gesture();
    stale.started -= AUTH_WINDOW;
    let (tx, rx) = std::sync::mpsc::channel();
    tx.send(true).unwrap();
    assert_eq!(stale.wait_for_auth(rx), Err(Error::Stale));
    let path = v.path.clone();
    *f.device.during.lock().unwrap() = Some(Box::new(move || fs::write(path, b"changed").unwrap()));
    assert_eq!(v.gesture().unlock(|_| panic!()), Err(Error::Stale));
}

#[test]
fn ui_dispatch_and_engine_completion_are_distinct_and_revocable() {
    let f = fixture();
    let v = &f.vault;
    let id = v.gesture().save(&site(), login(PASS)).unwrap();
    let prepare = || {
        let gesture = v.gesture();
        let Preparation::Ready(p) =
            std::thread::spawn(move || gesture.prepare_fill(id, target(), None))
                .join()
                .unwrap()
                .unwrap()
        else {
            panic!()
        };
        p
    };
    let old = prepare();
    v.lock();
    assert!(matches!(
        old.dispatch(&target(), |_, _| panic!()),
        Err(Error::Stale)
    ));
    let ack = prepare().dispatch(&target(), |_, _| Ok(())).unwrap();
    assert_eq!(ack.finish(&target(), false), Err(Error::Stale));
    let ack = prepare().dispatch(&target(), |_, _| Ok(())).unwrap();
    v.lock();
    assert_eq!(ack.finish(&target(), true), Err(Error::Stale));
}

#[test]
fn expiry_replacement_and_late_failure_revoke_pending_values() {
    let f = fixture();
    let v = &f.vault;
    let a = ready(v, fields(PASS));
    let b = ready(v, fields(NEW));
    assert!(!a.ready());
    drop(a);
    assert!(b.ready());
    b.shorten(Duration::from_millis(10));
    for _ in 0..100 {
        if v.pending.is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(v.pending.is_empty() && !b.ready());
    let o = offer(v, fields(PASS));
    v.observe(Evidence {
        rejected: true,
        ..success()
    });
    assert!(o.expired() && v.pending.is_empty());
    let o = offer(v, fields(PASS));
    let owner = v.clone();
    *f.device.during.lock().unwrap() = Some(Box::new(move || {
        owner.observe(Evidence {
            status: 401,
            ..success()
        })
    }));
    assert_eq!(v.gesture().accept(o), Err(Error::Stale));
    let o = offer(v, fields(PASS));
    v.lock();
    assert!(v.pending.is_empty() && o.expired());
}

#[test]
fn save_offers_warn_for_similar_sites_and_idns_and_reject_invisible_names() {
    let f = fixture();
    let v = &f.vault;
    v.gesture().save(&site(), login(PASS)).unwrap();
    for name in ["https://vault-fixtur3.example", "https://bücher.test"] {
        let mut dest = target();
        dest.origin = Origin::parse(name).unwrap();
        let a = v.submitted(dest, 18, fields(NEW)).unwrap();
        v.observe(Evidence {
            final_url: name,
            ..success()
        });
        a.settle();
        let Review::Offer(o) = v.gesture().review(a).unwrap() else {
            panic!()
        };
        assert_eq!(o.prompt(), Prompt::SavePassword);
        assert_eq!(o.warning(), Some(Event::Lookalike));
    }
    for invisible in [
        '\u{061c}',
        '\u{200b}',
        '\u{200e}',
        '\u{feff}',
        '\u{2028}',
        '\u{2029}',
        '\u{2060}',
        '\u{2064}',
        '\u{ad}',
        '\u{180e}',
        '\u{3164}',
        '\u{e0001}',
    ] {
        assert!(!data::valid_name(&format!("username{invisible}")));
    }
}

#[test]
fn retired_public_suffix_remains_manageable_without_authorizing_fill() {
    let f = fixture();
    let v = &f.vault;
    let active = v.gesture().save(&site(), login(PASS)).unwrap();
    let step = v.gesture();
    let (bytes, mut store) = step.open("fixture").unwrap();
    // Simulate an authenticated record written before a PSL update.
    let suffix = Origin::stored("https://github.io").unwrap();
    let row = crypto::Record::seal(&store.key, None, &suffix, login(NEW)).unwrap();
    let retired = row.selection();
    store.rows.push(row);
    step.publish(Some(bytes), store).unwrap();
    let mut seen = false;
    v.gesture()
        .unlock(|r| {
            if r.selection == retired {
                assert!(!r.origin.eligible() && !r.origin.matches(&suffix));
                seen = true;
            }
        })
        .unwrap();
    assert!(seen && Origin::parse(suffix.as_str()).is_err());
    assert!(matches!(
        v.gesture().prepare_fill(retired, target(), None),
        Err(Error::UnsafeSite)
    ));
    assert_eq!(v.gesture().delete(retired), Ok(Event::Deleted));
    v.gesture()
        .reveal(active, |e| {
            assert!(matches!(e, Entry::Login { password: PASS, .. }))
        })
        .unwrap();
}

#[test]
fn cancelling_one_window_preserves_another_tabs_mfa_attempt() {
    let f = fixture();
    let v = &f.vault;
    let a = ready(v, fields(PASS));
    let mut other = target();
    other.tab = 8;
    let b = v.submitted(other, 19, fields(NEW)).unwrap();
    let gesture = v.gesture();
    let token = gesture.cancellation();
    *f.device.during.lock().unwrap() = Some(Box::new(move || token.cancel()));
    assert_eq!(gesture.unlock(|_| panic!()), Err(Error::Stale));
    assert!(a.ready());
    v.dismiss_tab(7);
    assert!(!a.ready());
    v.observe(Evidence {
        transaction: 19,
        tab: 8,
        ..success()
    });
    b.settle();
    assert!(b.ready());
    assert!(matches!(v.gesture().review(b), Ok(Review::Offer(_))));
}
