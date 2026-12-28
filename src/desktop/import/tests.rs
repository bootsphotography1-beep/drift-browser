use super::*;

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
    let mut personal = Store::for_profile(None).unwrap();
    let mut work = Store::for_profile(Some([1; 16])).unwrap();
    for s in [&mut personal, &mut work] {
        s.path = temp.path().join(s.path.file_name().unwrap());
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
    work.remove().unwrap();
    assert!(!work.exists());
    assert_eq!(personal.search("SITE").unwrap().len(), 1);
    assert_eq!(personal.search("example").unwrap()[0].title, "Site");
    assert!(personal.search("%").unwrap().is_empty());
}
