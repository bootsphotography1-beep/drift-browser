//! Signs the list of files that an installed floe trusts. docs/releasing.md has the
//! whole way of a release. Nothing in here is part of floe.
//!
//!   cargo run --example release -- keygen <folder outside of the repository>
//!   cargo run --example release -- sign dist
//!   cargo run --example release -- verify dist
//!
//! FLOE_UPDATE_KEY            The secret key, for `sign`.
//! FLOE_UPDATE_PASSWORD_FILE  A file with its password. Without one it is asked for.
use floe::update::{
    manifest::{hex, File, LARGEST, LIMIT, SIGNATURE_LIMIT},
    running, Keys, Manifest, Version, MANIFEST, SIGNATURE,
};
use minisign::{KeyAlgorithm, KeyPair, SecretKey, SecretKeyBox};
use sha2::{Digest, Sha256};
use std::{
    error::Error,
    fs,
    path::{Path, PathBuf},
    process::Command,
};
use zeroize::Zeroizing;

type Result<T> = std::result::Result<T, Box<dyn Error>>;

const SUMS: &str = "SHA256SUMS.txt";
const SECRET: &str = "floe-update.key";
const PUBLIC: &str = "floe-update.pub";

/// What floe looks for on each kind of computer, and how the file is called.
const FILES: [(&str, &str); 4] = [
    ("macos-arm64", "macos-arm64.zip"),
    ("macos-x64", "macos-x86_64.zip"),
    ("windows-x64", "windows-x64-setup.exe"),
    ("windows-arm64", "windows-arm64-setup.exe"),
];

fn main() -> Result<()> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    match arguments[..] {
        ["keygen", folder] => keygen(Path::new(folder), password(true)?),
        ["sign", dist] => {
            let dist = Path::new(dist);
            let version = running();
            let files = inspect(dist, &version)?;
            let path = std::env::var_os("FLOE_UPDATE_KEY").ok_or("FLOE_UPDATE_KEY is not set.")?;
            let key = secret(Path::new(&path), password(false)?)?;
            let ledger = Path::new(&path)
                .canonicalize()?
                .with_file_name(format!("floe-{version}.signed"));
            reserve(&ledger, &files)?;
            let files = sign_files(dist, &version, &key, &Keys::embedded(), files)?;
            print(&files);
            Ok(())
        }
        ["verify", dist] => {
            let dist = Path::new(dist);
            let files = verify(dist, &running(), &Keys::embedded())?;
            inspect(dist, &running())?;
            print(&files);
            Ok(())
        }
        _ => Err("Usage: release keygen <folder> | sign <dist> | verify <dist>".into()),
    }
}

/// One path in each line, for the script that uploads them.
fn print(files: &[PathBuf]) {
    for file in files {
        println!("{}", file.display());
    }
}

fn password(confirm: bool) -> Result<Zeroizing<String>> {
    if let Some(path) = std::env::var_os("FLOE_UPDATE_PASSWORD_FILE") {
        return password_file(Path::new(&path));
    }
    let text = checked_password(Zeroizing::new(rpassword::prompt_password("Password: ")?))?;
    if confirm && text != Zeroizing::new(rpassword::prompt_password("Repeat password: ")?) {
        return Err("The passwords differ.".into());
    }
    Ok(text)
}

fn password_file(path: &Path) -> Result<Zeroizing<String>> {
    outside(path)?;
    let bytes = Zeroizing::new(floe::storage::read(path, 1026)?);
    let text = std::str::from_utf8(&bytes)?.trim_end_matches(['\r', '\n']);
    checked_password(Zeroizing::new(text.to_owned()))
}

fn checked_password(text: Zeroizing<String>) -> Result<Zeroizing<String>> {
    if text.trim().is_empty() || text.len() > 1024 || text.contains(['\r', '\n']) {
        return Err("Use one nonblank password of at most 1024 bytes.".into());
    }
    Ok(text)
}

