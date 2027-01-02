//! Only the main window owns the durable session. No webview handle, cookie,
//! or onboarding answer is serialized with tabs. Saved pins are also stored
//! separately in `pins.json` so they survive close-all and restarts even when
//! session restore is disabled.
use super::{address, preferences, Browser, Url, BLANK, SETTINGS};
use floe::model::{ContainerPins, RemovedFolder, Tab, COLORS};
#[cfg(test)]
use std::fs;
use std::{
    collections::HashSet,
    io,
    path::{Path, PathBuf},
};

fn path() -> Option<PathBuf> {
    preferences::path().map(|p| p.with_file_name("session.json"))
}

// A fresh view cannot replay a one-time callback. Revisit its origin with
// the container's cookies, without persisting the path, parameters or title.
fn durable(url: &mut String, title: &mut String) -> Option<()> {
    if url == BLANK || url == SETTINGS {
        return Some(());
    }
    // An http address stays one. https is tried first again when it opens.
    let parsed = Url::parse(url).ok().filter(address::viewable)?;
    if address::sensitive(&parsed) {
        *url = format!("{}/", parsed.origin().ascii_serialization());
        title.clear();
    } else {
        *url = parsed.into();
    }
    Some(())
}

/// Where a tab is, and where it was pinned.
fn places(tab: &mut Tab) -> impl Iterator<Item = (&mut String, &mut String)> {
    let home = tab.home.as_mut().map(|h| (&mut h.url, &mut h.title));
    std::iter::once((&mut tab.url, &mut tab.title)).chain(home)
}

/// Use the same destination for a closed tab or unloaded pin as on restart.
pub(super) fn retire(tab: &mut Tab) {
    for (url, title) in places(tab) {
        rest(url, title);
    }
}

/// The same for the homes that a deleted folder remembers for Undo.
pub(super) fn retire_folder(removed: &mut RemovedFolder) {
    for home in removed.homes_mut() {
        rest(&mut home.url, &mut home.title);
    }
}

fn rest(url: &mut String, title: &mut String) {
    if durable(url, title).is_none() {
        *url = BLANK.into();
        title.clear();
    }
}

fn prepare(model: &mut Browser) -> Option<()> {
    for tab in model.workspaces.iter_mut().flat_map(|ws| &mut ws.tabs) {
        for (url, title) in places(tab) {
            durable(url, title)?;
        }
    }
    Some(())
}

fn decode(bytes: &[u8]) -> Option<Browser> {
    let mut model: Browser = serde_json::from_slice(bytes).ok()?;
    model.upgrade();
    if !model.valid() {
        return None;
    }
    prepare(&mut model)?;
    model.rest_pins();
    Some(model)
}

fn decode_pins(bytes: &[u8]) -> Option<Vec<ContainerPins>> {
    let mut entries: Vec<ContainerPins> = serde_json::from_slice(bytes).ok()?;
    let mut personal = 0usize;
    let mut profiles = HashSet::new();
    for entry in &mut entries {
        if !COLORS.contains(&entry.color.as_str()) {
            return None;
        }
        match entry.profile {
            None => {
                personal += 1;
                if personal > 1 {
                    return None;
                }
            }
            Some(p) => {
                if !profiles.insert(p) {
                    return None;
                }
            }
        }
        for pin in &mut entry.pins {
            if pin
                .folder
                .is_some_and(|index| pin.saved || index >= entry.folders.len())
            {
                return None;
            }
            durable(&mut pin.url, &mut pin.title)?;
        }
    }
    Some(entries)
}

pub(super) fn write_atomic(path: &Path, data: &[u8]) -> io::Result<()> {
    super::local_profile()?.write(path, data)
}

/// Read one store without modifying disk. `Err(InvalidData)` means the file
/// exists and cannot be authenticated or decoded; other errors mean it may be
/// temporarily unreachable and must be left alone.
fn stored<T>(
    profile: &floe::profile::Profile,
    path: &Path,
    decode: fn(&[u8]) -> Option<T>,
) -> io::Result<Option<T>> {
    match profile.read(path, LIMIT) {
        Ok(bytes) => decode(&bytes)
            .map(Some)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "Corrupt session store")),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// Inspect session and pin stores without moving damaged files. Returns the
