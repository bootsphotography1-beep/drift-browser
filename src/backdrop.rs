//! The picture somebody chose as their own background. The chrome shrinks it and
//! drops what the camera wrote into the file. One copy is kept beside the
//! preferences, so the original can be moved or deleted.
use base64::prelude::*;
use std::{
    fs, io,
    path::Path,
    time::{Duration, UNIX_EPOCH},
};

const FILE_NAME: &str = "background.image";
/// The chrome sends at most 2560 pixels on the long side, far below this.
pub const LIMIT: usize = 16 * 1024 * 1024;

/// The bytes decide what a file is, not its name.
fn mime(bytes: &[u8]) -> Option<&'static str> {
    Some(match bytes {
        [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, ..] => "image/png",
        [0xff, 0xd8, 0xff, ..] => "image/jpeg",
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => "image/webp",
        _ => return None,
    })
}

/// Keeps a picture, given in base64, in place of the one before.
pub fn save(folder: &Path, data: &str) -> io::Result<()> {
    let refuse = |why| Err(io::Error::new(io::ErrorKind::InvalidData, why));
    if data.is_empty() || data.len() > LIMIT.div_ceil(3) * 4 {
        return refuse("The picture is too large");
    }
    let Ok(bytes) = BASE64_STANDARD.decode(data) else {
        return refuse("The picture did not arrive in one piece");
    };
    if bytes.len() > LIMIT {
        return refuse("The picture is too large");
    }
    if mime(&bytes).is_none() {
        return refuse("This is not a picture");
    }
    crate::storage::write_atomic(&folder.join(FILE_NAME), &bytes)
}

/// The picture as a `data:` URL, if there is one that can be shown.
pub fn load(folder: &Path) -> Option<String> {
    let path = folder.join(FILE_NAME);
    let bytes = crate::storage::read(&path, LIMIT as u64).ok()?;
    let mime = mime(&bytes)?;
    Some(format!(
        "data:{mime};base64,{}",
        BASE64_STANDARD.encode(bytes)
    ))
}

/// When it was saved, in milliseconds. A new picture has a new number.
pub fn stamp(folder: &Path) -> Option<u64> {
    let meta = fs::symlink_metadata(folder.join(FILE_NAME)).ok()?;
    if !meta.file_type().is_file() {
        return None;
    }
    let at = meta.modified().ok()?;
    let since: Duration = at.duration_since(UNIX_EPOCH).unwrap_or_default();
    Some(since.as_millis() as u64)
}

pub fn remove(folder: &Path) -> io::Result<()> {
    match fs::remove_file(folder.join(FILE_NAME)) {
        Err(err) if err.kind() != io::ErrorKind::NotFound => Err(err),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    struct Folder(PathBuf);
    impl Folder {
        fn new(name: &str) -> Self {
            let name = format!("floe-backdrop-{name}-{}", std::process::id());
            Self(std::env::temp_dir().join(name))
        }
    }
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    fn png(rest: &[u8]) -> String {
        BASE64_STANDARD.encode([&b"\x89PNG\r\n\x1a\n"[..], rest].concat())
    }

    #[test]
    fn a_picture_is_kept_replaced_and_removed() {
        let dir = Folder::new("kept");
        assert_eq!((load(&dir.0), stamp(&dir.0)), (None, None));
        for data in [png(b"one"), png(b"two")] {
            save(&dir.0, &data).unwrap();
            let url = load(&dir.0).unwrap();
            assert_eq!(url, format!("data:image/png;base64,{data}"));
            assert!(stamp(&dir.0).is_some());
        }
        // One file, and nothing left of how it was written.
        assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 1);
        remove(&dir.0).unwrap();
        remove(&dir.0).unwrap();
        assert_eq!((load(&dir.0), stamp(&dir.0)), (None, None));
    }

    #[test]
    fn anything_else_is_refused_and_keeps_the_last_picture() {
        let dir = Folder::new("refused");
        save(&dir.0, &png(b"good")).unwrap();
        let before = load(&dir.0);
        let page = BASE64_STANDARD.encode("<svg onload=alert(1)>");
        let huge = "A".repeat(LIMIT / 3 * 4 + 8);
        let short_png = BASE64_STANDARD.encode(b"\x89PNG");
        for bad in [
            "",
            "not base64!",
            page.as_str(),
            huge.as_str(),
            short_png.as_str(),
        ] {
            assert!(save(&dir.0, bad).is_err());
        }
        assert_eq!(load(&dir.0), before);
    }

    #[test]
    fn jpeg_and_webp_are_accepted_and_directory_is_ignored() {
        let dir = Folder::new("formats");
        let jpeg = BASE64_STANDARD.encode(b"\xff\xd8\xff\xe0test");
        save(&dir.0, &jpeg).unwrap();
        assert_eq!(
            load(&dir.0).unwrap(),
            format!("data:image/jpeg;base64,{jpeg}")
        );
        let webp = BASE64_STANDARD.encode(b"RIFF\x00\x00\x00\x00WEBPvp8 ");
        save(&dir.0, &webp).unwrap();
        assert_eq!(
            load(&dir.0).unwrap(),
            format!("data:image/webp;base64,{webp}")
        );
        assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 1);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::symlink_metadata(dir.0.join(FILE_NAME))
                .unwrap()
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o600);
        }

        let dir_only = Folder::new("dir");
        fs::create_dir_all(dir_only.0.join(FILE_NAME)).unwrap();
        assert_eq!((load(&dir_only.0), stamp(&dir_only.0)), (None, None));
    }

    #[cfg(unix)]
    #[test]
    fn load_and_stamp_refuse_symlinks() {
        let dir = Folder::new("symlink");
        fs::create_dir_all(&dir.0).unwrap();
        let real = dir.0.join("real.png");
        fs::write(&real, b"\x89PNG\r\n\x1a\ndata").unwrap();
        std::os::unix::fs::symlink(&real, dir.0.join(FILE_NAME)).unwrap();
        assert_eq!((load(&dir.0), stamp(&dir.0)), (None, None));
    }
}
