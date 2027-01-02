//! The exchange on macOS. The new app is unpacked beside the profile and has to
//! come from the same developer as this one and be notarized by Apple. Then two
//! names are swapped in one step, so there is a whole floe at every moment.
//!
//! The tools of the system answer, by their full paths: `codesign` and `ditto`
//! come with every Mac.
use floe::update::{Offer, Reason, Result, Version};
use std::{
    ffi::{CString, OsStr},
    fs,
    os::unix::{ffi::OsStrExt, fs::MetadataExt},
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
};

const ID: &str = "org.floe.browser";

/// An app that can be replaced, and who signed it.
pub struct Place {
    app: PathBuf,
    team: String,
}

/// A new version that was checked and only has to be put in place.
pub struct Staged {
    place: Place,
    new: PathBuf,
    pub(super) offer: Offer,
    code: String,
}

pub fn confirm(offer: &Offer) -> bool {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSAlert, NSAlertSecondButtonReturn};
    use objc2_foundation::NSString;
    let Some(main) = MainThreadMarker::new() else {
        return false;
    };
    let alert = NSAlert::new(main);
    alert.setMessageText(&NSString::from_str(&format!(
        "Install floe {}?",
        offer.version
    )));
    alert.setInformativeText(&NSString::from_str("Download this verified release and install it when floe closes, including on ordinary quit."));
    alert.addButtonWithTitle(&NSString::from_str("Cancel"));
    alert.addButtonWithTitle(&NSString::from_str("Download and Install"));
    alert.runModal() == NSAlertSecondButtonReturn
}

fn tool(path: &str, arguments: &[&OsStr]) -> std::io::Result<Output> {
    Command::new(path)
        .args(arguments)
        .env_clear()
        .stdin(Stdio::null())
        .output()
}

fn bundle() -> Option<PathBuf> {
    let own = std::env::current_exe().ok()?.canonicalize().ok()?;
    let app = own.ancestors().nth(3)?;
    let whole = app.extension() == Some(OsStr::new("app"))
        && own == app.join("Contents/MacOS").join(own.file_name()?);
    whole.then(|| app.to_owned())
}

/// Whether this copy can be replaced from within: an app that somebody put into a
/// folder of theirs, with a signature that the next version can be held against.
pub fn place(folder: &Path) -> Result<Place> {
    let app = bundle().ok_or(Reason::Place)?;
    // macOS runs an app that was never moved out of Downloads from a hidden copy.
    if app
        .components()
        .any(|c| c.as_os_str() == "AppTranslocation")
    {
        return Err(Reason::Place);
    }
    let parent = app.parent().ok_or(Reason::Place)?;
    let path = CString::new(parent.as_os_str().as_bytes()).map_err(|_| Reason::Place)?;
    // The path is a C string that outlives the call.
    if unsafe { libc::access(path.as_ptr(), libc::W_OK) } != 0 {
        return Err(Reason::Place);
    }
    // Names can only be swapped on one volume.
    let volume = |path: &Path| {
        fs::metadata(path)
            .map(|m| m.dev())
            .map_err(|_| Reason::Place)
    };
    if volume(&app)? != volume(folder)? {
        return Err(Reason::Place);
    }
    let team = developer(&app).ok_or(Reason::Place)?;
    // What the signature says only counts if it holds.
    signed(&app, &team).map_err(|_| Reason::Place)?;
    Ok(Place { app, team })
}

/// The team that the signature of an app names. It proves nothing until `signed`.
fn developer(app: &Path) -> Option<String> {
    let about = tool(
        "/usr/bin/codesign",
        &["-d".as_ref(), "--verbose=2".as_ref(), app.as_os_str()],
    );
    team(&String::from_utf8_lossy(&about.ok()?.stderr))
}

/// Ten capital letters and digits, which is all that goes into a requirement.
fn team(about: &str) -> Option<String> {
    let mut named = about
        .lines()
        .filter_map(|l| l.strip_prefix("TeamIdentifier="));
    let team = named.next()?.trim();
    let sound = team.len() == 10
        && (team.bytes()).all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
        && named.next().is_none();
    sound.then(|| team.to_owned())
}

/// Signed for floe with a Developer ID of this team, in a chain that ends at Apple.
fn requirement(team: &str) -> String {
    format!(
        "=anchor apple generic and identifier \"{ID}\" \
         and certificate 1[field.1.2.840.113635.100.6.2.6] exists \
         and certificate leaf[field.1.2.840.113635.100.6.1.13] exists \
         and certificate leaf[subject.OU] = \"{team}\""
    )
}