/// fallback model to use if any listed files are quarantined.
pub(super) fn inspect_from(
    profile: &floe::profile::Profile,
    session_path: &Path,
    pins_path: &Path,
    restore_session: bool,
) -> io::Result<(Browser, Vec<PathBuf>)> {
    let mut damaged = Vec::new();
    match stored(profile, session_path, decode) {
        Ok(Some(model)) => {
            // A crash after committing the session can leave an older pin
            // backup. Never revive removed pins or deleted containers.
            let model = if restore_session {
                model
            } else {
                Browser::from_saved_pins(&model.saved_pins())
            };
            return Ok((model, damaged));
        }
        Ok(None) => (),
        Err(e) if e.kind() == io::ErrorKind::InvalidData => {
            damaged.push(session_path.to_path_buf());
        }
        Err(e) => return Err(e),
    }
    let saved_pins = match stored(profile, pins_path, decode_pins) {
        Ok(pins) => pins.unwrap_or_default(),
        Err(e) if e.kind() == io::ErrorKind::InvalidData => {
            damaged.push(pins_path.to_path_buf());
            Vec::new()
        }
        Err(e) => return Err(e),
    };
    if !restore_session {
        return Ok((Browser::from_saved_pins(&saved_pins), damaged));
    }
    let mut model = Browser::first_run();
    model.merge_pins(&saved_pins);
    Ok((model, damaged))
}

pub(super) fn inspect(
    profile: &floe::profile::Profile,
    root: &Path,
) -> io::Result<(Browser, Vec<PathBuf>)> {
    inspect_from(
        profile,
        &root.join("session.json"),
        &root.join("pins.json"),
        true,
    )
}

#[cfg(test)]
/// Ask before moving damaged files. The flag tells whether any were moved.
fn load_from(
    session_path: &Path,
    pins_path: &Path,
    restore_session: bool,
    mut confirm: impl FnMut(&floe::profile::Recovery, &Path) -> bool,
) -> io::Result<(Browser, bool)> {
    let profile = super::local_profile()?;
    let (model, damaged) = inspect_from(&profile, session_path, pins_path, restore_session)?;
    if damaged.is_empty() {
        return Ok((model, false));
    }
    let root = session_path
        .parent()
        .ok_or_else(|| io::Error::other("Missing profile directory"))?;
    profile.quarantine_damaged(root, &damaged, &mut confirm)?;
    Ok((model, true))
}

const LIMIT: u64 = 128 * 1024 * 1024;

/// The last write of a file: a hash of what was to be saved, and one of the
/// sealed bytes that came on the disk.
type Saved = Option<([u8; 32], [u8; 32])>;

#[derive(Default)]
pub(super) struct SaveCache {
    session: Saved,
    pins: Saved,
}

/// Nothing for a file that is gone, or is no plain file any more.
fn on_disk(path: &Path) -> Option<[u8; 32]> {
    let bytes = floe::storage::read(path, LIMIT).ok()?;
    Some(digest(&bytes))
}

fn digest(bytes: &[u8]) -> [u8; 32] {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes).into()
}

fn write_if_changed(path: &Path, bytes: &[u8], last: &mut Saved) -> io::Result<bool> {
    let hash = digest(bytes);
    if last.is_some_and(|(was, seen)| was == hash && on_disk(path) == Some(seen)) {
        return Ok(false);
    }
    // A write can fail after it has replaced the file. Then nobody knows what is there.
    *last = None;
    write_atomic(path, bytes)?;
    *last = on_disk(path).map(|seen| (hash, seen));
    Ok(true)
}

fn save_to_cached(
    session_path: &Path,
    pins_path: &Path,
    model: &Browser,
    cache: &mut SaveCache,
) -> io::Result<(bool, bool)> {
    let mut model = model.clone();
    prepare(&mut model).ok_or_else(|| io::Error::other("Invalid session destination"))?;
    let session_wrote = write_if_changed(
        session_path,
        &serde_json::to_vec(&model)?,
        &mut cache.session,
    )?;
    let pins_wrote = write_if_changed(
        pins_path,
        &serde_json::to_vec(&model.saved_pins())?,
        &mut cache.pins,
    )?;
    Ok((session_wrote, pins_wrote))
}

#[cfg(test)]
fn save_to(session_path: &Path, pins_path: &Path, model: &Browser) -> io::Result<()> {
    save_to_cached(session_path, pins_path, model, &mut SaveCache::default()).map(|_| ())
}

pub(super) fn save_cached(model: &Browser, cache: &mut SaveCache) -> io::Result<()> {
    if let Some(path) = path() {
        let pins_path = path.with_file_name("pins.json");
        save_to_cached(&path, &pins_path, model, cache)?;
    }
    Ok(())
}

#[cfg(test)]
struct TestDir(PathBuf);

#[cfg(test)]
impl TestDir {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "floe-session-{name}-{}-{}",
            std::process::id(),
            uuid::Uuid::new_v4()
        ));
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

