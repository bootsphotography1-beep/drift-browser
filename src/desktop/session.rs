//! Only the main window owns the durable session. No webview handle, cookie,
//! or onboarding answer is serialized with tabs.
use super::{address, preferences, Browser, Url, BLANK, SETTINGS};
use std::{fs, io, path::PathBuf};

fn path() -> Option<PathBuf> {
    preferences::path().map(|p| p.with_file_name("session.json"))
}

fn decode(bytes: &[u8]) -> Option<Browser> {
    let model: Browser = serde_json::from_slice(bytes).ok()?;
    if !model.valid()
        || model.workspaces.iter().flat_map(|w| &w.tabs).any(|tab| {
            tab.url != BLANK
                && tab.url != SETTINGS
                && !Url::parse(&tab.url).is_ok_and(|url| address::permitted(&url))
        })
    {
        return None;
    }
    Some(model)
}

pub fn load() -> io::Result<Browser> {
    let Some(path) = path() else {
        return Ok(Browser::first_run());
    };
    match fs::read(&path) {
        Ok(bytes) => {
            if let Some(model) = decode(&bytes) {
                return Ok(model);
            }
            fs::rename(
                &path,
                path.with_extension(format!("invalid-{}", uuid::Uuid::new_v4())),
            )?;
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => (),
        Err(e) => return Err(e),
    }
    Ok(Browser::first_run())
}

pub fn save(model: &Browser) -> io::Result<()> {
    if let Some(path) = path() {
        let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&tmp, serde_json::to_vec(model)?)?;
        fs::rename(tmp, path)?;
    }
    Ok(())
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
