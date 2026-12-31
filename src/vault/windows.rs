//! Run on an MTA worker with the owning floe window as parent.
use super::{
    crypto::{new_key, Key},
    Error, Gesture, Keystore, Result, AUTH_WINDOW,
};
use std::sync::mpsc;
use windows::{
    core::{factory, HSTRING},
    Security::Credentials::UI::{UserConsentVerificationResult, UserConsentVerifier},
    Win32::{
        Foundation::HWND,
        System::WinRT::{
            IUserConsentVerifierInterop, RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED,
        },
        UI::WindowsAndMessaging::GetWindowThreadProcessId,
    },
};
use windows_sys::Win32::Security::Credentials::{
    CredFree, CredReadW, CredWriteW, CREDENTIALW, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC,
};
use zeroize::Zeroize;

pub(super) struct Native;

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: created only after successful RoInitialize on this thread.
        unsafe { RoUninitialize() }
    }
}

impl Native {
    fn hello(&self, reason: &str, auth: &Gesture) -> Result<()> {
        let owner = HWND(auth.hwnd as _);
        let mut pid = 0;
        // SAFETY: pid is writable and an invalid HWND fails this check.
        unsafe {
            GetWindowThreadProcessId(owner, Some(&mut pid));
        }
        if pid != std::process::id() {
            return Err(Error::Denied);
        }
        // SAFETY: balanced by Apartment, never switch an STA's mode.
        unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.map_err(|_| Error::Unavailable)?;
        let _apartment = Apartment;
        let verifier = factory::<UserConsentVerifier, IUserConsentVerifierInterop>()
            .map_err(|_| Error::Unavailable)?;
        // SAFETY: use the desktop interop interface and this process's HWND.
        let op: windows_future::IAsyncOperation<UserConsentVerificationResult> =
            unsafe { verifier.RequestVerificationForWindowAsync(owner, &HSTRING::from(reason)) }
                .map_err(|_| Error::Denied)?;
        let (tx, rx) = mpsc::sync_channel(1);
        op.when(move |outcome| {
            let _ = tx.send(matches!(
                outcome,
                Ok(UserConsentVerificationResult::Verified)
            ));
        })
        .map_err(|_| Error::Denied)?;
        if let Err(error) = auth.wait_for_auth(rx) {
            let _ = op.Cancel();
            return Err(error);
        }
        Ok(())
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

impl Keystore for Native {
    fn discard_unpublished(&self, name: &str) {
        // SAFETY: fresh, never published UUID and live NUL-terminated name.
        unsafe {
            windows_sys::Win32::Security::Credentials::CredDeleteW(
                wide(name).as_ptr(),
                CRED_TYPE_GENERIC,
                0,
            );
        }
    }
    fn create(&self, name: &str, auth: &Gesture) -> Result<Key> {
        self.hello("Create a local floe vault", auth)?;
        let mut key = new_key()?;
        let mut target = wide(name);
        let mut user = wide("floe");
        let cred = CREDENTIALW {
            Type: CRED_TYPE_GENERIC,
            TargetName: target.as_mut_ptr(),
            UserName: user.as_mut_ptr(),
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            CredentialBlobSize: key.len() as u32,
            CredentialBlob: key.as_mut_ptr(),
            ..Default::default()
        };
        // SAFETY: CredWriteW copies the live, NUL-terminated names and key.
        auth.check(AUTH_WINDOW)?;
        if unsafe { CredWriteW(&cred, 0) } == 0 {
            return Err(Error::Unavailable);
        }
        Ok(key)
    }

    fn load(&self, name: &str, reason: &str, auth: &Gesture) -> Result<Key> {
        self.hello(reason, auth)?;
        let target = wide(name);
        let mut raw = std::ptr::null_mut();
        let mut key = Key::default();
        // SAFETY: CredReadW supplies a single allocation with a sized writable
        // blob. Wipe the borrowed blob before freeing the allocation once.
        unsafe {
            auth.check(AUTH_WINDOW)?;
            if CredReadW(target.as_ptr(), CRED_TYPE_GENERIC, 0, &mut raw) == 0 || raw.is_null() {
                return Err(Error::Unavailable);
            }
            let cred = &*raw;
            let mut valid = false;
            if !cred.CredentialBlob.is_null() {
                let bytes = std::slice::from_raw_parts_mut(
                    cred.CredentialBlob,
                    cred.CredentialBlobSize as usize,
                );
                valid = bytes.len() == key.len() && cred.Persist == CRED_PERSIST_LOCAL_MACHINE;
                if valid {
                    key.copy_from_slice(bytes);
                }
                bytes.zeroize();
            }
            CredFree(raw.cast());
            if !valid {
                return Err(Error::Corrupt);
            }
        }
        Ok(key)
    }
}
