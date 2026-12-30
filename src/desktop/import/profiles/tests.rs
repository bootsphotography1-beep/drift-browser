use super::*;

fn fixture() -> tempfile::TempDir {
    // macOS exposes its temporary directory through the /var symlink.
    tempfile::tempdir_in(std::env::temp_dir().canonicalize().unwrap()).unwrap()
}

#[test]
fn unreadable_history_does_not_discard_bookmarks_or_change_the_source() {
    use super::super::{read, Source, Store};
    let temp = fixture();
    let root = temp.path().join("Google/Chrome/User Data/Default");
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join("History"), b"invalid database").unwrap();
    fs::write(
        root.join("Bookmarks"),
        r#"{"roots":{"other":{"children":[{"url":"https://example.org/"}]}}}"#,
    )
    .unwrap();
    let p = scan(temp.path(), temp.path(), false).pop();
    assert!(!p.as_ref().unwrap().history);
    let mut store = Store::for_profile(None).unwrap();
    store.path = temp.path().join("imports.sqlite");
    let report = read(
        Source::Browser {
            index: 0,
            bookmarks: true,
            history: true,
        },
        p,
        None,
        &store,
        None,
    );
    assert_eq!(report.pins.len(), 1);
    assert_eq!(report.history, 0);
    assert_eq!(report.warnings.len(), 1);
    assert!(!store.exists());
    assert_eq!(fs::read(root.join("History")).unwrap(), b"invalid database");
    assert_eq!(fs::read_dir(root).unwrap().count(), 2);
}

#[test]
fn arc_saved_sidebar_excludes_transient_and_archived_tabs() {
    let temp = fixture();
    let root = temp.path().join("Arc");
    fs::create_dir(&root).unwrap();
    let data = serde_json::json!({"sidebar":{"containers":[{"items":[
        "id1", {"data":{"tab":{"savedTitle":"Pinned","savedURL":"https://pin.test/"}}},
        "id2", {"data":{"tab":{"currentURL":"https://ephemeral.test/"}}}
    ]}],"archivedItems":[{"data":{"tab":{"savedURL":"https://old.test/"}}}]}});
    fs::write(root.join("StorableSidebar.json"), data.to_string()).unwrap();
    let p = scan(temp.path(), temp.path(), false).pop().unwrap();
    assert!(p.bookmarks && !p.history);
    let links = p.bookmarks().unwrap();
    assert_eq!(links.len(), 1);
    assert_eq!(links[0].title, "Pinned");
}

#[test]
fn legacy_safari_history_plist() {
    let temp = fixture();
    let root = temp.path().join("Apple Computer/Safari");
    fs::create_dir_all(&root).unwrap();
    plist::to_file_xml(
        root.join("History.plist"),
        &serde_json::json!({
            "WebHistoryDates":[{"":"https://example.org","title":"Old visit"}]
        }),
    )
    .unwrap();
    let p = scan(temp.path(), temp.path(), false).pop().unwrap();
    assert!(!p.bookmarks && p.history);
    assert_eq!(p.history().unwrap()[0].title, "Old visit");
}

