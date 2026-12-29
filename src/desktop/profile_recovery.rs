use floe::profile::{Profile, Recovery};
use rfd::{MessageButtons, MessageDialog, MessageDialogResult, MessageLevel};
use std::{io, path::Path, sync::Arc};

fn choice(title: &str, description: &str, action: &str) -> bool {
    let dialog = MessageDialog::new()
        .set_level(MessageLevel::Warning)
        .set_title(title);
    #[cfg(target_os = "macos")]
    let result = dialog
        .set_description(description)
        .set_buttons(MessageButtons::OkCancelCustom("Quit".into(), action.into()))
        .show();
    #[cfg(windows)]
    let result = dialog
        .set_description(format!(
            "{description}\n\nChoose OK to {action}. Cancel quits floe."
        ))
        .set_buttons(MessageButtons::OkCancel)
        .show();
    result == MessageDialogResult::Custom(action.into()) || result == MessageDialogResult::Ok
}

fn confirm(reason: &Recovery, backup: &Path) -> bool {
    let (title, detail, action) = match reason {
        Recovery::MissingKey | Recovery::DamagedMarker => (
            if matches!(reason, Recovery::MissingKey) {
                "The encryption key for this profile is missing"
            } else {
                "The local profile key file is missing or damaged"
            },
            "Quit to try restoring the original profile and its matching system key. Starting fresh will move the old floe files aside and create a new encryption key. The old data cannot be opened without the original key. Website cookies and saved system credentials are separate.".to_owned(),
            "Start a new profile",
        ),
        Recovery::DamagedFiles(files) => {
            let mut names = files.iter().take(6)
                .filter_map(|p| p.file_name()).map(|n| n.to_string_lossy())
                .collect::<Vec<_>>().join(", ");
            if files.len() > 6 {
                names.push_str(&format!(" and {} more", files.len() - 6));
            }
            ("Some local data could not be opened",
             format!("floe can move these files aside and continue with the remaining data. You can also quit and restore a backup.\n\n{names}"),
             "Set aside and continue")
        }
    };
    choice(title, &format!("{detail}\n\nOriginal files will be kept here. Older files may still contain readable data.\n{}", backup.display()), action)
}

pub(super) fn open(root: &Path) -> io::Result<Arc<Profile>> {
    loop {
        let error = match Profile::unlock_with_recovery(root, confirm).and_then(Profile::activate) {
            Ok(profile) => return Ok(profile),
            Err(e) => e,
        };
        let detail = match error.kind() {
            io::ErrorKind::Interrupted => return Err(error),
            io::ErrorKind::WouldBlock => "Another copy of floe has this profile open. Close it before trying again.",
            io::ErrorKind::PermissionDenied => "Check access to the system credential store and profile folder. Unlock your account and allow floe access to its key.",
            _ => "Check free space and access to the profile folder. Keep the original files, any quarantine folder and the matching system key together.",
        };
        if !choice("floe couldn't open your local profile", detail, "Retry") {
            return Err(error);
        }
    }
}
