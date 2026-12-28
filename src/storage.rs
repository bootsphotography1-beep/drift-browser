//! Private app files. Never follow a link at the file being opened, and
//! publish a completed temporary file in the destination directory.
use std::{
    fs,
    io::{self, Read, Write},
    path::Path,
};

pub fn linked(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // FILE_ATTRIBUTE_REPARSE_POINT includes junctions.
        if meta.file_attributes() & 0x400 != 0 {
            return true;
        }
    }
    meta.is_symlink()
}

pub fn directory(parent: &Path) -> io::Result<()> {
    let mut options = fs::DirBuilder::new();
    options.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        options.mode(0o700);
    }
    options.create(parent)?;
    let meta = fs::symlink_metadata(parent)?;
    if linked(&meta) || !meta.is_dir() {
        return Err(io::Error::other("Expected an application directory"));
    }
    Ok(())
}

pub fn open_regular(path: &Path, limit: u64) -> io::Result<fs::File> {
    let check = |meta: fs::Metadata| {
        if linked(&meta) || !meta.is_file() || meta.len() > limit {
            return Err(io::Error::other("Expected a bounded regular file"));
        }
        Ok(())
    };
    check(fs::symlink_metadata(path)?)?;
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(0x00200000); // FILE_FLAG_OPEN_REPARSE_POINT
    }
    let file = options.open(path)?;
    check(file.metadata()?)?;
    Ok(file)
}

pub fn read(path: &Path, limit: u64) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    open_regular(path, limit)?
        .take(limit.saturating_add(1))
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(io::Error::other("File too large"));
    }
    Ok(bytes)
}

pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::other("Missing storage directory"))?;
    directory(parent)?;
    let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
    tmp.write_all(bytes)?;
    tmp.persist(path).map_err(|e| e.error)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn failed_publish_cleans_up_and_bounded_reads_reject_directories() {
        let temp = tempfile::tempdir().unwrap();
        let folder = temp.path().join("target");
        fs::create_dir(&folder).unwrap();
        assert!(write_atomic(&folder, b"private").is_err());
        assert_eq!(temp.path().read_dir().unwrap().count(), 1);
        assert!(read(&folder, 32).is_err());
        let path = folder.join("state");
        write_atomic(&path, b"fixture").unwrap();
        assert!(read(&path, 6).is_err());
        assert_eq!(read(&path, 7).unwrap(), b"fixture");
    }
}
