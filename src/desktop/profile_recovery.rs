use floe::profile::{Profile, Recovery};
use rfd::{MessageButtons, MessageDialog, MessageDialogResult, MessageLevel};
use std::{io, path::Path, sync::Arc};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Decision {
    Retry,
    SetAside,
    Quit,
}

fn unlock_with_prompt(
    root: &Path,
    mut ask: impl FnMut(&Recovery, &Path) -> Decision,
) -> io::Result<Profile> {
    loop {
        let mut retry = false;
        let result = Profile::unlock_with_recovery(root, |why, folder| {
            let decision = ask(why, folder);
            retry = decision == Decision::Retry;
            decision == Decision::SetAside
        });
        if !retry {
            return result;
        }
        // The declined attempt released its lock. Read the marker, key and
        // stores again so a restored file or unlocked vault takes effect.
    }
}

// Keep WouldBlock visible to the second-launch handoff before showing an
// access-error dialog. Recovery decisions apply only to this unlock attempt.
pub(super) fn unlock(root: &Path) -> io::Result<Profile> {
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

pub(super) fn open(root: &Path) -> io::Result<Arc<Profile>> {
    loop {
        let error = match unlock(root).and_then(Profile::activate) {
            Ok(profile) => return Ok(profile),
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
}