fn signed(app: &Path, team: &str) -> Result<()> {
    let holds = tool(
        "/usr/bin/codesign",
        &[
            "--verify".as_ref(),
            "--deep".as_ref(),
            "--strict".as_ref(),
            "--all-architectures".as_ref(),
            "--test-requirement".as_ref(),
            requirement(team).as_ref(),
            app.as_os_str(),
        ],
    );
    match holds {
        Ok(out) if out.status.success() => Ok(()),
        _ => Err(Reason::Publisher),
    }
}

fn notarized(app: &Path) -> Result<()> {
    let holds = tool(
        "/usr/bin/codesign",
        &[
            "--verify".as_ref(),
            "--strict".as_ref(),
            "--check-notarization".as_ref(),
            "--test-requirement".as_ref(),
            "=notarized".as_ref(),
            app.as_os_str(),
        ],
    );
    match holds {
        Ok(out) if out.status.success() => Ok(()),
        _ => Err(Reason::Notarization),
    }
}

/// The app itself has to say that it is floe, in the version that was promised.
fn named(app: &Path, version: &Version) -> Result<()> {
    let info = plist::Value::from_file(app.join("Contents/Info.plist"));
    let info = info.map_err(|_| Reason::Publisher)?;
    let says = |key| info.as_dictionary()?.get(key)?.as_string();
    if says("CFBundleIdentifier") != Some(ID) {
        return Err(Reason::Publisher);
    }
    if says("CFBundleShortVersionString") != Some(version.to_string().as_str()) {
        return Err(Reason::Mismatch);
    }
    Ok(())
}

pub fn prepare(place: Place, folder: &Path, archive: &Path, offer: &Offer) -> Result<Staged> {
    offer.file.matches(
        &mut floe::storage::open_regular(archive, offer.file.size).map_err(|_| Reason::Storage)?,
    )?;
    let into = folder.join("new");
    fs::create_dir(&into).map_err(|_| Reason::Storage)?;
    // The checksum is right, so this is the archive that was signed.
    let unpacked = tool(
        "/usr/bin/ditto",
        &[
            "-x".as_ref(),
            "-k".as_ref(),
            archive.as_os_str(),
            into.as_os_str(),
        ],
    );
    if !unpacked.is_ok_and(|out| out.status.success()) {
        return Err(Reason::Storage);
    }
    let new = into.join("floe.app");
    let alone = fs::read_dir(&into).map_err(|_| Reason::Storage)?.count() == 1;
    if !alone {
        return Err(Reason::Mismatch);
    }
    check_app(&new, &offer.version, &place.team)?;
    // Remember the signed code directory from the authenticated archive. A
    // different build with the same version and team must not replace it.
    let code = code_hash(&new)?;
    offer.file.matches(
        &mut floe::storage::open_regular(archive, offer.file.size).map_err(|_| Reason::Storage)?,
    )?;
    let _ = fs::remove_file(archive);
    Ok(Staged {
        place,
        new,
        offer: offer.clone(),
        code,
    })
}

fn code_hash(app: &Path) -> Result<String> {
    let output = tool(
        "/usr/bin/codesign",
        &["-d".as_ref(), "--verbose=4".as_ref(), app.as_os_str()],
    )
    .map_err(|_| Reason::Publisher)?;
    let text = String::from_utf8_lossy(&output.stderr);
    let mut hashes = text.lines().filter_map(|line| line.strip_prefix("CDHash="));
    let hash = hashes.next().ok_or(Reason::Publisher)?;
    if !output.status.success()
        || hashes.next().is_some()
        || hash.len() != 40
        || !hash.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err(Reason::Publisher);
    }
    Ok(hash.to_owned())
}

fn check_app(app: &Path, version: &Version, team: &str) -> Result<()> {
    if !fs::symlink_metadata(app).is_ok_and(|m| m.is_dir()) {
        return Err(Reason::Mismatch);
    }
    signed(app, team)?;
    named(app, version)?;
    notarized(app)
}

