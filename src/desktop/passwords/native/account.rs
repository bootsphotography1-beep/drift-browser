//! Windows Hello already offers PIN. When no enrolled method is available,
//! ask Windows Security for the current account on the secure desktop.
use std::ptr::{null, null_mut};
use windows::{core::HSTRING, Security::Credentials::UI::UserConsentVerificationResult as Consent};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE},
    Security::{
        Credentials::*, EqualSid, GetTokenInformation, LogonUserW, TokenUser,
        LOGON32_LOGON_INTERACTIVE, LOGON32_PROVIDER_DEFAULT, SECURITY_MAX_SID_SIZE, TOKEN_USER,
    },
    System::Com::CoTaskMemFree,
};
use zeroize::{Zeroize, Zeroizing};

pub(super) fn needs_password(status: Consent) -> bool {
    // Never override a cancellation, policy restriction or unexpected error.
    matches!(
        status,
        Consent::DeviceNotPresent | Consent::NotConfiguredForUser | Consent::RetriesExhausted
    )
}

pub(super) fn verify(parent: usize, reason: &HSTRING) -> bool {
    let info = CREDUI_INFOW {
        cbSize: size_of::<CREDUI_INFOW>() as u32,
        hwndParent: parent as _,
        pszCaptionText: windows_sys::w!("floe"),
        pszMessageText: reason.as_ptr(),
        ..Default::default()
    };
    let mut packed = null_mut();
    let mut size = 0;
    let mut package = 0;
    // No save checkbox, app-owned text field or IPC. Wipe both the COM
    // allocation and unpacked UTF-16 buffers before returning.
    unsafe {
        let status = CredUIPromptForWindowsCredentialsW(
            &info,
            0,
            &mut package,
            null(),
            0,
            &mut packed,
            &mut size,
            null_mut(),
            CREDUIWIN_ENUMERATE_CURRENT_USER | CREDUIWIN_SECURE_PROMPT,
        );
        if packed.is_null() {
            return false;
        }
        let mut user = Zeroizing::new([0u16; 514]);
        let mut domain = Zeroizing::new([0u16; 256]);
        let mut password = Zeroizing::new([0u16; 513]);
        let unpacked = status == 0
            && CredUnPackAuthenticationBufferW(
                CRED_PACK_PROTECTED_CREDENTIALS,
                packed,
                size,
                user.as_mut_ptr(),
                &mut (user.len() as u32),
                domain.as_mut_ptr(),
                &mut (domain.len() as u32),
                password.as_mut_ptr(),
                &mut (password.len() as u32),
            ) != 0;
        std::slice::from_raw_parts_mut(packed.cast::<u8>(), size as usize).zeroize();
        CoTaskMemFree(packed);
        if !unpacked || password[0] == 0 {
            return false;
        }
        let mut token = null_mut();
        let domain = if domain[0] == 0 {
            null()
        } else {
            domain.as_ptr()
        };
        if LogonUserW(
            user.as_ptr(),
            domain,
            password.as_ptr(),
            LOGON32_LOGON_INTERACTIVE,
            LOGON32_PROVIDER_DEFAULT,
            &mut token,
        ) == 0
        {
            return false;
        }
        let verified = same_user(token);
        CloseHandle(token);
        verified
    }
}

// The chooser is not proof of identity. Compare the authenticated SID with
// the process token, never a display name or the caller's environment.
fn same_user(token: HANDLE) -> bool {
    #[repr(C)]
    #[derive(Default)]
    struct User {
        info: TOKEN_USER,
        sid: [u32; (SECURITY_MAX_SID_SIZE / 4) as usize],
    }
    let mut current = User::default();
    let mut candidate = User::default();
    let read = |handle, user: &mut User| unsafe {
        GetTokenInformation(
            handle,
            TokenUser,
            std::ptr::from_mut(user).cast(),
            size_of::<User>() as u32,
            &mut 0,
        ) != 0
    };
    // GetCurrentProcessToken() is the non-owning pseudo-handle -4.
    read(-4isize as HANDLE, &mut current)
        && read(token, &mut candidate)
        && unsafe { EqualSid(current.info.User.Sid, candidate.info.User.Sid) != 0 }
}

#[test]
fn fallback_requires_unavailable_or_exhausted_hello() {
    for status in [
        Consent::DeviceNotPresent,
        Consent::NotConfiguredForUser,
        Consent::RetriesExhausted,
    ] {
        assert!(needs_password(status));
    }
    for status in [
        Consent::Canceled,
        Consent::DisabledByPolicy,
        Consent::DeviceBusy,
        Consent::Verified,
        Consent(-1),
    ] {
        assert!(!needs_password(status));
    }
    assert!(same_user(-4isize as HANDLE));
    assert!(!same_user(null_mut()));
}