#[test]
fn chromium_profiles_on_both_platforms_read_json_and_history() {
    for (mac, folders) in [
        (
            false,
            [
                "Google/Chrome/User Data",
                "BraveSoftware/Brave-Browser/User Data",
                "Microsoft/Edge/User Data",
                "Packages/TheBrowserCompany.Arc_abc/LocalCache/Local/Arc/User Data",
            ],
        ),
        (
            true,
            [
                "Application Support/Google/Chrome",
                "Application Support/BraveSoftware/Brave-Browser",
                "Application Support/Microsoft Edge",
                "Application Support/Arc/User Data",
            ],
        ),
    ] {
        let temp = fixture();
        let base = temp.path();
        for folder in folders {
            let root = base.join(folder).join("Profile 2");
            fs::create_dir_all(&root).unwrap();
            fs::write(root.join("Bookmarks"),r#"{"roots":{"bookmark_bar":{"children":[{"children":[{"name":"Nested","url":"https://example.org"},{"url":"javascript:alert(1)"},{"url":"https://u:p@example.org/"}]}]}}}"#).unwrap();
            Connection::open(root.join("History")).unwrap().execute_batch("
                CREATE TABLE urls(url,title,last_visit_time);
                INSERT INTO urls VALUES('https://visit.test','Visited',2),('file:///etc/local','Local',3);
            ").unwrap();
        }
        let profiles = scan(base, base, mac);
        assert_eq!(profiles.len(), 4);
        for (p, browser) in profiles.iter().zip(["Chrome", "Brave", "Edge", "Arc"]) {
            assert!(p.label.starts_with(browser));
            let links = p.bookmarks().unwrap();
            assert_eq!(links.len(), 1);
            assert_eq!(links[0].title, "Nested");
            let history = p.history().unwrap();
            assert_eq!(history.len(), 1);
            assert_eq!(history[0].url, "https://visit.test/");
            assert!(!serde_json::to_string(p).unwrap().contains("User Data"));
        }
    }
}

#[test]
fn firefox_places_keeps_bookmarks_separate_from_history() {
    let temp = fixture();
    let root = temp
        .path()
        .join("Mozilla/Firefox/Profiles/a.default-release");
    fs::create_dir_all(&root).unwrap();
    Connection::open(root.join("places.sqlite")).unwrap().execute_batch("
      CREATE TABLE moz_places(id,url,title,last_visit_date);
      CREATE TABLE moz_bookmarks(id,fk,type,title);
      INSERT INTO moz_places VALUES(1,'https://pinned.test',NULL,NULL),(2,'https://visit.test','History',42);
      INSERT INTO moz_bookmarks VALUES(3,1,1,'Favorite'),(4,2,2,'Folder');
    ").unwrap();
    let p = scan(temp.path(), temp.path(), false).pop().unwrap();
    let pins = p.bookmarks().unwrap();
    assert_eq!(pins.len(), 1);
    assert_eq!(pins[0].title, "Favorite");
    let history = p.history().unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].title, "History");
}

#[test]
fn sqlite_reads_committed_wal_on_private_copy_and_cleans_up() {
    let temp = fixture();
    let path = temp.path().join("History");
    let db = Connection::open(&path).unwrap();
    db.execute_batch(
        "PRAGMA journal_mode=WAL; PRAGMA wal_autocheckpoint=0;
        CREATE TABLE t(v); INSERT INTO t VALUES(7); BEGIN IMMEDIATE; INSERT INTO t VALUES(8);",
    )
    .unwrap();
    let wal = temp.path().join("History-wal");
    let original = (fs::read(&path).unwrap(), fs::read(&wal).unwrap());
    snapshot(&path, |copy| {
        assert!(copy.path().is_none_or(str::is_empty));
        assert!(copy.execute("DELETE FROM t", []).is_err());
        assert_eq!(
            copy.query_row("SELECT sum(v) FROM t", [], |r| r.get::<_, i32>(0))?,
            7
        );
        Ok(())
    })
    .unwrap();

    assert_eq!(original, (fs::read(path).unwrap(), fs::read(wal).unwrap()));
    db.execute_batch("ROLLBACK").unwrap();
    // A torn commit must not publish even one page of the final transaction.
    let mut torn = original.1.clone();
    torn.pop();
    let mut image = original.0.clone();
    wal::snapshot(&mut image, &torn).unwrap();
    let mut previous = Connection::open_in_memory().unwrap();
    previous
        .deserialize_read_exact("main", &image[..], image.len(), true)
        .unwrap();
    assert_eq!(
        previous
            .query_row("SELECT count(*) FROM t", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        0
    );
    let mut corrupt = original.1.clone();
    corrupt[24] ^= 1;
    assert!(wal::snapshot(&mut image, &corrupt).is_err());
}

#[test]
fn safari_binary_plist_and_history_visits() {
    let temp = fixture();
    let root = temp.path().join("Safari");
    fs::create_dir(&root).unwrap();
    plist::to_file_binary(root.join("Bookmarks.plist"),&serde_json::json!({
        "Children":[{"Children":[{"URLString":"https://example.org","URIDictionary":{"title":"Favorite"}}]}]
    })).unwrap();
    Connection::open(root.join("History.db"))
        .unwrap()
        .execute_batch(
            "
        CREATE TABLE history_items(id,url);
        CREATE TABLE history_visits(history_item,title,visit_time);
        INSERT INTO history_items VALUES (1,'https://visit.test');
        INSERT INTO history_visits VALUES (1,'First',1),(1,'Last',2);
    ",
        )
        .unwrap();
    let p = scan(temp.path(), temp.path(), true).pop().unwrap();
    assert_eq!(p.bookmarks().unwrap()[0].title, "Favorite");
    assert_eq!(p.history().unwrap()[0].title, "Last");
    fs::remove_file(root.join("Bookmarks.plist")).unwrap();
    assert!(p.bookmarks().is_err());
}

#[test]
fn recursive_parsers_enforce_depth_limit() {
    let mut node = serde_json::json!({"url": "https://deep.test/", "name": "Too deep"});
    for _ in 0..=MAX_DEPTH + 5 {
        node = serde_json::json!({"children": [node]});
    }
    let mut links = Vec::new();
    collect(&node, &mut links, 0);
    assert!(links.is_empty());

    let mut arc = serde_json::json!({"data": {"tab": {"savedURL": "https://deep.test/"}}});
    for _ in 0..=MAX_DEPTH + 5 {
        arc = serde_json::json!({"items": [arc]});
    }
    let mut arc_links = Vec::new();
    arc_sidebar(&arc, &mut arc_links, 0);
    assert!(arc_links.is_empty());

    let mut plist_node = plist::Value::Dictionary(plist::Dictionary::from_iter([(
        "URLString",
        plist::Value::String("https://deep.test/".into()),
    )]));
    for _ in 0..=MAX_DEPTH + 5 {
        plist_node = plist::Value::Dictionary(plist::Dictionary::from_iter([(
            "Children",
            plist::Value::Array(vec![plist_node]),
        )]));
    }
    let mut safari_links = Vec::new();
    safari(&plist_node, &mut safari_links, 0);
    assert!(safari_links.is_empty());
}

#[test]
fn copy_bounded_and_snapshot_reject_oversized_or_directory_sources() {
    let temp = fixture();
    let src = temp.path().join("src.bin");

    fs::write(&src, b"abcdef").unwrap();
    assert!(read_bounded(&src, 5).is_err());
    assert!(snapshot(temp.path(), |_| Ok(())).is_err());
}

fn bookmarks(dir: &Path) {
    fs::create_dir_all(dir).unwrap();
    fs::write(
        dir.join("Bookmarks"),
        r#"{"roots":{"bar":{"children":[{"url":"https://saved.test"}]}}}"#,
    )
    .unwrap();
}

#[test]
fn named_chrome_profiles_and_channels() {
    for mac in [true, false] {
        let tmp = fixture();
        let data = tmp.path();
        let base = if mac {
            data.join("Application Support")
        } else {
            data.to_owned()
        };
        let chrome = base.join(if mac {
            "Google/Chrome"
        } else {
            "Google/Chrome/User Data"
        });
        bookmarks(&chrome.join("Default"));
        bookmarks(&chrome.join("Profile 3"));
        fs::write(chrome.join("Local State"), r#"{"profile":{"info_cache":{"Default":{"name":"Work"},"../escape":{"name":"Other"}}}}"#).unwrap();
        fs::write(
            chrome.join("Profile 3/Preferences"),
            r#"{"profile":{"name":"Home"}}"#,
        )
        .unwrap();
        for path in [
            "Google/Chrome Beta",
            if mac {
                "Google/Chrome Canary"
            } else {
                "Google/Chrome SxS"
            },
            "Chromium",
        ] {
            bookmarks(
                &base
                    .join(path)
                    .join(if mac { "Default" } else { "User Data/Default" }),
            );
        }
        let profiles = scan(data, data, mac);
        assert_eq!(profiles.len(), 5);
        assert!(profiles[0].label.ends_with("Work"));
        assert!(profiles[1].label.ends_with("Home"));
        assert!(profiles
            .iter()
            .all(|p| p.bookmarks && p.bookmark_count == 1 && !p.history));
    }
}

#[test]
fn vivaldi_opera_gx_orion_and_dia_layouts() {
    for mac in [true, false] {
        let tmp = fixture();
        let data = tmp.path();
        let roaming = data.join("roaming");
        let base = if mac {
            data.join("Application Support")
        } else {
            data.to_owned()
        };
        for path in ["Vivaldi", "Orion", "Dia"] {
            bookmarks(&base.join(path).join(if mac && path != "Dia" {
                "Default"
            } else {
                "User Data/Default"
            }));
        }
        if mac {
            bookmarks(&base.join("com.operasoftware.Opera"));
            bookmarks(&base.join("com.operasoftware.OperaGX/Default"));
        } else {
            bookmarks(&roaming.join("Opera Software/Opera Stable"));
            bookmarks(&roaming.join("Opera Software/Opera GX Stable/Default"));
        }
        let profiles = scan(data, &roaming, mac);
        assert_eq!(profiles.len(), 5);
        for name in ["Vivaldi", "Opera", "Opera GX", "Orion", "Dia"] {
            assert!(profiles
                .iter()
                .any(|p| p.label.starts_with(&format!("{name} ")) && p.bookmark_count == 1));
        }
    }
}

#[test]
fn zen_ini_names_and_independent_snapshot_capabilities() {
    for mac in [true, false] {
        let tmp = fixture();
        let data = tmp.path();
        let roaming = data.join("roaming");
        let base = if mac {
            data.join("Application Support/zen")
        } else {
            roaming.join("zen")
        };
        let root = base.join("Profiles/random");
        fs::create_dir_all(&root).unwrap();
        fs::write(base.join("profiles.ini"),"[Profile0]\nName=Research\nIsRelative=1\nPath=Profiles/random\n[Profile1]\nName=Escape\nPath=../../outside\n").unwrap();
        let places = root.join("places.sqlite");
        let db = Connection::open(&places).unwrap();
        db.execute_batch(
            "CREATE TABLE moz_places(id,url,title,last_visit_date);
            INSERT INTO moz_places VALUES(1,'https://zen.test','Visit',2);",
        )
        .unwrap();
        let p = scan(data, &roaming, mac).pop().unwrap();
        assert!(p.label.ends_with("Research") && !p.bookmarks && p.history_count == 1);
        db.execute_batch(
            "CREATE TABLE moz_bookmarks(id,fk,type,title);
            INSERT INTO moz_bookmarks VALUES(1,1,1,'Saved');",
        )
        .unwrap();
        drop(db);
        let before = fs::read(&places).unwrap();
        let p = scan(data, &roaming, mac).pop().unwrap();
        assert_eq!((p.bookmark_count, p.history_count), (1, 1));
        assert_eq!(before, fs::read(places).unwrap());
        assert_eq!(fs::read_dir(root).unwrap().count(), 1);
    }
}

#[test]
fn unavailable_safari_never_claims_readable_data() {
    let tmp = fixture();
    fs::create_dir(tmp.path().join("Safari")).unwrap();
    let p = scan(tmp.path(), tmp.path(), true).pop().unwrap();
    assert!(!p.bookmarks && !p.history);
}

#[test]
#[ignore = "explicit read-only local browser inventory"]
fn browser_inventory() {
    println!("{}", serde_json::to_string(&detect()).unwrap());
}

#[cfg(unix)]
#[test]
fn profile_parent_replaced_with_link_is_rejected_on_rescan_and_import() {
    let tmp = fixture();
    let base = tmp.path();
    let chrome = base.join("Application Support/Google/Chrome");
    bookmarks(&chrome.join("Default"));
    let profile = scan(base, base, true).pop().unwrap();
    let moved = base.join("outside");
    fs::rename(&chrome, &moved).unwrap();
    std::os::unix::fs::symlink(moved, chrome).unwrap();
    assert!(profile.bookmarks().is_err());
    assert!(scan(base, base, true).is_empty());
}
