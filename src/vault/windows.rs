//! Run on an MTA worker with the owning floe window as parent.
#[path = "account.rs"]
mod account;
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
            let _ = tx.send(outcome.ok());
        })
        .map_err(|_| Error::Denied)?;
        let status = auth.wait_for_reply(rx).inspect_err(|_| {
            let _ = op.Cancel();
        })?;
        let ok = consent(status, || {
            account::verify(auth.hwnd as usize, &HSTRING::from(reason))
        });
        auth.check(AUTH_WINDOW)?;
        ok.then_some(()).ok_or(Error::Denied)
    }
}

fn consent(status: Option<UserConsentVerificationResult>, fallback: impl FnOnce() -> bool) -> bool {
    match status {
        Some(UserConsentVerificationResult::Verified) => true,
        Some(s) if account::needs_password(s) => fallback(),
        _ => false,
    }
}

#[test]
fn only_verified_or_successful_missing_enrollment_fallback_releases_a_key() {
    use UserConsentVerificationResult as Status;
    for status in [
        None,
        Some(Status::DeviceBusy),
        Some(Status::DisabledByPolicy),
        Some(Status::Canceled),
        Some(Status::RetriesExhausted),
        Some(Status(-1)),
    ] {
        assert!(!consent(status, || panic!("unexpected fallback")));
    }
    assert!(consent(Some(Status::Verified), || panic!(
        "unexpected fallback"
    )));
    for status in [Status::DeviceNotPresent, Status::NotConfiguredForUser] {
        assert!(consent(Some(status), || true));
        assert!(!consent(Some(status), || false));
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
        auth.check(AUTH_WINDOW)?;
        Ok(key)
    }
}

/// Run only from the local Windows desktop with tools/test-vault-hello.ps1.
/// Exercises the real owning-window interop. No vault or key access.
#[test]
#[ignore = "requires a human to approve and then cancel on the Windows desktop"]
fn interactive_consent() {
    use std::{ptr::null_mut, thread, time::Duration};
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    assert_eq!(
        std::env::var("FLOE_INTERACTIVE_CONSENT").as_deref(),
        Ok("approve-then-cancel")
    );
    let vault = super::Vault::for_container(None).unwrap();
    // SAFETY: the owner and message loop live on this thread through both
    // synchronous worker joins. The built-in STATIC class needs no callback.
    unsafe {
        let owner = CreateWindowExW(
            0,
            windows_sys::w!("STATIC"),
            windows_sys::w!("floe vault verification test"),
            WS_OVERLAPPEDWINDOW | WS_VISIBLE,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            440,
            160,
            null_mut(),
            null_mut(),
            null_mut(),
            std::ptr::null(),
        );
        assert!(!owner.is_null());
        for (message, expected) in [
            ("Approve this floe test", true),
            ("Cancel this floe test", false),
        ] {
            let gesture = vault.user_gesture(owner as isize);
            println!("{message}");
            let worker = thread::spawn(move || Native.hello(message, &gesture));
            let mut event = MSG::default();
            while !worker.is_finished() {
                while PeekMessageW(&mut event, null_mut(), 0, 0, PM_REMOVE) != 0 {
                    TranslateMessage(&event);
                    DispatchMessageW(&event);
                }
                thread::sleep(Duration::from_millis(10));
            }
            assert!(IsWindow(owner) != 0);
            assert_eq!(
                worker.join().unwrap(),
                if expected { Ok(()) } else { Err(Error::Denied) }
            );
        }
        DestroyWindow(owner);
    }
}
