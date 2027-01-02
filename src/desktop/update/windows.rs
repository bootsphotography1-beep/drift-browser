//! The exchange on Windows. A program cannot replace itself while it runs, so a
//! copy of this floe waits until it has ended, checks the signed list and the
//! setup once more, and runs the setup without a window. The programs of the old
//! version are kept beside it and put back if anything goes wrong.
use super::{outcome, tell_next, update, Source};
use floe::update::{
    manifest::{File, TARGET},
    Keys, Manifest, Offer, Reason, Result, Version,
};
use std::{
    ffi::{OsStr, OsString},
    fs,
    os::windows::{ffi::OsStrExt, fs::OpenOptionsExt, process::CommandExt},
    path::{Path, PathBuf},
    process::Command,
};
use windows_sys::Win32::{
    Foundation::{
        CloseHandle, TRUST_E_NOSIGNATURE, TRUST_E_PROVIDER_UNKNOWN, TRUST_E_SUBJECT_FORM_UNKNOWN,
        WAIT_OBJECT_0,
    },
    Security::{
        Cryptography::{CertGetNameStringW, CERT_NAME_SIMPLE_DISPLAY_TYPE},
        WinTrust::{
            WTHelperGetProvCertFromChain, WTHelperGetProvSignerFromChain,
            WTHelperProvDataFromStateData, WinVerifyTrust, WINTRUST_ACTION_GENERIC_VERIFY_V2,
            WINTRUST_DATA, WINTRUST_DATA_0, WINTRUST_FILE_INFO, WTD_CHOICE_FILE, WTD_REVOKE_NONE,
            WTD_STATEACTION_CLOSE, WTD_STATEACTION_VERIFY, WTD_UI_NONE,
        },
    },
    Storage::FileSystem::{
        GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW, FILE_SHARE_READ,
        VS_FIXEDFILEINFO,
    },
    System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE},
    UI::WindowsAndMessaging::{GetSystemMetrics, SM_SHUTTINGDOWN},
};

/// The first argument of the copy that does the exchange.
const FINISH: &str = "--finish-update";
const PROGRAM: &str = "floe.exe";
/// What the setup replaces. The GNU build needs the second one.
const PROGRAMS: [&str; 2] = [PROGRAM, "WebView2Loader.dll"];
const HELPER: &str = "helper";
const BEFORE: &str = "before";
const NO_WINDOW: u32 = 0x0800_0000;

/// The folder that the setup has made for this user.
pub struct Place(PathBuf);

pub struct Staged {
    place: Place,
}

/// Only a copy that the setup installed for this user can be replaced without
/// asking for more rights. One for everybody belongs to an administrator.
pub fn place(_: &Path) -> Result<Place> {
    let own = std::env::current_exe().map_err(|_| Reason::Place)?;
    let folder = own.parent().ok_or(Reason::Place)?;
    installed(folder)?;
    Ok(Place(folder.to_owned()))
}

fn installed(folder: &Path) -> Result<()> {
    let has = |name: &str| fs::symlink_metadata(folder.join(name)).is_ok_and(|m| m.is_file());
    let writable = || tempfile::tempfile_in(folder).is_ok();
    if folder.is_absolute() && has(PROGRAM) && has("unins000.exe") && writable() {
        Ok(())
    } else {
        Err(Reason::Place)
    }
}

pub fn prepare(place: Place, folder: &Path, setup: &Path, offer: &Offer) -> Result<Staged> {
    let held = hold(setup, &offer.file)?;
    let own = std::env::current_exe().map_err(|_| Reason::Place)?;
    same_publisher(&own, setup)?;
    drop(held);
    // All that can fail because of the disk fails now, while floe is still open.
    copy_programs(&place.0, &folder.join(HELPER))?;
    Ok(Staged { place })
}

/// Open the file so that nobody can write to it, and check it through that.
fn hold(path: &Path, listed: &File) -> Result<fs::File> {
    let mut file = fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(path)
        .map_err(|_| Reason::Storage)?;
    listed.matches(&mut file)?;
    Ok(file)
}