#[cfg(test)]
impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn legacy_pins_and_duplicate_saved_rows_survive_encrypted_restart() {
    use floe::model::TabHome;
    let dir = TestDir::new("saved-rows");
    let session = dir.0.join("session.json");
    let pins = dir.0.join("pins.json");
    let missing = dir.0.join("missing.json");
    let mut model = Browser::default();
    let url = "https://private.example/article";
    let tile = model.new_tab(url.into());
    model.toggle_pin(tile);
    let row = model.new_tab(url.into());
    model.add_folder(true, Some(row));
    // Serialize the previous schema into the same authenticated stores.
    let mut old = serde_json::to_value(&model).unwrap();
    let mut backup = serde_json::to_value(model.saved_pins()).unwrap();
    for t in old["workspaces"][0]["tabs"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .chain(backup[0]["pins"].as_array_mut().unwrap())
    {
        t.as_object_mut().unwrap().remove("saved");
    }
    write_atomic(&session, &serde_json::to_vec(&old).unwrap()).unwrap();
    write_atomic(&pins, &serde_json::to_vec(&backup).unwrap()).unwrap();
    let load = |path: &Path, restore| {
        load_from(path, &pins, restore, |_, _| panic!("unexpected recovery"))
            .unwrap()
            .0
    };
    for path in [&session, &missing] {
        assert_eq!(load(path, true).saved_pins(), model.saved_pins());
    }
    let mut upgraded = load(&session, true);
    for title in ["Reading", "Later"] {
        let id = upgraded.new_tab(url.into());
        upgraded.tab_mut(id).unwrap().title = title.into();
        upgraded.shelve(id, TabHome::Saved);
    }
    save_to(&session, &pins, &upgraded).unwrap();
    for path in [&session, &pins] {
        assert!(!String::from_utf8_lossy(&fs::read(path).unwrap()).contains(url));
    }
    for (path, restore) in [
        (&session, true),
        (&session, false),
        (&missing, true),
        (&missing, false),
    ] {
        let mut restarted = load(path, restore);
        assert!(!restarted.tab(restarted.current().active).unwrap().pinned);
        assert_eq!(restarted.saved_pins(), upgraded.saved_pins());
        restarted.merge_pins(&upgraded.saved_pins());
        assert_eq!(restarted.saved_pins(), upgraded.saved_pins());
    }
}

#[test]
fn restores_pins_and_stable_profiles_and_rejects_local_paths() {
    let mut model = Browser::first_run();
    let id = model.add_workspace("Studio".into());
    model.switch(id);
    let active = model.current().active;
    model.toggle_pin(active);
    let restored = decode(&serde_json::to_vec(&model).unwrap()).unwrap();
    assert!(restored.tab(active).unwrap().pinned);
    assert_eq!(restored.current().profile, model.current().profile);
    model.tab_mut(active).unwrap().url = "file:///local".into();
    assert!(decode(&serde_json::to_vec(&model).unwrap()).is_none());
}

#[test]
fn pins_survive_close_all_and_restart_even_when_restore_disabled() {
    let dir = TestDir::new("persistent-pins");
    let session_path = dir.0.join("session.json");
    let pins_path = dir.0.join("pins.json");

    let mut model = Browser::first_run();
    let personal_pin = model.new_tab("https://docs.rs/".into());
    model.tab_mut(personal_pin).unwrap().title = "Docs".into();
    model.toggle_pin(personal_pin);
    model.new_tab("https://throwaway.example/".into());

    let work = model.add_workspace("Work".into());
    model.switch(work);
    let work_profile = model.current().profile;
    let work_pin = model.new_tab("https://github.com/".into());
    model.tab_mut(work_pin).unwrap().title = "GitHub".into();
    model.toggle_pin(work_pin);
    model.new_tab("https://temp.example/".into());

    save_to(&session_path, &pins_path, &model).unwrap();

    // A normal restart restores ordinary pages. If a pin was on screen
    // in either container it starts behind New Tab instead.
    let no_prompt = |_: &floe::profile::Recovery, _: &Path| -> bool { panic!("unexpected prompt") };
    assert_eq!(
        load_from(&session_path, &pins_path, true, no_prompt)
            .unwrap()
            .0,
        model
    );
    model.select(personal_pin);
    model.select(work_pin);
    save_to(&session_path, &pins_path, &model).unwrap();
    for restore in [true, false] {
        let back = load_from(&session_path, &pins_path, restore, no_prompt)
            .unwrap()
            .0;
        assert!(back.valid());
        assert_eq!(back.saved_pins(), model.saved_pins());
        assert_eq!(back.workspaces.len(), 2);
        assert_eq!(back.workspaces[0].profile, None);
        assert_eq!(back.workspaces[1].profile, work_profile);
        for ws in &back.workspaces {
            let active = back.tab(ws.active).unwrap();
            assert_eq!(active.url, BLANK);
            assert!(!active.pinned);
            if !restore {
                assert_eq!(ws.tabs.len(), 2);
            }
        }
    }

    // Unpinning removes it from pins.json on next save.
    let mut updated = load_from(&session_path, &pins_path, true, no_prompt)
        .unwrap()
        .0;
    let p_id = personal_pin;
    updated.toggle_pin(p_id);
    write_atomic(&session_path, &serde_json::to_vec(&updated).unwrap()).unwrap();
    assert!(
        !load_from(&session_path, &pins_path, true, no_prompt)
            .unwrap()
            .0
            .tab(p_id)
            .unwrap()
            .pinned
    );
    save_to(&session_path, &pins_path, &updated).unwrap();
    let after_unpin = load_from(&session_path, &pins_path, false, no_prompt)
        .unwrap()
        .0;
    assert!(!after_unpin.workspaces[0].tabs.iter().any(|t| t.pinned));
    assert_eq!(after_unpin.workspaces[1].tabs.len(), 2);
    assert!(after_unpin.workspaces[1].tabs[1].pinned);
}

#[test]
fn folders_and_splits_survive_a_restart_in_their_own_container() {
    use floe::layout::Shape;
    let dir = TestDir::new("folders");
    let session_path = dir.0.join("session.json");
    let pins_path = dir.0.join("pins.json");

    let mut model = Browser::default();
    let work = model.add_workspace("Work".into());
    model.switch(work);
    let a = model.new_tab("https://a.example/".into());
    let b = model.new_tab("https://b.example/".into());
    model.select(a);
    assert!(model.split_tab(b) && model.tile(&[b, a], Shape::Top));
    let pinned = model.add_folder(true, Some(a));
    model.folder_mut(pinned).unwrap().name = "Reading".into();
    model.folder_mut(pinned).unwrap().open = false;
    let loose = model.add_folder(false, None);
    model.new_tab("https://c.example/".into());
    save_to(&session_path, &pins_path, &model).unwrap();

    // Everything is back, also the split that is not on screen.
    let no_prompt = |_: &floe::profile::Recovery, _: &Path| -> bool { panic!("unexpected prompt") };
    let mut back = load_from(&session_path, &pins_path, true, no_prompt)
        .unwrap()
        .0;
    assert_eq!(back, model);
    assert!(back.workspaces[0].folders().is_empty());
    back.select(a);
    assert_eq!(
        (back.panes(), back.current().shape()),
        (&[b, a][..], Shape::Top)
    );

    // Closing every page keeps the pinned folder and its rows after a restart,
    // from the session as well as from the pins alone.
    let mut emptied = model.clone();
    emptied.remove_folder(loose);
    for id in [a, b] {
        emptied.close(id);
    }
    emptied.close_all_unpinned(work);
    save_to(&session_path, &pins_path, &emptied).unwrap();
    for path in [&session_path, &dir.0.join("missing.json")] {
        let next = load_from(path, &pins_path, true, no_prompt).unwrap().0;
        let ws = next.workspaces.iter().find(|w| w.name == "Work").unwrap();
        assert_eq!(ws.tabs.iter().filter(|t| t.folder.is_some()).count(), 2);
        assert_eq!(ws.folders().len(), 1);
        assert_eq!(ws.folders()[0].name, "Reading");
        assert!(ws.folders()[0].pinned && !ws.folders()[0].open);
        assert!(next.workspaces[0].folders().is_empty());
        assert!(next.valid());
    }
}

#[test]
fn tabs_of_a_deleted_folder_are_still_pinned_after_a_restart() {
    let dir = TestDir::new("deleted-folder");
    let session_path = dir.0.join("session.json");
    let pins_path = dir.0.join("pins.json");
    let mut model = Browser::default();
    let pin = model.new_tab("https://a.example/".into());
    model.toggle_pin(pin);
    let folder = model.add_folder(true, None);
    for url in [
        "https://b.example/",
        "https://a.example/",
        "https://c.example/",
    ] {
        let id = model.new_tab(url.into());
        assert!(model.shelve(id, Some(folder)));
    }
    let gone = model.remove_folder(folder).unwrap();
    save_to(&session_path, &pins_path, &model).unwrap();

    let no_prompt = |_: &floe::profile::Recovery, _: &Path| -> bool { panic!("unexpected prompt") };
    let missing = dir.0.join("missing.json");
    // With the session, without it, and with restoring it turned off.
    for (path, restore) in [
        (&session_path, true),
        (&missing, true),
        (&session_path, false),
    ] {
        let next = load_from(path, &pins_path, restore, no_prompt).unwrap().0;
        let ws = next.current();
        let pins: Vec<_> = (ws.tabs.iter().filter(|t| t.pinned))
            .map(|t| (t.url.as_str(), t.saved, t.folder))
            .collect();
        assert_eq!(
            pins,
            [
                ("https://a.example/", false, None),
                ("https://b.example/", true, None),
                ("https://c.example/", true, None),
            ]
        );
        assert!(ws.folders().is_empty() && next.valid());
    }

    // Undone, the folder is back after a restart as well.
    assert!(model.restore_folder(gone));
    save_to(&session_path, &pins_path, &model).unwrap();
    for path in [&session_path, &missing] {
        let next = load_from(path, &pins_path, true, no_prompt).unwrap().0;
        let ws = next.current();
        assert_eq!(ws.folders().len(), 1);
        assert_eq!(ws.tabs.iter().filter(|t| t.folder.is_some()).count(), 3);
    }
}

#[test]
fn undo_of_a_deleted_folder_keeps_no_sign_in_address() {
    let mut model = Browser::default();
    let url = "https://a.example/callback?code=secret&state=x";
    let folder = model.add_folder(true, None);
    for _ in 0..2 {
        let id = model.new_tab(url.into());
        assert!(model.shelve(id, Some(folder)));
    }
    let mut gone = model.remove_folder(folder).unwrap();
    assert_eq!(gone.homes_mut().count(), 1);
    retire_folder(&mut gone);
    assert!(gone
        .homes_mut()
        .all(|home| home.url == "https://a.example/"));
}

#[test]
fn a_removed_pin_does_not_come_back_after_a_restart() {
    let dir = TestDir::new("removed-pins");
    let session_path = dir.0.join("session.json");
    let pins_path = dir.0.join("pins.json");

    let mut model = Browser::default();
    let [grid, saved, tucked, kept] = ["grid", "saved", "tucked", "kept"]
        .map(|name| model.new_tab(format!("https://{name}.example/")));
    model.toggle_pin(grid);
    assert!(model.shelve(saved, floe::model::TabHome::Saved));
    model.add_folder(true, Some(tucked));
    model.toggle_pin(kept);
    save_to(&session_path, &pins_path, &model).unwrap();

    let no_prompt = |_: &floe::profile::Recovery, _: &Path| -> bool { panic!("unexpected prompt") };
    // From the session, and from the pins alone.
    let pins = || {
        [
            (&session_path, true),
            (&session_path, false),
            (&dir.0.join("missing.json"), true),
        ]
        .map(|(path, restore)| {
            let next = load_from(path, &pins_path, restore, no_prompt).unwrap().0;
            assert!(next.valid());
            assert_eq!(next.current().folders().len(), 1);
            let pins = next.current().tabs.iter().filter(|t| t.pinned);
            pins.map(|t| t.url.clone()).collect::<Vec<_>>()
        })
    };
    assert!(pins().iter().all(|found| found.len() == 4));
    let mut undo = None;
    for id in [grid, saved, tucked] {
        undo = model.remove_pin(id);
        assert!(undo.is_some());
    }
    save_to(&session_path, &pins_path, &model).unwrap();
    assert!(pins()
        .iter()
        .all(|found| *found == ["https://kept.example/"]));

    // One that was brought back is there again, in its place.
    let (index, tab) = undo.unwrap();
    model.reopen_at(tab, index);
    save_to(&session_path, &pins_path, &model).unwrap();
    assert!((pins().iter()).all(|f| *f == ["https://tucked.example/", "https://kept.example/"]));
}

#[test]
fn pins_recover_when_session_is_missing_or_corrupt_and_reject_bad_urls() {
    let dir = TestDir::new("corrupt-session");
    let session_path = dir.0.join("session.json");
    let pins_path = dir.0.join("pins.json");

    let mut model = Browser::default();
    let p = model.new_tab("https://example.org/".into());
    model.toggle_pin(p);
    save_to(&session_path, &pins_path, &model).unwrap();

    // Corrupt session.json while pins.json remains intact.
    write_atomic(&session_path, b"not valid json").unwrap();
    let recovered = load_from(&session_path, &pins_path, true, |_, _| true)
        .unwrap()
        .0;
    assert!(recovered.workspaces[0]
        .tabs
        .iter()
        .any(|t| t.pinned && t.url == "https://example.org/"));

    // Missing pins.json still falls back to valid session.json pins when restore disabled.
    fs::remove_file(&pins_path).unwrap();
    save_to(&session_path, &dir.0.join("unused-pins.json"), &model).unwrap();
    let upgraded = load_from(&session_path, &pins_path, false, |_, _| {
        panic!("unexpected prompt")
    })
    .unwrap()
    .0;
    assert_eq!(upgraded.workspaces[0].tabs.len(), 2);
    assert_eq!(upgraded.workspaces[0].tabs[1].url, "https://example.org/");
    assert!(upgraded.workspaces[0].tabs[1].pinned);

    // Reject file:// URLs, unknown colors, and duplicate Personal entries in pins.json.
    let bad_url = serde_json::json!([{
        "name": "Personal", "color": "indigo", "profile": null,
        "pins": [{"title": "Local", "url": "file:///etc/passwd"}]
    }]);
    assert!(decode_pins(&serde_json::to_vec(&bad_url).unwrap()).is_none());

    let bad_color = serde_json::json!([{
        "name": "Personal", "color": "chartreuse", "profile": null, "pins": []
    }]);
    assert!(decode_pins(&serde_json::to_vec(&bad_color).unwrap()).is_none());

    let dup_personal = serde_json::json!([
        {"name": "Personal", "color": "indigo", "profile": null, "pins": []},
        {"name": "Other", "color": "sky", "profile": null, "pins": []}
    ]);
    assert!(decode_pins(&serde_json::to_vec(&dup_personal).unwrap()).is_none());
}

/// The last byte is gone, as after a disk fault or an interrupted copy.
#[cfg(test)]
fn damage(path: &Path) -> Vec<u8> {
    let mut bytes = fs::read(path).unwrap();
    bytes.pop();
    fs::write(path, &bytes).unwrap();
    bytes
}

#[test]
fn a_damaged_session_asks_before_quarantining_and_restores_pins() {
    let dir = TestDir::new("damaged-session");
    let session = dir.0.join("session.json");
    let pins = dir.0.join("pins.json");
    let mut model = Browser::default();
    let p = model.new_tab("https://example.org/".into());
    model.toggle_pin(p);
    save_to(&session, &pins, &model).unwrap();
    let broken = damage(&session);

    // Declining leaves the damaged file untouched with no quarantine folder.
    let err = load_from(&session, &pins, true, |_, _| false).unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::Interrupted);
    assert_eq!(fs::read(&session).unwrap(), broken);
    assert!(!dir.0.join("quarantine").exists());

    // Confirming moves the exact bytes into quarantine/<UUID>/session.json.
    let mut dest = PathBuf::new();
    let (back, lost) = load_from(&session, &pins, true, |_, folder| {
        dest = folder.to_owned();
        true
    })
    .unwrap();
    assert!(lost);
    assert_eq!(back.saved_pins(), model.saved_pins());
    assert_eq!(fs::read(dest.join("session.json")).unwrap(), broken);

    // The new session can be saved, and the next start is an ordinary one.
    save_to(&session, &pins, &back).unwrap();
    assert_eq!(
        load_from(&session, &pins, true, |_, _| panic!("unexpected prompt")).unwrap(),
        (back, false)
    );
}

