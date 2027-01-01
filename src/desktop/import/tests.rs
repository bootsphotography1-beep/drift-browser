use super::*;
use std::fs;

#[test]
fn merge_pins_once_in_original_container_without_changing_focus() {
    let mut model = Browser::default();
    let other = model.add_workspace("Work".into());
    let before = model.current().clone();
    let links = || {
        vec![
            Link::new("https://EXAMPLE.org", "Example").unwrap(),
            Link::new("https://example.org/", "Again").unwrap(),
        ]
    };
    assert_eq!(merge(&mut model, other, links()), 1);
    assert_eq!(merge(&mut model, other, links()), 0);
    assert_eq!(*model.current(), before);
    // A page that was opened from a bookmark is no reason to add that twice.
    let away = model.workspaces[1].tabs.last_mut().unwrap();
    away.url = "https://example.org/else".into();
    assert_eq!(merge(&mut model, other, links()), 0);
    model.switch(other);
    assert_eq!(model.current().folders().len(), 1);
    assert!(!model.current().folders()[0].open);
    assert_eq!(model.saved_pins()[0].pins.len(), 1);
    assert!(model.valid());
}

#[test]
fn html_fallback_handles_entities_without_executing_markup() {
    let file = tempfile::NamedTempFile::new().unwrap();
    fs::write(file.path(),r#"<DL><DT><A HREF="https://example.org/?a=1&amp;b=2">A &amp; B</A><A href="javascript:alert(1)">Bad</A></DL>"#).unwrap();
    let links = html(file.path()).unwrap();
    assert_eq!(links.len(), 1);
    assert_eq!(links[0].title, "A & B");
    assert_eq!(links[0].url, "https://example.org/?a=1&b=2");
}

#[test]
fn history_is_durable_searchable_and_deduplicated_by_container() {
    let temp = tempfile::tempdir().unwrap();
    // Canonicalize so macOS /var -> /private/var does not trigger SQLITE_OPEN_NOFOLLOW.
    let root = temp.path().canonicalize().unwrap();
    let mut personal = Store::for_profile(None).unwrap();
    let mut work = Store::for_profile(Some([1; 16])).unwrap();
    for s in [&mut personal, &mut work] {
        s.path = root.join(s.path.file_name().unwrap());
    }
    let links = || {
        vec![
            Link::new("https://example.org", "Site").unwrap(),
            Link::new("https://example.org/", "Same").unwrap(),
        ]
    };
    assert_eq!(personal.save_history(links()).unwrap(), 1);
    assert_eq!(personal.save_history(links()).unwrap(), 0);
    assert!(!work.exists());
    assert_eq!(work.save_history(links()).unwrap(), 1);
    work.remove(None).unwrap();
    assert!(!work.exists());
    assert_eq!(personal.search("SITE", || false).unwrap().len(), 1);
    assert_eq!(
        personal.search("example", || false).unwrap()[0].title,
        "Site"
    );
    assert!(personal.search("%", || false).unwrap().is_empty());
}

#[test]
fn cancelled_full_scan_stops_and_next_search_can_run() {
    let temp = tempfile::tempdir().unwrap();
    let mut store = Store::for_profile(None).unwrap();
    store.path = temp.path().canonicalize().unwrap().join("search.sqlite");
    let pages = (0..500)
        .map(|i| Link::new(&format!("https://example.test/{i}"), "Page").unwrap())
        .collect();
    store.save_history(pages).unwrap();
    let error = store.search("missing", || true).unwrap_err();
    assert_eq!(
        error
            .downcast_ref::<rusqlite::Error>()
            .unwrap()
            .sqlite_error_code(),
        Some(rusqlite::ErrorCode::OperationInterrupted)
    );
    assert_eq!(store.search("page", || false).unwrap().len(), 8);
}

#[test]
fn bounded_reader_rejects_oversized_and_non_regular_files() {
    let temp = tempfile::tempdir().unwrap();
    let file = temp.path().join("data.txt");
    fs::write(&file, b"123456").unwrap();
    assert_eq!(read_bounded(&file, 6).unwrap(), b"123456");
    assert!(read_bounded(&file, 5).is_err());
    assert!(read_bounded(temp.path(), 1024).is_err());
}

#[test]
fn store_remove_cleans_sidecars_and_search_bounds_query() {
    let temp = tempfile::tempdir().unwrap();
    let mut store = Store::for_profile(None).unwrap();
    store.path = temp
        .path()
        .canonicalize()
        .unwrap()
        .join("imports-test.sqlite");
    store
        .save_history(vec![Link::new("https://example.org/", "Example").unwrap()])
        .unwrap();
    let long_query = "a".repeat(MAX_URL_BYTES + 1);
    assert!(store.search(&long_query, || false).unwrap().is_empty());
    for suffix in ["-wal", "-shm", "-journal"] {
        let mut p = store.path.as_os_str().to_owned();
        p.push(suffix);
        fs::write(p, b"sidecar").unwrap();
    }
    store.remove(None).unwrap();
    assert!(!store.exists());
    for suffix in ["-wal", "-shm", "-journal"] {
        let mut p = store.path.as_os_str().to_owned();
        p.push(suffix);
        assert!(!std::path::PathBuf::from(p).exists());
    }
}

#[test]
fn clearing_imported_history_leaves_saved_logins_alone() {
    let temp = tempfile::tempdir().unwrap();
    let mut store = Store::for_profile(None).unwrap();
    store.path = temp.path().canonicalize().unwrap().join("clear.sqlite");
    let links = || vec![Link::new("https://example.org/", "Example").unwrap()];
    store.save_history(links()).unwrap();
    store.never_save("https://bank.test").unwrap();
    let logins_path = floe::profile::database::logins(&store.path);
    let logins_before = fs::read(&logins_path).unwrap();
    assert_eq!(store.search("example", || false).unwrap().len(), 1);
    store.forget_history().unwrap();
    assert!(!store.path.exists());
    assert!(store.search("example", || false).unwrap().is_empty());
    assert!(store.blocked("https://bank.test").unwrap());
    assert_eq!(fs::read(&logins_path).unwrap(), logins_before);
    store.forget_history().unwrap(); // nothing left is fine too
    assert_eq!(store.save_history(links()).unwrap(), 1);
}

#[test]
fn open_regular_file_rejects_symlink_when_supported() {
    let temp = tempfile::tempdir().unwrap();
    let target = temp.path().join("target.txt");
    let link = temp.path().join("link.txt");
    fs::write(&target, b"hello").unwrap();
    #[cfg(unix)]
    let created = std::os::unix::fs::symlink(&target, &link).is_ok();
    #[cfg(windows)]
    let created = std::os::windows::fs::symlink_file(&target, &link).is_ok();
    #[cfg(not(any(unix, windows)))]
    let created = false;
    if created {
        assert!(open_regular_file(&link, 1024).is_err());
        assert!(read_bounded(&link, 1024).is_err());
    }
}

#[test]
fn imported_destinations_exclude_auth_returns_and_keep_http() {
    assert!(Link::new("https://example.test/#access_token=fixture", "auth").is_none());
    assert_eq!(
        Link::new("http://example.test/", "example").unwrap().url,
        "http://example.test/"
    );
}
