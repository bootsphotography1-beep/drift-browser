//! The small window in which macOS lets Safari sign somebody in, in front of floe.
//! It is Safari's own (`ASWebAuthenticationSession`), with its passkeys, Touch ID
//! and cookies. floe draws nothing that looks like it.
//!
//! `open` is all there is to call, for the card and for whatever else wants to show
//! it. The window lasts as long as the `Sheet`.
//!
//! It tells floe that it has closed, and nothing about who signed in: a session
//! ends with an address only at a site that knows floe, and carries no cookies.
//! `macos_return.rs` brings those.
use block2::RcBlock;
use objc2::{
    define_class, extern_protocol, msg_send,
    rc::{Allocated, Retained},
    runtime::{AnyClass, AnyObject, NSObjectProtocol, ProtocolObject},
    DefinedClass, MainThreadMarker, MainThreadOnly,
};
use objc2_app_kit::{NSWindow, NSWorkspace};
use objc2_foundation::{
    ns_string, NSBundle, NSDictionary, NSError, NSNumber, NSObject, NSString, NSURL,
};
use tao::platform::macos::WindowExtMacOS;
use url::Url;

#[link(name = "AuthenticationServices", kind = "framework")]
extern "C" {}

/// Nothing is registered for this. macOS wants a name for the address that ends a
/// session, and only a page inside that session can use it.
const SCHEME: &str = "floe";

extern_protocol!(
    #[allow(clippy::missing_safety_doc)]
    unsafe trait ASWebAuthenticationPresentationContextProviding: NSObjectProtocol {
        #[unsafe(method(presentationAnchorForWebAuthenticationSession:))]
        #[unsafe(method_family = none)]
        fn anchor(&self, session: &AnyObject) -> Retained<NSWindow>;
    }
);

define_class!(
    /// Tells macOS which window the session belongs to.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Retained<NSWindow>]
    struct Anchor;

    unsafe impl NSObjectProtocol for Anchor {}

    unsafe impl ASWebAuthenticationPresentationContextProviding for Anchor {
        #[unsafe(method_id(presentationAnchorForWebAuthenticationSession:))]
        fn anchor(&self, _session: &AnyObject) -> Retained<NSWindow> {
            self.ivars().clone()
        }
    }
);

/// A session that has not begun.
struct Session {
    native: Retained<AnyObject>,
    /// `native` holds it only weakly.
    _anchor: Retained<Anchor>,
}

pub struct Sheet {
    /// None in a test, which opens nothing.
    session: Option<Session>,
}

impl Drop for Sheet {
    fn drop(&mut self) {
        if let Some(session) = &self.session {
            // One that has ended already takes no notice.
            let _: () = unsafe { msg_send![&*session.native, cancel] };
        }
        #[cfg(test)]
        test::SHOWN.take();
    }
}

/// `None` if there is no such window or if it would not be Safari's. `shut` is
/// called when it has closed, whoever closed it.
pub fn open(window: &tao::window::Window, url: &Url, shut: impl Fn() + 'static) -> Option<Sheet> {
    #[cfg(test)]
    if true {
        return test::THERE.get().then(|| {
            let shown = (url.to_string(), Box::new(shut) as _);
            test::SHOWN.with_borrow_mut(|all| all.push(shown));
            Sheet { session: None }
        });
    }
    if !ours() {
        return None;
    }
    let session = prepare(window, url, shut)?;
    let started: bool = unsafe { msg_send![&*session.native, start] };
    started.then_some(Sheet {
        session: Some(session),
    })
}