#[test]
fn a_damaged_pin_backup_stops_neither_startup_nor_saving() {
    let dir = TestDir::new("damaged-pins");
    let session = dir.0.join("session.json");
    let pins = dir.0.join("pins.json");
    save_to(&session, &pins, &Browser::first_run()).unwrap();
    damage(&pins);
    // The session has the pins, so the backup is only needed for saving.
    let (model, _) = load_from(&session, &pins, true, |_, _| panic!("unexpected prompt")).unwrap();
    save_to(&session, &pins, &model).unwrap();

    damage(&session);
    damage(&pins);
    let (model, lost) = load_from(
        &session,
        &pins,
        true,
        |why, _| matches!(why, floe::profile::Recovery::DamagedFiles(files) if files.len() == 2),
    )
    .unwrap();
    assert!(lost);
    assert_eq!(model, Browser::first_run());
    save_to(&session, &pins, &model).unwrap();
    assert_eq!(
        load_from(&session, &pins, true, |_, _| panic!("unexpected prompt")).unwrap(),
        (model, false)
    );
}

#[test]
fn a_session_that_cannot_be_reached_is_not_called_damaged() {
    let dir = TestDir::new("unreachable");
    let session = dir.0.join("session.json");
    fs::create_dir(&session).unwrap();
    assert!(load_from(&session, &dir.0.join("pins.json"), true, |_, _| true).is_err());
    assert!(session.is_dir() && !dir.0.join("quarantine").exists());
}