/// The repository is public. A key that lies in it is one `git add` away from that.
fn outside(path: &Path) -> Result<()> {
    let repository = Path::new(env!("CARGO_MANIFEST_DIR")).canonicalize()?;
    let path = path.canonicalize()?;
    if path.starts_with(repository) || path.ancestors().any(|p| p.join(".git").exists()) {
        return Err("Keep the key and password file outside Git repositories.".into());
    }
    Ok(())
}

fn keygen(folder: &Path, password: Zeroizing<String>) -> Result<()> {
    fs::create_dir_all(folder)?;
    outside(folder)?;
    let (key, public) = (folder.join(SECRET), folder.join(PUBLIC));
    if key.exists() || public.exists() {
        return Err("There is a key in this folder already. It was not touched.".into());
    }
    let pair =
        KeyPair::generate_encrypted_keypair(KeyAlgorithm::Ed25519, Some(password.to_string()))?;
    let text = pair.sk.to_box(Some("floe update key, secret"))?.to_string();
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut public_file = fs::File::create_new(&public)?;
    std::io::Write::write_all(&mut options.open(&key)?, text.as_bytes())?;
    std::io::Write::write_all(&mut public_file, (pair.pk.to_base64() + "\n").as_bytes())?;
    eprintln!("Secret key: {}", key.display());
    eprintln!(
        "Keep a copy of it offline. Without it, installed copies can never be updated again."
    );
    eprintln!("Put this line into packaging/update/floe-update.pub:");
    println!("{}", pair.pk.to_base64());
    Ok(())
}

fn secret(path: &Path, password: Zeroizing<String>) -> Result<SecretKey> {
    outside(path)?;
    let bytes = Zeroizing::new(floe::storage::read(path, LIMIT)?);
    Ok(SecretKeyBox::from_string(std::str::from_utf8(&bytes)?)?
        .into_secret_key(Some(password.to_string()))?)
}

fn publish_file(path: &Path, contents: &str) -> Result<()> {
    use std::io::Write;
    let mut staged = tempfile::NamedTempFile::new_in(path.parent().ok_or("Missing folder")?)?;
    staged.write_all(contents.as_bytes())?;
    staged.persist(path)?;
    Ok(())
}

/// A version is consumed even if the signing process subsequently stops.
fn reserve(ledger: &Path, files: &[File]) -> Result<()> {
    let mut entry = fs::File::create_new(ledger)
        .map_err(|_| "Cannot reserve this version. Never sign a version twice.")?;
    serde_json::to_writer(&mut entry, files)?;
    entry.sync_all()?;
    Ok(())
}

/// Production entry point. The list is made from the exact bytes inspected
/// before the signing credential is read, never from a second directory scan.
fn inspect(dist: &Path, version: &Version) -> Result<Vec<File>> {
    let files = describe(dist, version)?;
    for file in &files {
        let (arch, pin) = match file.target.as_str() {
            "macos-arm64" => ("arm64", "FLOE_MAC_ARM64_SHA256"),
            "macos-x64" => ("x86_64", "FLOE_MAC_X64_SHA256"),
            _ => {
                return Err(
                    "Windows update distribution is disabled. Remove setups from dist.".into(),
                )
            }
        };
        if !cfg!(target_os = "macos") {
            return Err("Inspect and sign Mac archives on macOS.".into());
        }
        let approved =
            std::env::var(pin).map_err(|_| format!("Missing trusted digest in {pin}."))?;
        if !file.sha256.eq_ignore_ascii_case(&approved) {
            return Err("Artifact differs from the approved build.".into());
        }
        let private = tempfile::tempdir()?;
        let archive = private.path().join("update.zip");
        let mut input = floe::storage::open_regular(&dist.join(&file.name), LARGEST)?;
        std::io::copy(&mut input, &mut fs::File::create_new(&archive)?)?;
        file.matches(&mut floe::storage::open_regular(&archive, LARGEST)?)
            .map_err(|_| "Artifact changed before inspection.")?;
        let status = Command::new("/bin/sh")
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .env_clear()
            .env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")
            .env("FLOE_RELEASE_COMMIT", std::env::var("FLOE_RELEASE_COMMIT")?)
            .env("FLOE_MAC_TEAM", std::env::var("FLOE_MAC_TEAM")?)
            .args([
                "tools/macos-update.sh",
                "--verify",
                arch,
                &version.to_string(),
            ])
            .arg(&archive)
            .stdout(std::process::Stdio::null())
            .status()?;
        if !status.success() {
            return Err(
                "Mac artifact identity, architecture, version or provenance check failed.".into(),
            );
        }
    }
    Ok(files)
}

