//! Match keyring's native encoding, but keep Windows credentials local to
//! this user's account on this computer, including site and Canvas secrets.
use keyring::Entry;
use std::io;

#[cfg(target_os = "macos")]
pub fn store_secret(entry: &Entry, secret: &mut [u8]) -> io::Result<()> {
    entry
        .set_secret(secret)
        .map_err(|_| io::ErrorKind::PermissionDenied.into())
}

#[cfg(windows)]
pub fn store_secret(entry: &Entry, secret: &mut [u8]) -> io::Result<()> {
    use windows_sys::Win32::Security::Credentials::{
        CredWriteW, CREDENTIALW, CRED_MAX_CREDENTIAL_BLOB_SIZE, CRED_PERSIST_LOCAL_MACHINE,
        CRED_TYPE_GENERIC,
    };
    let Some(native) = entry
        .get_credential()
        .downcast_ref::<keyring::windows::WinCredential>()
    else {
        // Also support the in-memory test backend.
        if entry.get_credential().is::<keyring::mock::MockCredential>() {
            return entry.set_secret(secret).map_err(io::Error::other);
        }
        return Err(io::ErrorKind::Unsupported.into());
    };
    if secret.len() > CRED_MAX_CREDENTIAL_BLOB_SIZE as usize {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<_>>();
    let mut target = wide(&native.target_name);
    let mut account = wide(&native.username);
    let credential = CREDENTIALW {
        Type: CRED_TYPE_GENERIC,
        TargetName: target.as_mut_ptr(),
        UserName: account.as_mut_ptr(),
        CredentialBlobSize: secret.len() as u32,
        CredentialBlob: secret.as_mut_ptr(),
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        ..Default::default()
    };
    // SAFETY: both NUL-terminated strings and the sized buffer are live
    // throughout the synchronous call. CredWriteW copies their contents.
    if unsafe { CredWriteW(&credential, 0) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

pub fn store_password(entry: &Entry, password: &str) -> io::Result<()> {
    #[cfg(windows)]
    let bytes = password
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect::<Vec<_>>();
    #[cfg(target_os = "macos")]
    let bytes = password.as_bytes().to_vec();
    store_secret(entry, &mut zeroize::Zeroizing::new(bytes))
}

/// Older Canvas versions used keyring's roaming default. Change persistence
/// in place on use, preserving the current blob even if a refresh races a save.
#[cfg(windows)]
pub fn keep_local(entry: &Entry) -> io::Result<()> {
    use windows_sys::Win32::Security::Credentials::{
        CredFree, CredReadW, CredWriteW, CRED_PERSIST_LOCAL_MACHINE, CRED_PRESERVE_CREDENTIAL_BLOB,
        CRED_TYPE_GENERIC,
    };
    let Some(native) = entry
        .get_credential()
        .downcast_ref::<keyring::windows::WinCredential>()
    else {
        return Ok(());
    };
    let target = native
        .target_name
        .encode_utf16()
        .chain([0])
        .collect::<Vec<_>>();
    let mut ptr = std::ptr::null_mut();
    // SAFETY: the target is NUL terminated. Read only the persistence field,
    // copy the record for CredWriteW and free the original exactly once.
    unsafe {
        if CredReadW(target.as_ptr(), CRED_TYPE_GENERIC, 0, &mut ptr) == 0 {
            return Err(io::Error::last_os_error());
        }
        let mut record = *ptr;
        let mut result = Ok(());
        if record.Persist != CRED_PERSIST_LOCAL_MACHINE {
            record.Persist = CRED_PERSIST_LOCAL_MACHINE;
            record.CredentialBlob = std::ptr::null_mut();
            record.CredentialBlobSize = 0;
            if CredWriteW(&record, CRED_PRESERVE_CREDENTIAL_BLOB) == 0 {
                result = Err(io::Error::last_os_error());
            }
        }
        CredFree(ptr.cast());
        result
    }
}

/// The macOS backend of keyring 3 discards SecKeychainItemDelete's status.
/// Require confirmed absence before forgetting the last reference to an item.
pub fn delete(entry: &Entry) -> keyring::Result<()> {
    match entry.delete_credential() {
        Err(keyring::Error::NoEntry) => return Ok(()),
        Err(e) => return Err(e),
        Ok(()) => (),
    }
    #[cfg(target_os = "macos")]
    if let Some(native) = entry
        .get_credential()
        .downcast_ref::<keyring::macos::MacCredential>()
    {
        match native.get_credential() {
            Err(keyring::Error::NoEntry) => (),
            Err(e) => return Err(e),
            Ok(_) => {
                return Err(keyring::Error::PlatformFailure(Box::new(io::Error::other(
                    "Keychain did not confirm removal",
                ))))
            }
        }
    }
    Ok(())
}