#[test]
fn palettes_cover_every_persisted_theme_and_both_appearances() {
    let css = include_str!("tokens.css");
    let inks: serde_json::Value = serde_json::from_str(include_str!("tokens.json")).unwrap();
    assert_eq!(inks.as_object().unwrap().len(), 6);
    for (id, ink) in inks.as_object().unwrap() {
        let _: preferences::Theme = serde_json::from_value(serde_json::json!(id)).unwrap();
        let rule = css
            .lines()
            .find(|line| line.starts_with(&format!(":root[data-theme=\"{id}\"]")))
            .unwrap();
        for (name, light) in ink["light"].as_object().unwrap() {
            let dark = &ink["dark"][name];
            let name = name.chars().fold(String::new(), |mut key, c| {
                if c.is_ascii_uppercase() {
                    key.push('-');
                }
                key.push(c.to_ascii_lowercase());
                key
            });
            assert!(rule.contains(&format!(
                "--{name}:light-dark({},{})",
                light.as_str().unwrap(),
                dark.as_str().unwrap()
            )));
        }
    }
}

#[test]
fn saved_credentials_are_not_replayed_or_written_to_pins() {
    let dir = tempfile::tempdir().unwrap();
    let session = dir.path().join("session.json");
    let pins = dir.path().join("pins.json");
    let mut model = Browser::default();
    let id = model.new_tab("https://school.example/callback?code=private-fixture".into());
    model.tab_mut(id).unwrap().title = "private-fixture".into();
    model.toggle_pin(id);
    let old = model.new_tab("http://site.test/".into());
    let restored = decode(&serde_json::to_vec(&model).unwrap()).unwrap();
    assert_eq!(restored.tab(id).unwrap().url, "https://school.example/");
    assert!(restored.tab(id).unwrap().title.is_empty());
    assert_eq!(restored.tab(old).unwrap().url, "http://site.test/");
    save_to(&session, &pins, &model).unwrap();
    for file in [session, pins] {
        let data = super::local_profile()
            .unwrap()
            .read(&file, 1024 * 1024)
            .unwrap();
        assert!(!String::from_utf8_lossy(&data).contains("private-fixture"));
    }
    assert!(model.tab(id).unwrap().url.contains("private-fixture"));
}