fn swap(a: &Path, b: &Path) -> std::io::Result<()> {
    let name = |p: &Path| CString::new(p.as_os_str().as_bytes());
    let (a, b) = (name(a)?, name(b)?);
    // Both are C strings that outlive the call.
    if unsafe { libc::renamex_np(a.as_ptr(), b.as_ptr(), libc::RENAME_SWAP) } != 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

pub fn exchange(staged: Staged, _: &Path, reopen: bool) -> Result<()> {
    let result = replace(&staged, reopen);
    let place = &staged.place;
    // A changed destination or a failed rollback must never be launched blindly.
    if result.is_err()
        && reopen
        && fs::symlink_metadata(&place.app).is_ok_and(|m| m.is_dir())
        && named(&place.app, &floe::update::running()).is_ok()
        && signed(&place.app, &place.team).is_ok()
    {
        open(&place.app);
    }
    result
}

fn replace(staged: &Staged, reopen: bool) -> Result<()> {
    let Staged {
        place,
        new,
        offer,
        code,
    } = staged;
    // Both paths may have changed while the update waited.
    check_app(new, &offer.version, &place.team)?;
    if code_hash(new)? != *code || !fs::symlink_metadata(&place.app).is_ok_and(|m| m.is_dir()) {
        return Err(Reason::Mismatch);
    }
    named(&place.app, &floe::update::running())?;
    signed(&place.app, &place.team)?;
    offer.current()?;
    swap(new, &place.app).map_err(|_| Reason::Install)?;
    // The old app is now where the new one was, and is there until the next start.
    if check_app(&place.app, &offer.version, &place.team).is_err()
        || code_hash(&place.app).as_ref() != Ok(code)
        || (reopen && !open(&place.app))
    {
        swap(new, &place.app).map_err(|_| Reason::Install)?;
        return Err(Reason::Install);
    }
    Ok(())
}

fn open(app: &Path) -> bool {
    Command::new("/usr/bin/open")
        .arg("-n")
        .arg(app)
        .stdin(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// Nothing is left running in the folder here.
pub fn unused(_: &Path) -> std::io::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use floe::update::manifest::{File, TARGET};

    #[test]
    fn a_team_is_ten_letters_and_nothing_that_reads_as_a_rule() {
        let says = |team: &str| format!("Identifier=org.floe.browser\nTeamIdentifier={team}\n");
        assert_eq!(team(&says("ABCDE12345")).as_deref(), Some("ABCDE12345"));
        for bad in [
            "not set",
            "",
            "ABCDE1234",
            "abcde12345",
            "A\" or true",
            "ABCDE123456",
        ] {
            assert_eq!(team(&says(bad)), None, "{bad}");
        }
        assert_eq!(team("Identifier=org.floe.browser"), None);
        assert_eq!(team(&says("ABCDE12345").repeat(2)), None);
    }

    #[test]
    fn an_app_of_nobody_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("floe.app");
        fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
        fs::write(app.join("Contents/MacOS/floe"), "#!/bin/sh\n").unwrap();
        assert_eq!(signed(&app, "ABCDE12345"), Err(Reason::Publisher));
        assert_eq!(notarized(&app), Err(Reason::Notarization));
        // Apple signed this one, and it is still not floe.
        let other = Path::new("/System/Applications/Calculator.app");
        assert_eq!(signed(other, "ABCDE12345"), Err(Reason::Publisher));
        assert_eq!(named(other, &Version::new(1, 0, 0)), Err(Reason::Publisher));
    }

    #[test]
    fn review_rechecks_the_staged_directory_before_the_swap() {
        let dir = tempfile::tempdir().unwrap();
        let new = dir.path().join("floe.app");
        let other = dir.path().join("other");
        fs::create_dir(&other).unwrap();
        std::os::unix::fs::symlink(&other, &new).unwrap();
        let staged = Staged {
            place: Place {
                app: dir.path().join("installed.app"),
                team: "ABCDE12345".into(),
            },
            new,
            code: String::new(),
            offer: Offer {
                version: Version::new(1, 0, 0),
                file: File::describe(TARGET, "test.zip", &mut &b"fixture"[..]).unwrap(),
                expires: u64::MAX,
            },
        };
        assert_eq!(exchange(staged, dir.path(), false), Err(Reason::Mismatch));
    }

    #[test]
    fn names_are_swapped_in_one_step() {
        let dir = tempfile::tempdir().unwrap();
        let (a, b) = (dir.path().join("a"), dir.path().join("b"));
        for (path, text) in [(&a, "old"), (&b, "new")] {
            fs::create_dir(path).unwrap();
            fs::write(path.join("file"), text).unwrap();
        }
        swap(&a, &b).unwrap();
        assert_eq!(fs::read_to_string(a.join("file")).unwrap(), "new");
        assert_eq!(fs::read_to_string(b.join("file")).unwrap(), "old");
        assert!(swap(&a, &dir.path().join("c")).is_err());
        assert!(a.join("file").exists());
    }

    /// A floe that Apple has notarized goes the whole way, and nothing else does.
    /// The app that is named is only copied. It needs a network for the question of
    /// the notarization, unless the ticket is stapled.
    ///
    ///     FLOE_NOTARIZED_APP=<floe.app> cargo test a_notarized_floe -- --ignored
    #[test]
    #[ignore]
    fn a_notarized_floe_goes_in_and_a_changed_one_does_not() {
        let real = PathBuf::from(std::env::var_os("FLOE_NOTARIZED_APP").unwrap());
        let info = plist::Value::from_file(real.join("Contents/Info.plist")).unwrap();
        let version = info.as_dictionary().unwrap()["CFBundleShortVersionString"].as_string();
        let version = Version::parse(version.unwrap()).unwrap();
        let team = developer(&real).unwrap();
        assert_eq!(signed(&real, &team), Ok(()));
        assert_eq!(notarized(&real), Ok(()));
        assert_eq!(signed(&real, "ABCDE12345"), Err(Reason::Publisher));

        let dir = tempfile::tempdir().unwrap();
        let ditto = |arguments: &[&OsStr]| {
            assert!(tool("/usr/bin/ditto", arguments).unwrap().status.success());
        };
        let copy = |to: &Path| ditto(&[real.as_os_str(), to.as_os_str()]);
        let sign = |app: &Path| {
            let own = ["--force", "--sign", "-"].map(OsStr::new);
            let out = tool(
                "/usr/bin/codesign",
                &[&own[..], &[app.as_os_str()]].concat(),
            );
            assert!(out.unwrap().status.success());
        };
        let program = |app: &Path| app.join("Contents/MacOS/floe");
        let add = |path: PathBuf| {
            use std::io::Write;
            let file = fs::OpenOptions::new().append(true).create(true).open(path);
            file.unwrap().write_all(b"\n").unwrap();
        };
        let app = dir.path().join("Applications/floe.app");
        copy(&app);
        assert_eq!(
            version,
            floe::update::running(),
            "use a signed current-version fixture"
        );
        let before = fs::read(program(&app)).unwrap();

        let arrive = |name: &str, team: &str, version: &Version, change: &dyn Fn(&Path)| {
            let folder = dir.path().join(name);
            let loose = folder.join("loose/floe.app");
            copy(&loose);
            change(&loose);
            let archive = folder.join("floe.zip");
            let folders = [loose.as_os_str(), archive.as_os_str()];
            ditto(&[&["-c", "-k", "--keepParent"].map(OsStr::new)[..], &folders].concat());
            let file = File::describe(TARGET, "floe.zip", &mut fs::File::open(&archive).unwrap());
            let (version, file) = (version.clone(), file.unwrap());
            let place = Place {
                app: app.clone(),
                team: team.into(),
            };
            prepare(
                place,
                &folder,
                &archive,
                &Offer {
                    version,
                    file,
                    expires: u64::MAX,
                },
            )
        };
        let none = |_: &Path| ();
        type Case<'a> = (&'a str, &'a str, &'a Version, &'a dyn Fn(&Path), Reason);
        let refused: [Case; 6] = [
            ("team", "ABCDE12345", &version, &none, Reason::Publisher),
            (
                "version",
                &team,
                &Version::new(99, 0, 0),
                &none,
                Reason::Mismatch,
            ),
            (
                "program",
                &team,
                &version,
                &|a| add(program(a)),
                Reason::Publisher,
            ),
            (
                "extra",
                &team,
                &version,
                &|a| add(a.join("Contents/Resources/x")),
                Reason::Publisher,
            ),
            (
                "list",
                &team,
                &version,
                &|a| add(a.join("Contents/Info.plist")),
                Reason::Publisher,
            ),
            ("nobody", &team, &version, &|a| sign(a), Reason::Publisher),
        ];
        for (name, team, version, change, why) in refused {
            let found = arrive(name, team, version, change).map(|_| ());
            assert_eq!(found, Err(why), "{name}");
        }
        // It was good when it came and is changed while it waits.
        let staged = arrive("later", &team, &version, &none).unwrap();
        add(program(&staged.new));
        assert_eq!(exchange(staged, dir.path(), false), Err(Reason::Publisher));
        assert_eq!(fs::read(program(&app)).unwrap(), before);

        let staged = arrive("changed-install", &team, &version, &none).unwrap();
        add(program(&app));
        assert_eq!(exchange(staged, dir.path(), false), Err(Reason::Publisher));
        fs::remove_dir_all(&app).unwrap();
        copy(&app);
        let original = fs::metadata(&app).unwrap().ino();

        let staged = arrive("good", &team, &version, &none).unwrap();
        let old = staged.new.clone();
        exchange(staged, dir.path(), false).unwrap();
        assert_eq!(
            fs::read(program(&app)).unwrap(),
            fs::read(program(&real)).unwrap()
        );
        assert_eq!((signed(&app, &team), notarized(&app)), (Ok(()), Ok(())));
        assert_eq!(fs::metadata(&old).unwrap().ino(), original);
        assert_eq!(fs::read(program(&old)).unwrap(), before);
    }
}
