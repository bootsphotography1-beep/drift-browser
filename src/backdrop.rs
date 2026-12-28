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
        [0x89, b'P', b'N', b'G', ..] => "image/png",
        [0xff, 0xd8, 0xff, ..] => "image/jpeg",
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => "image/webp",
        _ => return None,
    })
}

/// Keeps a picture, given in base64, in place of the one before.
pub fn save(folder: &Path, data: &str) -> io::Result<()> {
    let refuse = |why| Err(io::Error::new(io::ErrorKind::InvalidData, why));
    if data.len() / 4 * 3 > LIMIT {
        return refuse("The picture is too large");
    }
    let Ok(bytes) = BASE64_STANDARD.decode(data) else {
        return refuse("The picture did not arrive in one piece");
    };
    if mime(&bytes).is_none() {
        return refuse("This is not a picture");
    }
    fs::create_dir_all(folder)?;
    let tmp = folder.join(format!("{FILE_NAME}.tmp"));
    fs::write(&tmp, &bytes)?;
    fs::rename(&tmp, folder.join(FILE_NAME))
}

/// The picture as a `data:` URL, if there is one that can be shown.
pub fn load(folder: &Path) -> Option<String> {
    let path = folder.join(FILE_NAME);
    if fs::metadata(&path).ok()?.len() > LIMIT as u64 {
        return None;
    }
    let bytes = fs::read(path).ok()?;
    let mime = mime(&bytes)?;
    Some(format!(
        "data:{mime};base64,{}",
        BASE64_STANDARD.encode(bytes)
    ))
}

/// When it was saved, in milliseconds. A new picture has a new number.
pub fn stamp(folder: &Path) -> Option<u64> {
    let at = fs::metadata(folder.join(FILE_NAME)).ok()?.modified().ok()?;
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
        for bad in ["", "not base64!", page.as_str(), huge.as_str()] {
            assert!(save(&dir.0, bad).is_err());
        }
        assert_eq!(load(&dir.0), before);
    }
}