#[test]
fn unchanged_session_and_pins_are_not_rewritten() {
    let dir = TestDir::new("save-cache");
    let session = dir.0.join("session.json");
    let pins = dir.0.join("pins.json");
    let mut cache = SaveCache::default();
    let mut model = Browser::first_run();
    assert_eq!(
        save_to_cached(&session, &pins, &model, &mut cache).unwrap(),
        (true, true)
    );
    assert_eq!(
        save_to_cached(&session, &pins, &model, &mut cache).unwrap(),
        (false, false)
    );
    let tab = model.new_tab("https://example.org/".into());
    assert_eq!(
        save_to_cached(&session, &pins, &model, &mut cache).unwrap(),
        (true, false)
    );
    model.toggle_pin(tab);
    assert_eq!(
        save_to_cached(&session, &pins, &model, &mut cache).unwrap(),
        (true, true)
    );
    // A failed write must not advance the cached digest.
    let bad_pins = dir.0.join("pins-dir");
    fs::create_dir(&bad_pins).unwrap();
    model.toggle_pin(tab);
    assert!(save_to_cached(&session, &bad_pins, &model, &mut cache).is_err());
    assert_eq!(
        save_to_cached(&session, &pins, &model, &mut cache).unwrap(),
        (false, true)
    );
    // A file that somebody removed or changed is written again.
    fs::remove_file(&pins).unwrap();
    assert_eq!(
        save_to_cached(&session, &pins, &model, &mut cache).unwrap(),
        (false, true)
    );
    fs::write(&session, b"something else").unwrap();
    assert_eq!(
        save_to_cached(&session, &pins, &model, &mut cache).unwrap(),
        (true, false)
    );
    // Also when it looks the same from outside, as after a restored backup.
    let (when, mut bytes) = (
        fs::metadata(&pins).unwrap().modified().unwrap(),
        fs::read(&pins).unwrap(),
    );
    *bytes.last_mut().unwrap() ^= 1;
    fs::write(&pins, &bytes).unwrap();
    (fs::File::options().write(true).open(&pins).unwrap())
        .set_modified(when)
        .unwrap();
    assert_eq!(
        save_to_cached(&session, &pins, &model, &mut cache).unwrap(),
        (false, true)
    );
}

