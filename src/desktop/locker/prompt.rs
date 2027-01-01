//! Native credential UI. The webview only asks to start an operation.
use super::{Checked, Error, Secret};
use floe::vault::PromptFor;

pub fn ask(owner: isize, purpose: PromptFor) -> Checked<Secret> {
    let label = match purpose {
        PromptFor::Set => "New vault passphrase (12+ characters). Keep it safe. There is no reset.",
        PromptFor::Unlock => "Enter your floe vault passphrase.",
        PromptFor::Backup => {
            "New backup passphrase (12+ characters). You need it to restore this file."
        }
        PromptFor::Restore => "Enter the passphrase for this backup.",
    };
    let first = platform::input(owner, label)?;
    if matches!(purpose, PromptFor::Set | PromptFor::Backup) {
        let second = platform::input(owner, "Enter the new passphrase again to confirm.")?;
        if first != second {
            return Err(Error::Invalid);
        }
    }
    Ok(first)
}

pub fn password(owner: isize) -> Checked<Secret> {
    platform::input(owner, "Enter the password to save in floe.")
}
pub use platform::show;

#[cfg(windows)]
mod platform {
    use super::*;
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::{Foundation::HWND, UI::WindowsAndMessaging::*};
    use zeroize::Zeroizing;

    struct State<'a> {
        label: &'a str,
        value: Option<&'a str>,
        answer: Option<Secret>,
    }
    fn wide(text: &str) -> Zeroizing<Vec<u16>> {
        let mut buf = Zeroizing::new(Vec::with_capacity(text.len() + 1));
        buf.extend(text.encode_utf16().chain([0]));
        buf
    }

    // SAFETY: DialogBoxIndirectParamW is synchronous. The pointer stays valid
    // until it returns. Never borrow State across a reentrant SendMessage.
    unsafe extern "system" fn handler(hwnd: HWND, msg: u32, w: usize, l: isize) -> isize {
        const FIELD: i32 = 101;
        if msg == WM_INITDIALOG {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, l);
            let state = l as *mut State;
            let value = (*state).value;
            let mut r = std::mem::zeroed();
            GetClientRect(hwnd, &mut r);
            SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE);
            SetWindowTextW(hwnd, wide("floe vault").as_ptr());
            let control = |class: &str,
                           title: &str,
                           style: u32,
                           id: i32,
                           x: i32,
                           y: i32,
                           width: i32,
                           height: i32| {
                CreateWindowExW(
                    0,
                    wide(class).as_ptr(),
                    wide(title).as_ptr(),
                    WS_CHILD | WS_VISIBLE | style,
                    x,
                    y,
                    width,
                    height,
                    hwnd,
                    id as usize as _,
                    null_mut(),
                    null(),
                )
            };
            control("STATIC", (*state).label, 0, 100, 12, 10, r.right - 24, 48);
            let edit = if let Some(secret) = value {
                // A static label has no edit menu, selection or Ctrl+C path.
                // SS_NOPREFIX renders ampersands literally.
                control(
                    "STATIC",
                    secret,
                    0x80,
                    FIELD,
                    12,
                    42,
                    r.right - 24,
                    r.bottom - 88,
                )
            } else {
                control(
                    "EDIT",
                    "",
                    WS_TABSTOP | WS_BORDER | ES_AUTOHSCROLL as u32 | ES_PASSWORD as u32,
                    FIELD,
                    12,
                    62,
                    r.right - 24,
                    27,
                )
            };
            let ok = control(
                "BUTTON",
                if value.is_some() { "Close" } else { "OK" },
                WS_TABSTOP | BS_DEFPUSHBUTTON as u32,
                IDOK,
                r.right - 105,
                r.bottom - 40,
                90,
                28,
            );
            if value.is_none() {
                control(
                    "BUTTON",
                    "Cancel",
                    WS_TABSTOP,
                    IDCANCEL,
                    r.right - 207,
                    r.bottom - 40,
                    90,
                    28,
                );
            }
            if edit.is_null()
                || ok.is_null()
                || SetTimer(hwnd, 1, if value.is_some() { 30000 } else { 60000 }, None) == 0
            {
                EndDialog(hwnd, 0);
            }
            return 1;
        }
        let state = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut State;
        if state.is_null() {
            return 0;
        }
        let command = (w & 65535) as i32;
        if msg == WM_CLOSE
            || msg == WM_TIMER
            || msg == WM_COMMAND && matches!(command, IDOK | IDCANCEL)
            || msg == WM_ACTIVATE && w & 65535 == 0 && (*state).value.is_some()
        {
            if msg == WM_COMMAND && command == IDOK && (*state).value.is_none() {
                let mut buf = Zeroizing::new(vec![0_u16; 8194]);
                let len = GetDlgItemTextW(hwnd, FIELD, buf.as_mut_ptr(), buf.len() as i32) as usize;
                if (1..=8192).contains(&len) {
                    (*state).answer = String::from_utf16(&buf[..len]).ok().map(Secret::new);
                }
            }
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            SetDlgItemTextW(hwnd, FIELD, windows_sys::w!(""));
            EndDialog(hwnd, 1);
            return 1;
        }
        0
    }

    fn dialog(owner: isize, label: &str, value: Option<&str>) -> Checked<Secret> {
        // DWORD alignment and three zero WORDs for menu, class and title.
        #[repr(C, align(4))]
        struct Template(DLGTEMPLATE, [u16; 3]);
        let template = Template(
            DLGTEMPLATE {
                style: WS_POPUP | WS_CAPTION | WS_SYSMENU | DS_CENTER as u32 | DS_MODALFRAME as u32,
                cx: 252,
                cy: if value.is_some() { 140 } else { 96 },
                ..Default::default()
            },
            [0; 3],
        );
        let mut state = State {
            label,
            value,
            answer: None,
        };
        unsafe {
            DialogBoxIndirectParamW(
                null_mut(),
                &template.0,
                owner as _,
                Some(handler),
                std::ptr::from_mut(&mut state) as isize,
            );
        }
        state.answer.ok_or(Error::Denied)
    }
    pub fn input(owner: isize, label: &str) -> Checked<Secret> {
        dialog(owner, label, None)
    }
    pub fn show(owner: isize, value: &str) {
        let _ = dialog(owner, "Visible for up to 30 seconds.", Some(value));
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use super::*;
    use dispatch2::{DispatchQueue, DispatchTime};
    use objc2::{MainThreadMarker, MainThreadOnly};
    use objc2_app_kit::{NSAlert, NSAlertFirstButtonReturn, NSApplication, NSSecureTextField};
    use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
    use std::{
        sync::{
            atomic::{AtomicBool, Ordering},
            Arc,
        },
        time::Duration,
    };

    fn dialog(label: &str, value: Option<&str>) -> Checked<Secret> {
        let main = MainThreadMarker::new().ok_or(Error::Unavailable)?;
        let alert = NSAlert::new(main);
        alert.setMessageText(&NSString::from_str("floe vault"));
        alert.setInformativeText(&NSString::from_str(value.unwrap_or(label)));
        alert.addButtonWithTitle(&NSString::from_str(if value.is_some() {
            "Close"
        } else {
            "OK"
        }));
        let field = NSSecureTextField::initWithFrame(
            NSSecureTextField::alloc(main),
            NSRect::new(NSPoint::new(0., 0.), NSSize::new(320., 24.)),
        );
        if value.is_none() {
            alert.addButtonWithTitle(&NSString::from_str("Cancel"));
            alert.setAccessoryView(Some(&field));
            alert.layout();
            alert.window().setInitialFirstResponder(Some(&field));
        }
        let active = Arc::new(AtomicBool::new(true));
        let open = active.clone();
        let number = alert.window().windowNumber();
        let deadline =
            DispatchTime::try_from(Duration::from_secs(if value.is_some() { 30 } else { 60 }))
                .map_err(|_| Error::Unavailable)?;
        DispatchQueue::main()
            .after(deadline, move || {
                if open.load(Ordering::Acquire) {
                    if let Some(main) = MainThreadMarker::new() {
                        let app = NSApplication::sharedApplication(main);
                        if app
                            .modalWindow()
                            .is_some_and(|w| w.windowNumber() == number)
                        {
                            app.abortModal();
                        }
                    }
                }
            })
            .map_err(|_| Error::Unavailable)?;
        let choice = alert.runModal();
        active.store(false, Ordering::Release);
        let answer = (choice == NSAlertFirstButtonReturn && value.is_none())
            .then(|| Secret::new(field.stringValue().to_string()));
        field.setStringValue(&NSString::from_str(""));
        alert.setInformativeText(&NSString::from_str(""));
        answer.ok_or(Error::Denied)
    }

    pub fn input(_: isize, label: &str) -> Checked<Secret> {
        if MainThreadMarker::new().is_some() {
            return dialog(label, None);
        }
        let mut answer = Err(Error::Unavailable);
        DispatchQueue::main().exec_sync(|| answer = dialog(label, None));
        answer
    }
    pub fn show(_: isize, value: &str) {
        let _ = dialog("", Some(value));
    }
}