fn prepare(window: &tao::window::Window, url: &Url, shut: impl Fn() + 'static) -> Option<Session> {
    let main = MainThreadMarker::new()?;
    let class = AnyClass::get(c"ASWebAuthenticationSession")?;
    let address = NSURL::URLWithString(&NSString::from_str(url.as_str()))?;
    // SAFETY: tao hands out its own NSWindow.
    let window = unsafe { Retained::retain(window.ns_window().cast::<NSWindow>()) }?;
    let anchor = Anchor::alloc(main).set_ivars(window);
    let anchor: Retained<Anchor> = unsafe { msg_send![super(anchor), init] };
    // Neither the address nor the reason is looked at. A page could have made up
    // the first, and nothing is brought back without a press on floe's own card.
    let ended = RcBlock::new(move |_: *mut NSURL, _: *mut NSError| shut());
    // SAFETY: these are the types of the public header since macOS 10.15. The
    // session copies the block and calls it on the main queue.
    unsafe {
        let new: Allocated<AnyObject> = msg_send![class, alloc];
        let native: Option<Retained<AnyObject>> = msg_send![
            new,
            initWithURL: &*address,
            callbackURLScheme: &*NSString::from_str(SCHEME),
            completionHandler: &*ended,
        ];
        let native = native?;
        let provider: &ProtocolObject<dyn ASWebAuthenticationPresentationContextProviding> =
            ProtocolObject::from_ref(&*anchor);
        let _: () = msg_send![&*native, setPresentationContextProvider: provider];
        Some(Session {
            native,
            _anchor: anchor,
        })
    }
}

/// Whether macOS would give the window to Safari right now.
fn ours() -> bool {
    let Some(browser) = NSURL::URLWithString(ns_string!("https://example.com"))
        .and_then(|url| NSWorkspace::sharedWorkspace().URLForApplicationToOpenURL(&url))
        .and_then(|url| NSBundle::bundleWithURL(&url))
    else {
        return false;
    };
    let name = browser.bundleIdentifier().map(|id| id.to_string());
    safaris(&name.unwrap_or_default(), takes_it(&browser))
}

fn takes_it(browser: &NSBundle) -> bool {
    browser
        .objectForInfoDictionaryKey(ns_string!(
            "ASWebAuthenticationSessionWebBrowserSupportCapabilities"
        ))
        .and_then(|all| all.downcast::<NSDictionary>().ok())
        .and_then(|all| all.objectForKey(ns_string!("IsSupported")))
        .and_then(|yes| yes.downcast::<NSNumber>().ok())
        .is_some_and(|yes| yes.boolValue())
}

/// Whether macOS gives the window to Safari. It asks the default browser first, and
/// Safari only if that one does not take it. An app cannot choose.
fn safaris(default: &str, takes_it: bool) -> bool {
    default == "com.apple.Safari" || !default.is_empty() && !takes_it
}

#[cfg(test)]
pub mod test {
    use super::*;
    use std::cell::{Cell, RefCell};

    /// The address, and how to close it as Safari would.
    type Shown = (String, Box<dyn Fn()>);

    thread_local! {
        /// Whether macOS would open one. A test never does.
        pub static THERE: Cell<bool> = const { Cell::new(false) };
        pub static SHOWN: RefCell<Vec<Shown>> = const { RefCell::new(Vec::new()) };
    }

    /// Whether macOS takes the real session as floe makes it. It is never begun.
    pub fn ready(window: &tao::window::Window) -> bool {
        let url = Url::parse("https://example.com/").unwrap();
        prepare(window, &url, || {}).is_some_and(|s| {
            // As macOS asks for it.
            let anchor: Retained<NSWindow> = unsafe {
                msg_send![&*s._anchor, presentationAnchorForWebAuthenticationSession: &*s.native]
            };
            std::ptr::eq(&*anchor, window.ns_window().cast())
                && unsafe { msg_send![&*s.native, canStart] }
        })
    }

    pub fn count() -> usize {
        SHOWN.with_borrow(Vec::len)
    }

    /// Somebody closes it with its own button.
    pub fn close() {
        if let Some((_, shut)) = SHOWN.with_borrow_mut(Vec::pop) {
            shut();
        }
    }
}

#[test]
fn only_a_window_of_safari_is_any_use() {
    assert!(safaris("com.apple.Safari", true));
    assert!(safaris("org.floe.browser", false));
    assert!(
        !safaris("app.zen-browser.zen", true),
        "Zen has its own cookies"
    );
    assert!(!safaris("", false), "no default browser is known");
    // As Safari itself says it, and an app that is no browser.
    let bundle = |path| {
        let url = NSURL::fileURLWithPath(&NSString::from_str(path));
        NSBundle::bundleWithURL(&url).unwrap()
    };
    assert!(takes_it(&bundle("/Applications/Safari.app")));
    assert!(!takes_it(&bundle("/System/Applications/Calculator.app")));
    println!("this Mac gives the window to Safari: {}", ours());
}