#[test]
fn after_a_failed_write_the_same_bytes_are_written_again() {
    let dir = TestDir::new("save-failed");
    let (path, blocked) = (dir.0.join("session.json"), dir.0.join("blocked"));
    fs::create_dir(&blocked).unwrap();
    let mut last = None;
    assert!(write_if_changed(&path, b"first", &mut last).unwrap());
    assert!(!write_if_changed(&path, b"first", &mut last).unwrap());
    assert!(write_if_changed(&blocked, b"second", &mut last).is_err());
    assert!(write_if_changed(&path, b"first", &mut last).unwrap());
}

#[test]
fn unloaded_pins_and_reopened_tabs_return_to_the_same_profile_without_reusing_codes() {
    let mut model = Browser::default();
    let ws = model.add_workspace("Work".into());
    model.switch(ws);
    let profile = model.current().profile.unwrap();
    let id = model.new_tab("https://school.example:8443/return/private#access_token=secret".into());
    model.toggle_pin(id);
    model.close(id);
    retire(model.tab_mut(id).unwrap());
    let root = "https://school.example:8443/";
    assert_eq!(model.tab(id).unwrap().url, root);
    let pins = decode_pins(&serde_json::to_vec(&model.saved_pins()).unwrap()).unwrap();
    assert!(pins
        .iter()
        .any(|p| p.profile == Some(profile) && p.pins[0].url == root));
    let id = model.new_tab("https://school.example:8443/callback?code=once".into());
    let mut closed = model.tab(id).unwrap().clone();
    model.close(id);
    retire(&mut closed);
    let reopened = model.reopen(closed);
    assert_eq!(model.tab(reopened).unwrap().url, root);
    assert_eq!(model.current().profile, Some(profile));
}