fn copy_programs(from: &Path, to: &Path) -> Result<()> {
    fs::create_dir(to).map_err(|_| Reason::Storage)?;
    for name in PROGRAMS {
        if from.join(name).exists() {
            fs::copy(from.join(name), to.join(name)).map_err(|_| Reason::Storage)?;
        }
    }
    Ok(())
}

/// Start the copy. It waits for this process, which is about to end.
pub fn exchange(staged: Staged, folder: &Path, reopen: bool) -> Result<()> {
    // Windows would end the setup halfway. The update is offered again next time.
    if unsafe { GetSystemMetrics(SM_SHUTTINGDOWN) } != 0 {
        return Ok(());
    }
    let helper = folder.join(HELPER);
    Command::new(helper.join(PROGRAM))
        .arg(FINISH)
        .arg(std::process::id().to_string())
        .arg(&staged.place.0)
        .arg(if reopen { "reopen" } else { "close" })
        .current_dir(&helper)
        .spawn()
        .map(drop)
        .map_err(|_| Reason::Install)
}

/// A copy that is still at work cannot be deleted. Then nothing else is either,
/// because what it may have to put back is in the same folder.
pub fn unused(folder: &Path) -> std::io::Result<()> {
    let helper = folder.join(HELPER);
    match fs::symlink_metadata(&helper) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
        Ok(meta) if floe::storage::linked(&meta) || !meta.is_dir() => {
            return Err(std::io::Error::other("Expected an update helper directory"));
        }
        Ok(_) => {}
    }
    match fs::remove_file(helper.join(PROGRAM)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

pub fn reopen() {
    if let Ok(own) = std::env::current_exe() {
        let _ = Command::new(own).spawn();
    }
}

/// Whether this process was started to put an update in place, which it then has
/// done. What it is told is a folder, and it believes nothing that lies in there:
/// only a setup that is signed for a newer floe ever runs.
pub fn finish_from_outside() -> bool {
    let arguments: Vec<OsString> = std::env::args_os().skip(1).collect();
    let [first, process, target, then] = &arguments[..] else {
        return false;
    };
    if first != FINISH {
        return false;
    }
    let own = std::env::current_exe().ok();
    let folder = (own.as_deref()).and_then(|own| own.parent()?.parent());
    let (Some(folder), Some(process)) = (folder, process.to_str().and_then(|p| p.parse().ok()))
    else {
        return true;
    };
    // It is still open. Then its tabs matter more than a new version.
    if !ended(process) {
        return true;
    }
    let target = Path::new(target);
    let keys = Source::new().keys;
    let done = finish(&keys, folder, target, version_of, |setup| {
        run_setup(setup, target)
    });
    if let Err((Some(version), reason)) = &done {
        let _ = outcome(folder);
        tell_next(folder, version, *reason);
    }
    if then == "reopen" && installed(target).is_ok() {
        let _ = Command::new(target.join(PROGRAM))
            .current_dir(target)
            .spawn();
    }
    true
}

fn ended(process: u32) -> bool {
    // A process that cannot be opened is gone. The handle is closed once.
    unsafe {
        let handle = OpenProcess(PROCESS_SYNCHRONIZE, 0, process);
        if handle.is_null() {
            return true;
        }
        let waited = WaitForSingleObject(handle, 60_000);
        CloseHandle(handle);
        waited == WAIT_OBJECT_0
    }
}

type Broken = (Option<Version>, Reason);

fn finish(
    keys: &Keys,
    folder: &Path,
    target: &Path,
    read_version: impl Fn(&Path) -> Option<Version>,
    run: impl FnOnce(&Path) -> Result<()>,
) -> std::result::Result<(), Broken> {
    let early = |reason| (None, reason);
    installed(target).map_err(early)?;
    let list = floe::storage::read(&folder.join(update::MANIFEST), update::manifest::LIMIT)
        .map_err(|_| early(Reason::Storage))?;
    let signature = floe::storage::read(
        &folder.join(update::SIGNATURE),
        update::manifest::SIGNATURE_LIMIT,
    )
    .map_err(|_| early(Reason::Storage))?;
    let signature = String::from_utf8(signature).map_err(|_| early(Reason::Unsigned))?;
    let offer = Manifest::open(keys, &list, &signature)
        .and_then(|list| list.offer(&update::running(), TARGET))
        .map_err(early)?;
    let late = |reason| (Some(offer.version.clone()), reason);

    let setup = folder.join(&offer.file.name);
    // Held until the setup has ended, so the file that runs is the one that was checked.
    let _held = hold(&setup, &offer.file).map_err(late)?;
    let program = target.join(PROGRAM);
    same_publisher(&program, &setup).map_err(late)?;
    let before = folder.join(BEFORE);
    // An independent installation may have advanced since this helper was copied.
    let current = read_version(&program).ok_or_else(|| late(Reason::Place))?;
    update::newer(&offer.version, &current).map_err(late)?;
    copy_programs(target, &before).map_err(late)?;
    let done = run(&setup).and_then(|()| match read_version(&program) {
        // A signed setup must leave a signed program to anchor the next update.
        Some(found) if found == offer.version => same_publisher(&setup, &program),
        _ => Err(Reason::Install),
    });
    if done.is_err() && put_back(&before, target).is_err() {
        // Both copies are still in the folder, which is only emptied by a floe that runs.
        eprintln!("floe: the old version was not put back");
    }
    done.map_err(late)
}

fn run_setup(setup: &Path, target: &Path) -> Result<()> {
    let mut folder = OsString::from("/DIR=");
    folder.push(quoted(target));
    let status = Command::new(setup)
        .args([
            "/VERYSILENT",
            "/SUPPRESSMSGBOXES",
            "/NORESTART",
            "/CURRENTUSER",
            // Never closes a floe that was opened in the meantime. It fails instead.
            "/NOCLOSEAPPLICATIONS",
            "/NORESTARTAPPLICATIONS",
        ])
        .raw_arg(folder)
        .creation_flags(NO_WINDOW)
        .status();
    match status {
        Ok(status) if status.success() => Ok(()),
        _ => Err(Reason::Install),
    }
}

/// Setup reads the quotes inside of the argument. A path cannot contain one.
fn quoted(path: &Path) -> OsString {
    let mut text = OsString::from("\"");
    text.push(path);
    text.push("\"");
    text
}

/// Each program goes back in one step, and only if it is not the old one anyway.
fn put_back(from: &Path, to: &Path) -> std::io::Result<()> {
    for name in PROGRAMS {
        let (old, now) = (from.join(name), to.join(name));
        if !old.exists() || fs::read(&old)? == fs::read(&now).unwrap_or_default() {
            continue;
        }
        let waiting = to.join(format!("{name}.old"));
        fs::copy(&old, &waiting)?;
        fs::rename(&waiting, &now)?;
    }
    Ok(())
}

fn wide(text: &OsStr) -> Vec<u16> {
    text.encode_wide().chain([0]).collect()
}

fn version_of(path: &Path) -> Option<Version> {
    let (path, root) = (wide(path.as_os_str()), wide("\\".as_ref()));
    // The sizes are those of the buffers, and the result points into `data`,
    // which lives until its numbers are copied.
    unsafe {
        let size = GetFileVersionInfoSizeW(path.as_ptr(), std::ptr::null_mut());
        if size == 0 {
            return None;
        }
        // In units that are aligned for the structure inside.
        let mut data = vec![0u32; size.div_ceil(4) as usize];
        if GetFileVersionInfoW(path.as_ptr(), 0, size, data.as_mut_ptr().cast()) == 0 {
            return None;
        }
        let (mut found, mut length) = (std::ptr::null_mut(), 0);
        if VerQueryValueW(data.as_ptr().cast(), root.as_ptr(), &mut found, &mut length) == 0
            || (length as usize) < size_of::<VS_FIXEDFILEINFO>()
        {
            return None;
        }
        let info = found.cast::<VS_FIXEDFILEINFO>().read_unaligned();
        let part = |n: u32| u64::from(n & 0xffff);
        Some(Version::new(
            part(info.dwProductVersionMS >> 16),
            part(info.dwProductVersionMS),
            part(info.dwProductVersionLS >> 16),
        ))
    }
}

/// A signed floe is only followed by one from the same publisher. One without a
/// signature can be followed by either, but never by one whose signature is broken.
fn same_publisher(own: &Path, new: &Path) -> Result<()> {
    match (publisher(own)?, publisher(new)?) {
        (Some(own), Some(new)) if own != new => Err(Reason::Publisher),
        (Some(_), None) => Err(Reason::Publisher),
        _ => Ok(()),
    }
}

/// Whose Authenticode signature the file has in it, or nothing without one.
fn publisher(path: &Path) -> Result<Option<String>> {
    let path = wide(path.as_os_str());
    let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    let mut file = WINTRUST_FILE_INFO {
        cbStruct: size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: path.as_ptr(),
        ..Default::default()
    };
    let mut data = WINTRUST_DATA {
        cbStruct: size_of::<WINTRUST_DATA>() as u32,
        dwUIChoice: WTD_UI_NONE,
        fdwRevocationChecks: WTD_REVOKE_NONE,
        dwUnionChoice: WTD_CHOICE_FILE,
        Anonymous: WINTRUST_DATA_0 { pFile: &mut file },
        dwStateAction: WTD_STATEACTION_VERIFY,
        ..Default::default()
    };
    // Every structure lives until the second call, which frees what the first one
    // has made. The pointers in between are only used before that.
    unsafe {
        let none = std::ptr::null_mut();
        let found = WinVerifyTrust(none, &mut action, (&raw mut data).cast());
        let name = (found == 0).then(|| signer(&data)).flatten();
        data.dwStateAction = WTD_STATEACTION_CLOSE;
        WinVerifyTrust(none, &mut action, (&raw mut data).cast());
        match found {
            0 => name.map(Some).ok_or(Reason::Publisher),
            TRUST_E_NOSIGNATURE | TRUST_E_SUBJECT_FORM_UNKNOWN | TRUST_E_PROVIDER_UNKNOWN => {
                Ok(None)
            }
            _ => Err(Reason::Publisher),
        }
    }
}

/// # Safety
/// `data` has been verified and not closed yet.
unsafe fn signer(data: &WINTRUST_DATA) -> Option<String> {
    let provider = WTHelperProvDataFromStateData(data.hWVTStateData);
    if provider.is_null() {
        return None;
    }
    let signer = WTHelperGetProvSignerFromChain(provider, 0, 0, 0);
    if signer.is_null() {
        return None;
    }
    let certificate = WTHelperGetProvCertFromChain(signer, 0);
    if certificate.is_null() {
        return None;
    }
    let mut name = [0; 256];
    let length = CertGetNameStringW(
        (*certificate).pCert,
        CERT_NAME_SIMPLE_DISPLAY_TYPE,
        0,
        std::ptr::null(),
        name.as_mut_ptr(),
        name.len() as u32,
    );
    // The length counts the zero at the end.
    let name = String::from_utf16_lossy(name.get(..(length as usize).checked_sub(1)?)?);
    (!name.is_empty()).then_some(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use minisign::{KeyAlgorithm, KeyPair};

    fn system(name: &str) -> PathBuf {
        PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join(name)
    }

    #[test]
    fn a_signature_names_its_publisher() {
        let signed = system("explorer.exe");
        let name = publisher(&signed).unwrap().unwrap();
        assert!(name.contains("Microsoft"), "{name}");
        let own = std::env::current_exe().unwrap();
        assert_eq!(publisher(&own), Ok(None));
        assert_eq!(same_publisher(&own, &own), Ok(()));
        assert_eq!(same_publisher(&signed, &signed), Ok(()));
        assert_eq!(same_publisher(&own, &signed), Ok(()));
        // What was signed once is not followed by something nobody signed.
        assert_eq!(same_publisher(&signed, &own), Err(Reason::Publisher));

        let dir = tempfile::tempdir().unwrap();
        let changed = dir.path().join("changed.exe");
        let mut bytes = fs::read(&signed).unwrap();
        let middle = bytes.len() / 2;
        bytes[middle] ^= 1;
        fs::write(&changed, bytes).unwrap();
        assert_eq!(publisher(&changed), Err(Reason::Publisher));
        assert_eq!(same_publisher(&own, &changed), Err(Reason::Publisher));
    }

    /// An installed floe, a staged setup, and the keys that signed it. The programs
    /// are ones of the system, because those have a version in them.
    struct Fixture {
        dir: tempfile::TempDir,
        keys: Keys,
    }
    const SETUP: &str = "floe-99.0.0-windows-setup.exe";

    impl Fixture {
        fn new(version: &str) -> Self {
            Self::with_setup(version, b"the setup")
        }
        fn with_setup(version: &str, setup: &[u8]) -> Self {
            let dir = tempfile::tempdir().unwrap();
            let pair = KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519).unwrap();
            let (target, folder) = (dir.path().join("floe"), dir.path().join("updates"));
            fs::create_dir(&target).unwrap();
            fs::create_dir(&folder).unwrap();
            fs::write(target.join(PROGRAM), "old program").unwrap();
            fs::write(target.join("unins000.exe"), "").unwrap();
            fs::write(folder.join(SETUP), setup).unwrap();
            let file = File::describe(TARGET, SETUP, &mut &setup[..]).unwrap();
            let list = Manifest::new(&Version::parse(version).unwrap(), vec![file]).unwrap();
            let list = serde_json::to_vec(&list).unwrap();
            let signature = minisign::sign(None, &pair.sk, &list[..], None, None).unwrap();
            fs::write(folder.join(update::MANIFEST), list).unwrap();
            fs::write(folder.join(update::SIGNATURE), signature.into_string()).unwrap();
            let keys = Keys::read(&pair.pk.to_base64());
            Self { dir, keys }
        }
        fn target(&self) -> PathBuf {
            self.dir.path().join("floe")
        }
        fn folder(&self) -> PathBuf {
            self.dir.path().join("updates")
        }
        fn finish(&self, run: impl FnOnce(&Path) -> Result<()>) -> std::result::Result<(), Reason> {
            // Only the placeholder for the old program lacks a real version resource.
            let read_version = |path: &Path| {
                if self.old() {
                    Some(update::running())
                } else {
                    version_of(path)
                }
            };
            finish(
                &self.keys,
                &self.folder(),
                &self.target(),
                read_version,
                run,
            )
            .map_err(|(_, why)| why)
        }
        fn old(&self) -> bool {
            fs::read(self.target().join(PROGRAM)).unwrap() == b"old program"
        }
    }

    #[test]
    #[ignore = "Release gate for requiring Authenticode even on the first update"]
    fn review_an_unsigned_setup_cannot_run_on_an_unsigned_installation() {
        let f = Fixture::new("99.0.0");
        assert_eq!(
            f.finish(|_| panic!("an unsigned setup reached the installer")),
            Err(Reason::Publisher)
        );
    }

    #[test]
    fn review_refuses_an_unreadable_installed_version() {
        let f = Fixture::new("99.0.0");
        fs::write(f.target().join(PROGRAM), "missing version").unwrap();
        assert_eq!(
            f.finish(|_| panic!("the installer ran")),
            Err(Reason::Place)
        );
    }

    #[test]
    fn review_a_signed_setup_cannot_leave_an_unsigned_program() {
        let f = Fixture::with_setup("99.0.0", &fs::read(system("explorer.exe")).unwrap());
        let target = f.target();
        let read_version = |_: &Path| {
            Some(if f.old() {
                update::running()
            } else {
                Version::new(99, 0, 0)
            })
        };
        let result = finish(&f.keys, &f.folder(), &target, read_version, |_| {
            fs::write(target.join(PROGRAM), "new unsigned program").unwrap();
            Ok(())
        });
        assert_eq!(result.map_err(|(_, why)| why), Err(Reason::Publisher));
        assert!(f.old());
    }

    #[test]
    fn review_a_stale_helper_cannot_downgrade_a_newer_installation() {
        // A versioned, signed fixture passes both publisher checks. Never launch it.
        let program = system("explorer.exe");
        let current = version_of(&program).unwrap();
        let offered = Version::new(current.major - 1, 0, 0);
        assert!(offered > update::running());
        let f = Fixture::with_setup(&offered.to_string(), &fs::read(&program).unwrap());
        fs::copy(program, f.target().join(PROGRAM)).unwrap();
        assert_eq!(
            f.finish(|_| panic!("a stale update reached the installer")),
            Err(Reason::Older)
        );
    }

    #[test]
    fn review_cleanup_never_deletes_through_a_helper_link() {
        let f = Fixture::new("99.0.0");
        let link = f.folder().join(HELPER);
        if let Err(e) = std::os::windows::fs::symlink_dir(f.target(), &link) {
            if e.raw_os_error() == Some(1314) {
                return; // This account cannot create symbolic links.
            }
            panic!("{e}");
        }
        let _ = unused(&f.folder());
        assert!(f.target().join(PROGRAM).is_file());
    }

    #[test]
    fn a_setup_that_fails_leaves_the_old_program() {
        let f = Fixture::new("99.0.0");
        assert_eq!(f.finish(|_| Err(Reason::Install)), Err(Reason::Install));
        assert!(f.old());
        // It broke off halfway, with another program in place.
        let f = Fixture::new("99.0.0");
        let target = f.target();
        let half = |_: &Path| {
            fs::write(target.join(PROGRAM), "half a program").unwrap();
            Err(Reason::Install)
        };
        assert_eq!(f.finish(half), Err(Reason::Install));
        assert!(f.old());
        // It says that all went well, and the version is not the promised one.
        let f = Fixture::new("99.0.0");
        let target = f.target();
        let other = |_: &Path| {
            fs::copy(system("explorer.exe"), target.join(PROGRAM)).unwrap();
            Ok(())
        };
        assert_eq!(f.finish(other), Err(Reason::Install));
        assert!(f.old());
    }

    #[test]
    fn the_new_program_stays_when_its_version_is_right() {
        let version = version_of(&system("explorer.exe")).unwrap();
        assert!(version.major >= 10, "{version}");
        let f = Fixture::new(&version.to_string());
        let target = f.target();
        let run = |setup: &Path| {
            // Nobody can change the setup while it runs.
            assert!(fs::write(setup, "another").is_err());
            assert!(fs::remove_file(setup).is_err());
            fs::copy(system("explorer.exe"), target.join(PROGRAM)).unwrap();
            Ok(())
        };
        assert_eq!(f.finish(run), Ok(()));
        assert!(!f.old());
    }

    #[test]
    fn nothing_runs_that_is_not_signed_newer_and_whole() {
        let never = |_: &Path| -> Result<()> { panic!("the setup ran") };
        let f = Fixture::new("99.0.0");
        fs::write(f.folder().join(SETUP), "the s3tup").unwrap();
        assert_eq!(f.finish(never), Err(Reason::Mismatch));

        let f = Fixture::new("99.0.0");
        let list = f.folder().join(update::MANIFEST);
        let text = fs::read_to_string(&list)
            .unwrap()
            .replace("99.0.0", "99.0.1");
        fs::write(list, text).unwrap();
        assert_eq!(f.finish(never), Err(Reason::Unsigned));

        let f = Fixture {
            keys: Keys::embedded(),
            ..Fixture::new("99.0.0")
        };
        assert_eq!(f.finish(never), Err(Reason::Unsigned));

        for version in ["0.0.1", env!("CARGO_PKG_VERSION")] {
            assert_eq!(Fixture::new(version).finish(never), Err(Reason::Older));
        }

        // A folder that no setup has made.
        let f = Fixture::new("99.0.0");
        fs::remove_file(f.target().join("unins000.exe")).unwrap();
        assert_eq!(f.finish(never), Err(Reason::Place));
    }
}
