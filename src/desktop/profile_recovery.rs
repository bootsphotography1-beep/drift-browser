use super::{handoff, session, Browser, Url};
use floe::{
    preferences::{self, Preferences},
    profile::{Profile, Recovery},
};
use rfd::{MessageButtons, MessageDialog, MessageDialogResult, MessageLevel};
use std::{io, path::Path, sync::Arc};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) struct PreflightLoss {
    pub(super) session: bool,
    pub(super) pins: bool,
    pub(super) preferences: bool,
}

impl PreflightLoss {
    fn record(files: &[std::path::PathBuf]) -> Self {
        let has = |name: &str| {
            files
                .iter()
                .any(|p| p.file_name().is_some_and(|n| n == name))
        };
        Self {
            session: has("session.json"),
            pins: has("pins.json"),
            preferences: has("preferences.json"),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Decision {
    Retry,
    SetAside,
    Quit,
}

fn unlock_with_prompt(
    root: &Path,
    mut ask: impl FnMut(&Recovery, &Path) -> Decision,
) -> io::Result<(Profile, PreflightLoss)> {
    loop {
        let mut retry = false;
        let mut lost = PreflightLoss::default();
        let result = Profile::unlock_with_recovery(root, |why, folder| {
            let decision = ask(why, folder);
            retry = decision == Decision::Retry;
            if decision == Decision::SetAside {
                if let Recovery::DamagedFiles(files) = why {
                    lost = PreflightLoss::record(files);
                }
                true
            } else {
                false
            }
        });
        if !retry {
            return result.map(|profile| (profile, lost));
        }
        // The declined attempt released its lock. Read the marker, key and
        // stores again so a restored file or unlocked vault takes effect.
    }
}

// Keep WouldBlock visible to the second-launch handoff before showing an
// access-error dialog. Recovery decisions apply only to this unlock attempt.
pub(super) fn unlock(root: &Path) -> io::Result<(Profile, PreflightLoss)> {
    unlock_with_prompt(root, confirm)
}

fn retry_access(description: &str) -> bool {
    let dialog = MessageDialog::new()
        .set_level(MessageLevel::Warning)
        .set_title("floe couldn't open your local profile");
    #[cfg(target_os = "macos")]
    let result = dialog
        .set_description(description)
        .set_buttons(MessageButtons::OkCancelCustom(
            "Retry".into(),
            "Quit".into(),
        ))
        .show();
    #[cfg(windows)]
    let result = dialog
        .set_description(format!(
            "{description}\n\nChoose OK to retry. Cancel quits floe."
        ))
        .set_buttons(MessageButtons::OkCancel)
        .show();
    result == MessageDialogResult::Custom("Retry".into()) || result == MessageDialogResult::Ok
}

#[cfg(target_os = "macos")]
fn recovery_choice(title: &str, detail: &str, reset: bool) -> Decision {
    let action = if reset {
        "Set Aside and Start Fresh"
    } else {
        "Set Aside and Continue"
    };
    let result = MessageDialog::new()
        .set_level(MessageLevel::Warning)
        .set_title(title)
        .set_description(detail)
        .set_buttons(MessageButtons::YesNoCancelCustom(
            "Try Again".into(),
            action.into(),
            "Quit".into(),
        ))
        .show();
    match result {
        MessageDialogResult::Custom(label) if label == "Try Again" => Decision::Retry,
        MessageDialogResult::Custom(label) if label == action => Decision::SetAside,
        _ => Decision::Quit,
    }
}

#[cfg(windows)]
fn recovery_choice(title: &str, detail: &str, reset: bool) -> Decision {
    use windows::{
        core::HSTRING,
        Win32::UI::WindowsAndMessaging::{
            MessageBoxW, IDCONTINUE, IDTRYAGAIN, MB_CANCELTRYCONTINUE, MB_DEFBUTTON2,
            MB_ICONWARNING,
        },
    };
    let action = if reset {
        "Continue sets aside the old profile and starts fresh with a new encryption key."
    } else {
        "Continue sets aside the affected files and opens the rest of your profile."
    };
    let message = HSTRING::from(format!("{detail}\n\n{action} Cancel quits floe."));
    // SAFETY: MessageBoxW is synchronous. Both strings live through the call.
    // Default to Try Again. Closing the dialog or a failed call grants no consent.
    let result = unsafe {
        MessageBoxW(
            None,
            &message,
            &HSTRING::from(title),
            MB_CANCELTRYCONTINUE | MB_DEFBUTTON2 | MB_ICONWARNING,
        )
    };
    match result {
        IDTRYAGAIN => Decision::Retry,
        IDCONTINUE => Decision::SetAside,
        _ => Decision::Quit,
    }
}

fn confirm(reason: &Recovery, backup: &Path) -> Decision {
    let (title, detail) = match reason {
        Recovery::MissingKey | Recovery::DamagedMarker => {
            let title = if matches!(reason, Recovery::MissingKey) {
                "The encryption key for this profile is missing"
            } else {
                "The local profile key file is missing or damaged"
            };
            let detail = concat!(
                "Try Again checks the original profile and system key. ",
                "You need the matching key to open the old data.\n\n",
                "Starting fresh moves all floe profile files aside. ",
                "It leaves website cookies and saved system credentials alone."
            );
            (title, detail.to_owned())
        }
        Recovery::DamagedFiles(files) => {
            let mut names = files
                .iter()
                .take(6)
                .filter_map(|p| p.file_name())
                .map(|n| n.to_string_lossy())
                .collect::<Vec<_>>()
                .join(", ");
            if files.len() > 6 {
                names.push_str(&format!(" and {} more", files.len() - 6));
            }
            let detail = format!(
                "Try Again checks these files in place. You can also set them aside and open the rest of your profile.\n\n{names}"
            );
            ("Some local data could not be opened", detail)
        }
    };
    let message = format!(
        "{detail}\n\nIf you set files aside, floe keeps the originals here. Older files may contain readable data.\n{}",
        backup.display()
    );
    recovery_choice(
        title,
        &message,
        !matches!(reason, Recovery::DamagedFiles(_)),
    )
}

pub(super) fn open(
    root: &Path,
    link: Option<&Url>,
) -> io::Result<Option<(Arc<Profile>, PreflightLoss)>> {
    loop {
        let error = match handoff::claim(root, link).and_then(|opened| {
            opened
                .map(|(p, lost)| Ok((p.activate()?, lost)))
                .transpose()
        }) {
            Ok(opened) => return Ok(opened),
            Err(e) => e,
        };
        let detail = match error.kind() {
            io::ErrorKind::Interrupted => return Err(error),
            io::ErrorKind::WouldBlock => "Another copy of floe has this profile open. Close it before trying again.",
            io::ErrorKind::PermissionDenied => "Check access to the system credential store and profile folder. Unlock your account and allow floe access to its key.",
            _ => "Check free space and access to the profile folder. Keep the original files, any quarantine folder and the matching system key together.",
        };
        if !retry_access(detail) {
            return Err(error);
        }
    }
}

fn load_startup_with(
    root: &Path,
    profile: &Profile,
    preflight: PreflightLoss,
    mut ask: impl FnMut(&Recovery, &Path) -> Decision,
) -> io::Result<(Browser, Preferences)> {
    let prefs_path = root.join(preferences::FILE_NAME);
    loop {
        let (model, mut damaged) = session::inspect(profile, root)?;
        let (prefs, prefs_damaged) = preferences::inspect_with(profile, &prefs_path)?;
        if prefs_damaged {
            damaged.push(prefs_path.clone());
        }
        let mut retry = false;
        let mut moved_prefs = false;
        if !damaged.is_empty() {
            let result = profile.quarantine_damaged(root, &damaged, |why, folder| {
                let decision = ask(why, folder);
                retry = decision == Decision::Retry;
                decision == Decision::SetAside
            });
            if retry {
                profile.clear_preflight();
                continue;
            }
            result?;
            moved_prefs = prefs_damaged;
        }
        let known = model != Browser::first_run() || preflight.session || preflight.pins;
        let prefs = preferences::finish_start_with(
            profile,
            &prefs_path,
            prefs,
            moved_prefs || preflight.preferences,
            known,
        );
        return Ok((model, prefs));
    }
}

pub(super) fn load_startup(
    root: &Path,
    profile: &Profile,
    preflight: PreflightLoss,
) -> io::Result<(Browser, Preferences)> {
    load_startup_with(root, profile, preflight, confirm)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn retry_rechecks_the_original_and_quit_never_moves_it() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let marker = root.join("profile.key-id");
        let session = root.join("session.json");
        fs::write(&marker, b"truncated").unwrap();
        fs::write(&session, b"original").unwrap();
        let mut prompts = 0;
        let result = unlock_with_prompt(root, |why, dest| {
            assert!(matches!(why, Recovery::DamagedMarker));
            assert!(!dest.exists());
            assert_eq!(fs::read(&marker).unwrap(), b"truncated");
            assert_eq!(fs::read(&session).unwrap(), b"original");
            prompts += 1;
            if prompts == 1 {
                Decision::Retry
            } else {
                Decision::Quit
            }
        });
        assert!(matches!(result, Err(e) if e.kind() == io::ErrorKind::Interrupted));
        assert_eq!(prompts, 2);
        assert!(!root.join("quarantine").exists());
        assert_eq!(fs::read(marker).unwrap(), b"truncated");
        assert_eq!(fs::read(session).unwrap(), b"original");
    }

    #[test]
    fn decoded_damage_groups_prompts_and_retries_without_moving() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let profile = super::super::local_profile().unwrap();
        let session_path = root.join("session.json");
        let prefs_path = root.join(preferences::FILE_NAME);
        let pins_path = root.join("pins.json");
        profile.write(&session_path, b"not json").unwrap();
        profile.write(&prefs_path, b"not json").unwrap();
        let bad_session = fs::read(&session_path).unwrap();
        let bad_prefs = fs::read(&prefs_path).unwrap();

        let mut prompts = 0;
        let err = load_startup_with(root, &profile, PreflightLoss::default(), |why, dest| {
            assert!(matches!(why, Recovery::DamagedFiles(files) if files.len() == 2));
            assert!(!dest.exists());
            prompts += 1;
            if prompts == 1 {
                Decision::Retry
            } else {
                Decision::Quit
            }
        })
        .unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::Interrupted);
        assert_eq!(prompts, 2);
        assert!(!root.join("quarantine").exists());
        assert_eq!(fs::read(&session_path).unwrap(), bad_session);
        assert_eq!(fs::read(&prefs_path).unwrap(), bad_prefs);

        // Restoring session.json while only preferences.json stays damaged keeps
        // a known user out of setup after they consent to setting preferences aside.
        let mut model = Browser::first_run();
        model.new_tab("https://example.org/".into());
        profile
            .write(&session_path, &serde_json::to_vec(&model).unwrap())
            .unwrap();
        profile.write(&pins_path, b"[]").unwrap();
        let mut dest = std::path::PathBuf::new();
        let (loaded_model, loaded_prefs) =
            load_startup_with(root, &profile, PreflightLoss::default(), |why, folder| {
                assert!(matches!(why, Recovery::DamagedFiles(files) if files.len() == 1));
                dest = folder.to_owned();
                Decision::SetAside
            })
            .unwrap();
        assert_eq!(loaded_model, model);
        assert!(loaded_prefs.onboarded);
        assert_eq!(
            fs::read(dest.join(preferences::FILE_NAME)).unwrap(),
            bad_prefs
        );
    }
}