#[test]
fn a_pin_comes_home_after_any_restart() {
    const HOME: &str = "https://home.example/board";
    let dir = TestDir::new("pin-home");
    let session = dir.0.join("session.json");
    let pins = dir.0.join("pins.json");
    let missing = dir.0.join("missing.json");
    let mut model = Browser::default();
    let pin = model.new_tab(HOME.into());
    model.tab_mut(pin).unwrap().title = "Board".into();
    model.toggle_pin(pin);
    // It goes to a page that fails, opens a tab beside it, and floe quits.
    let tab = model.tab_mut(pin).unwrap();
    tab.url = "https://home.example/500".into();
    tab.title = "Server error".into();
    model.new_tab("https://linked.example/".into());
    save_to(&session, &pins, &model).unwrap();
    for (path, restore) in [
        (&session, true),
        (&session, false),
        (&missing, true),
        (&missing, false),
    ] {
        let mut back = load_from(path, &pins, restore, |_, _| panic!("unexpected recovery"))
            .unwrap()
            .0;
        assert!(back.valid());
        let tab = back.workspaces[0].tabs.iter().find(|t| t.pinned).unwrap();
        // Only a whole session knows where the page was.
        let open = path == &session && restore;
        assert_eq!(tab.url == HOME, !open, "{path:?} {restore}");
        let id = tab.id;
        assert_eq!(back.saved_pins(), model.saved_pins());
        back.close(id);
        retire(back.tab_mut(id).unwrap());
        let tab = back.tab(id).unwrap();
        assert_eq!((tab.url.as_str(), tab.title.as_str()), (HOME, "Board"));
    }
}

#[test]
fn the_home_of_a_pin_keeps_no_credentials_and_no_local_paths() {
    let mut model = Browser::default();
    let id = model.new_tab("https://school.example/callback?code=private-fixture".into());
    model.tab_mut(id).unwrap().title = "private-fixture".into();
    model.toggle_pin(id);
    model.tab_mut(id).unwrap().url = "https://school.example/desk".into();
    model.tab_mut(id).unwrap().title = "Desk".into();
    let dir = TestDir::new("home-credentials");
    let files = [dir.0.join("session.json"), dir.0.join("pins.json")];
    save_to(&files[0], &files[1], &model).unwrap();
    for file in &files {
        let data = super::local_profile()
            .unwrap()
            .read(file, 1024 * 1024)
            .unwrap();
        assert!(!String::from_utf8_lossy(&data).contains("private-fixture"));
    }
    model.close(id);
    retire(model.tab_mut(id).unwrap());
    assert!(!serde_json::to_string(&model)
        .unwrap()
        .contains("private-fixture"));
    assert_eq!(model.tab(id).unwrap().url, "https://school.example/");

    let mut bad = serde_json::to_value(&model).unwrap();
    bad["workspaces"][0]["tabs"][1]["home"]["url"] = "file:///etc/passwd".into();
    assert!(decode(&serde_json::to_vec(&bad).unwrap()).is_none());
}