fn describe(dist: &Path, version: &Version) -> Result<Vec<File>> {
    let mut files = Vec::new();
    for (target, ending) in FILES {
        let name = format!("floe-{version}-{ending}");
        match floe::storage::open_regular(&dist.join(&name), LARGEST) {
            Ok(mut file) => files.push(File::describe(target, &name, &mut file)?),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                eprintln!("No {name}. floe will not offer {version} on {target}.");
            }
            Err(e) => return Err(e.into()),
        }
    }
    if files.is_empty() {
        return Err(format!("There is nothing for {version} in {}.", dist.display()).into());
    }
    Ok(files)
}

#[cfg(test)]
fn sign(dist: &Path, version: &Version, key: &SecretKey, keys: &Keys) -> Result<Vec<PathBuf>> {
    sign_files(dist, version, key, keys, describe(dist, version)?)
}

fn sign_files(
    dist: &Path,
    version: &Version,
    key: &SecretKey,
    keys: &Keys,
    files: Vec<File>,
) -> Result<Vec<PathBuf>> {
    let list = Manifest::new(version, files).map_err(|e| format!("{e:?}"))?;
    let list = serde_json::to_string_pretty(&list)? + "\n";
    let about = format!("floe {version}");
    let signature = minisign::sign(None, key, list.as_bytes(), Some(&about), None)?;
    publish_file(&dist.join(MANIFEST), &list)?;
    publish_file(&dist.join(SIGNATURE), &signature.into_string())?;
    publish_file(&dist.join(SUMS), &checksums(&named(dist, version)?)?)?;
    // Signed with a key that floe does not know, the release would be of no use.
    verify(dist, version, keys)
}

/// Look at `dist` the way an installed floe will. Returns all that belongs to the release.
fn verify(dist: &Path, version: &Version, keys: &Keys) -> Result<Vec<PathBuf>> {
    if keys.is_empty() {
        return Err(
            "packaging/update/floe-update.pub has no key yet. See docs/releasing.md.".into(),
        );
    }
    let signature =
        String::from_utf8(floe::storage::read(&dist.join(SIGNATURE), SIGNATURE_LIMIT)?)?;
    let list = Manifest::open(
        keys,
        &floe::storage::read(&dist.join(MANIFEST), LIMIT)?,
        &signature,
    )
    .map_err(|e| format!("An installed floe would refuse this list: {e:?}"))?;
    if list.expires <= floe::update::manifest::now() {
        return Err("The signed release has expired.".into());
    }
    if list.version != version.to_string() {
        return Err(format!("The list is for {}, not for {version}.", list.version).into());
    }
    let mut files = named(dist, version)?;
    let mut verified = 0;
    for (target, ending) in FILES {
        let expected = format!("floe-{version}-{ending}");
        let path = dist.join(&expected);
        if files.contains(&path) {
            let file = list
                .files
                .iter()
                .find(|f| f.target == target && f.name == expected)
                .ok_or_else(|| format!("{expected} is not in the signed list."))?;
            file.matches(&mut floe::storage::open_regular(&path, LARGEST)?)
                .map_err(|_| format!("{expected} is not the file that was signed."))?;
            verified += 1;
        }
    }
    if verified == 0 || verified != list.files.len() {
        return Err("The signed list and the update files differ.".into());
    }
    if floe::storage::read(&dist.join(SUMS), LIMIT)? != checksums(&files)?.as_bytes() {
        return Err(format!("{SUMS} does not match the release files.").into());
    }
    files.extend([SUMS, MANIFEST, SIGNATURE].map(|name| dist.join(name)));
    Ok(files)
}

