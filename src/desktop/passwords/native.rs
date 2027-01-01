use super::super::{Result, Window};

#[cfg(windows)]
#[path = "../../vault/account.rs"]
mod account;

#[cfg(windows)]
pub type Prompt = windows_future::IAsyncOperation<
    windows::Security::Credentials::UI::UserConsentVerificationResult,
>;

#[cfg(windows)]
pub fn verify(
    window: &Window,
    reason: &str,
    done: impl Fn(bool) + Send + 'static,
) -> Result<Prompt> {
    use tao::platform::windows::WindowExtWindows;
    use windows::{
        core::{factory, HSTRING},
        Security::Credentials::UI::{UserConsentVerificationResult, UserConsentVerifier},
        Win32::{Foundation::HWND, System::WinRT::IUserConsentVerifierInterop},
    };
    // Desktop apps must parent Hello to their own HWND. Windows chooses the
    // enrolled biometric or PIN. Never treat missing enrollment as consent.
    let verifier = factory::<UserConsentVerifier, IUserConsentVerifierInterop>()?;
    let prompt: Prompt = unsafe {
        verifier
            .RequestVerificationForWindowAsync(HWND(window.hwnd() as _), &HSTRING::from(reason))?
    };
    let parent = window.hwnd() as usize;
    let message = HSTRING::from(reason);
    prompt.when(move |result| {
        let verified = match result {
            Ok(UserConsentVerificationResult::Verified) => true,
            Ok(status) if account::needs_password(status) => account::verify(parent, &message),
            _ => false,
        };
        done(verified)
    })?;
    Ok(prompt)
}

#[cfg(target_os = "macos")]
pub type Prompt = objc2::rc::Retained<objc2_local_authentication::LAContext>;

#[cfg(target_os = "macos")]
pub fn verify(_: &Window, reason: &str, done: impl Fn(bool) + Send + 'static) -> Result<Prompt> {
    use objc2_foundation::{NSError, NSString};
    use objc2_local_authentication::{LAContext, LAPolicy};
    // One context per gesture. This policy offers Touch ID with the macOS
    // account password fallback, including during biometric lockout.
    let reply = block2::RcBlock::new(move |ok: objc2::runtime::Bool, e: *mut NSError| {
        done(ok.as_bool() && e.is_null())
    });
    unsafe {
        let context = LAContext::new();
        context.evaluatePolicy_localizedReason_reply(
            LAPolicy::DeviceOwnerAuthentication,
            &NSString::from_str(reason),
            &reply,
        );
        Ok(context)
    }
}

#[cfg(windows)]
pub fn copy(password: &str) -> Result<()> {
    use windows::ApplicationModel::DataTransfer::{
        Clipboard, ClipboardContentOptions, DataPackage,
    };
    let data = DataPackage::new()?;
    data.SetText(&password.into())?;
    let options = ClipboardContentOptions::new()?;
    options.SetIsAllowedInHistory(false)?;
    options.SetIsRoamable(false)?;
    if !Clipboard::SetContentWithOptions(&data, &options)? {
        return Err("Clipboard unavailable".into());
    }
    Ok(())
}

#[cfg(target_os = "macos")]
pub fn copy(password: &str) -> Result<()> {
    use objc2_app_kit::{NSPasteboard, NSPasteboardContentsOptions, NSPasteboardTypeString};
    use objc2_foundation::NSString;
    let board = NSPasteboard::generalPasteboard();
    // Not for the clipboard that nearby devices share.
    board.prepareForNewContentsWithOptions(NSPasteboardContentsOptions::CurrentHostOnly);
    for marker in [
        "org.nspasteboard.ConcealedType",
        "org.nspasteboard.TransientType",
    ] {
        if !board.setString_forType(&NSString::from_str(""), &NSString::from_str(marker)) {
            return Err("Clipboard unavailable".into());
        }
    }
    if !board.setString_forType(&NSString::from_str(password), unsafe {
        NSPasteboardTypeString
    }) {
        return Err("Clipboard unavailable".into());
    }
    Ok(())
}