/// Only the four update artifacts and the disk images for manual installs.
fn named(dist: &Path, version: &Version) -> Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    let endings = FILES
        .into_iter()
        .map(|(_, ending)| ending)
        .chain(["macos-arm64.dmg", "macos-x86_64.dmg"]);
    for ending in endings {
        let path = dist.join(format!("floe-{version}-{ending}"));
        match fs::symlink_metadata(&path) {
            Ok(meta) if meta.is_file() && !floe::storage::linked(&meta) => files.push(path),
            Ok(_) => return Err("Expected a regular release file.".into()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
    }
    files.sort();
    Ok(files)
}

fn checksums(files: &[PathBuf]) -> Result<String> {
    files
        .iter()
        .map(|path| Ok(format!("{}  {}\n", sum(path)?, name(path)?)))
        .collect()
}

fn name(path: &Path) -> Result<&str> {
    let name = path.file_name().and_then(|n| n.to_str());
    Ok(name.ok_or("A file has a name that is not text.")?)
}

fn sum(path: &Path) -> Result<String> {
    let mut hash = Sha256::new();
    std::io::copy(&mut fs::File::open(path)?, &mut hash)?;
    Ok(hex(&hash.finalize()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn version() -> Version {
        Version::new(0, 3, 0)
    }

    /// A folder as it is before signing, with a file of another version in it.
    fn dist() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for (name, text) in [
            ("floe-0.3.0-macos-arm64.zip", "app"),
            ("floe-0.3.0-macos-arm64.dmg", "image"),
            ("floe-0.3.0-windows-x64-setup.exe", "setup"),
            ("floe-0.2.0-windows-x64-setup.exe", "old setup"),
        ] {
            fs::write(dir.path().join(name), text).unwrap();
        }
        dir
    }

    #[test]
    fn production_refuses_windows_artifacts_and_reused_versions() {
        let dir = dist();
        fs::remove_file(dir.path().join("floe-0.3.0-macos-arm64.zip")).unwrap();
        let failure = inspect(dir.path(), &version()).unwrap_err().to_string();
        assert!(failure.contains("Windows update distribution is disabled"));
        let ledger = dir.path().join("release.signed");
        reserve(&ledger, &describe(dir.path(), &version()).unwrap()).unwrap();
        assert!(reserve(&ledger, &[]).is_err());
        assert!(!dir.path().join(SIGNATURE).exists());
    }

    #[test]
    fn a_release_is_signed_and_floe_would_take_it() {
        let pair = KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519).unwrap();
        let keys = Keys::read(&pair.pk.to_base64());
        let dir = dist();
        let files = sign(dir.path(), &version(), &pair.sk, &keys).unwrap();
        let names: Vec<_> = files.iter().map(|p| name(p).unwrap()).collect();
        assert_eq!(
            names,
            [
                "floe-0.3.0-macos-arm64.dmg",
                "floe-0.3.0-macos-arm64.zip",
                "floe-0.3.0-windows-x64-setup.exe",
                SUMS,
                MANIFEST,
                SIGNATURE,
            ]
        );
        let sums = fs::read_to_string(dir.path().join(SUMS)).unwrap();
        assert_eq!(sums.lines().count(), 3);
        let list = fs::read(dir.path().join(MANIFEST)).unwrap();
        let signature = fs::read_to_string(dir.path().join(SIGNATURE)).unwrap();
        let list = Manifest::open(&keys, &list, &signature).unwrap();
        let offer = list.offer(&Version::new(0, 2, 0), "macos-arm64").unwrap();
        assert!(offer.url().ends_with("/v0.3.0/floe-0.3.0-macos-arm64.zip"));

        // A file that was built again after signing does not get out.
        fs::write(dir.path().join("floe-0.3.0-macos-arm64.zip"), "new app").unwrap();
        assert!(verify(dir.path(), &version(), &keys).is_err());
        assert!(verify(dir.path(), &Version::new(0, 2, 0), &keys).is_err());
    }

    #[test]
    fn review_password_files_stay_outside_the_repository() {
        let inside = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
        assert!(password_file(&inside).is_err());
    }

    #[test]
    fn review_blank_passwords_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("fixture");
        fs::write(&path, " \r\n").unwrap();
        assert!(password_file(&path).is_err());
    }

    #[test]
    fn review_rejects_a_release_output_link_without_changing_its_target() {
        let dir = dist();
        let other = dir.path().join("local");
        fs::write(&other, "unchanged").unwrap();
        fs::hard_link(&other, dir.path().join(MANIFEST)).unwrap();
        let pair = KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519).unwrap();
        let keys = Keys::read(&pair.pk.to_base64());
        let _ = sign(dir.path(), &version(), &pair.sk, &keys);
        assert_eq!(fs::read(other).unwrap(), b"unchanged");
    }

    #[test]
    fn review_uploads_only_known_release_artifacts() {
        let dir = dist();
        let extra = dir.path().join("floe-0.3.0-local.txt");
        fs::write(&extra, "local fixture").unwrap();
        let pair = KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519).unwrap();
        let keys = Keys::read(&pair.pk.to_base64());
        let files = sign(dir.path(), &version(), &pair.sk, &keys).unwrap();
        assert!(!files.contains(&extra));
        assert!(!fs::read_to_string(dir.path().join(SUMS))
            .unwrap()
            .contains("local.txt"));
    }

    #[test]
    fn review_checksums_cannot_add_unverified_lines_to_a_draft() {
        let dir = dist();
        let pair = KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519).unwrap();
        let keys = Keys::read(&pair.pk.to_base64());
        sign(dir.path(), &version(), &pair.sk, &keys).unwrap();
        let path = dir.path().join(SUMS);
        let mut sums = fs::read_to_string(&path).unwrap();
        sums.push_str("unexpected extra line\n");
        fs::write(path, sums).unwrap();
        assert!(verify(dir.path(), &version(), &keys).is_err());
    }

    #[test]
    fn review_a_missing_signed_target_cannot_be_added_by_checksum_alone() {
        let dir = dist();
        let pair = KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519).unwrap();
        let keys = Keys::read(&pair.pk.to_base64());
        sign(dir.path(), &version(), &pair.sk, &keys).unwrap();
        let extra = dir.path().join("floe-0.3.0-windows-arm64-setup.exe");
        fs::write(&extra, "unsigned fixture").unwrap();
        let path = dir.path().join(SUMS);
        let mut sums = fs::read_to_string(&path).unwrap();
        sums.push_str(&format!(
            "{}  {}\n",
            sum(&extra).unwrap(),
            name(&extra).unwrap()
        ));
        fs::write(path, sums).unwrap();
        assert!(verify(dir.path(), &version(), &keys).is_err());
    }

    #[test]
    fn a_key_that_floe_does_not_know_signs_nothing() {
        let pair = || KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519).unwrap();
        let other = Keys::read(&pair().pk.to_base64());
        assert!(sign(dist().path(), &version(), &pair().sk, &other).is_err());
        assert!(sign(dist().path(), &version(), &pair().sk, &Keys::read("")).is_err());
        let keys = Keys::read(&pair().pk.to_base64());
        assert!(sign(dist().path(), &Version::new(0, 4, 0), &pair().sk, &keys).is_err());
    }

    #[test]
    fn the_secret_key_stays_out_of_the_repository_and_behind_its_password() {
        let inside = Path::new(env!("CARGO_MANIFEST_DIR")).join("packaging/update");
        let pass = || Zeroizing::new("a password".into());
        assert!(keygen(&inside, pass()).is_err());
        assert!(!inside.join(SECRET).exists());

        let dir = tempfile::tempdir().unwrap();
        keygen(dir.path(), pass()).unwrap();
        let path = dir.path().join(SECRET);
        assert!(secret(&path, Zeroizing::new("another".into())).is_err());
        let key = secret(&path, pass()).unwrap();
        let keys = Keys::read(&fs::read_to_string(dir.path().join(PUBLIC)).unwrap());
        assert!(!sign(dist().path(), &version(), &key, &keys)
            .unwrap()
            .is_empty());
        // The one that is there is never written over.
        let before = fs::read(&path).unwrap();
        assert!(keygen(dir.path(), pass()).is_err());
        assert_eq!(fs::read(&path).unwrap(), before);
    }
}
