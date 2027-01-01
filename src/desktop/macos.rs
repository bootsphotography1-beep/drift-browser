use super::{shield::Shield, Event, Proxy, Result, TabId, WindowId};
use block2::RcBlock;
use floe::filter::Policy;
use objc2::{
    msg_send,
    runtime::{AnyObject, NSObject, NSObjectProtocol, Sel},
    DefinedClass, MainThreadMarker, Message,
};
use objc2_app_kit::{NSEvent, NSEventMask, NSEventModifierFlags as Flags};
use objc2_foundation::{NSError, NSString, NSURLRequest, NSURL};
use objc2_web_kit::{WKContentRuleList, WKContentRuleListStore, WKUserContentController};
use std::{ptr::NonNull, rc::Rc};
use wry::{WebView, WebViewExtMacOS};

const BROWSER_ID: &str = "org.floe.browser";

/// The address of the document that can be seen. `WKWebView.URL` already names
/// the next one while that is still on its way, and a page can keep it there.
/// Without WebKit's own answer there is none until the page has come to rest.
pub fn shown(view: &WebView) -> Option<String> {
    let view = view.webview();
    let url: Option<Retained<NSURL>> = if view.respondsToSelector(objc2::sel!(_committedURL)) {
        unsafe { msg_send![&*view, _committedURL] }
    } else if unsafe { view.isLoading() } {
        None
    } else {
        unsafe { view.URL() }
    };
    Some(url?.absoluteString()?.to_string())
}

/// Whether a document is on its way or still arriving.
pub fn busy(view: &WebView) -> bool {
    unsafe { view.webview().isLoading() }
}

pub fn title(view: &WebView) -> Option<String> {
    let title = unsafe { view.webview().title() }?.to_string();
    (!title.is_empty()).then_some(title)
}

pub fn handles(scheme: &str) -> bool {
    use objc2_app_kit::NSWorkspace;
    use objc2_foundation::{NSBundle, NSURL};

    // LaunchServices resolves the handler locally without loading the URL.
    let probe =
        NSURL::URLWithString(&NSString::from_str(&format!("{scheme}://example.org/"))).unwrap();
    NSWorkspace::sharedWorkspace()
        .URLForApplicationToOpenURL(&probe)
        .and_then(|url| NSBundle::bundleWithURL(&url))
        .and_then(|app| app.bundleIdentifier())
        .is_some_and(|id| id.to_string() == BROWSER_ID)
}

pub fn open_browser_settings() {
    use objc2_app_kit::NSWorkspace;
    use objc2_foundation::NSURL;
    let url = NSURL::URLWithString(&NSString::from_str(
        "x-apple.systempreferences:com.apple.Desktop-Settings.extension",
    ))
    .unwrap();
    NSWorkspace::sharedWorkspace().openURL(&url);
}

#[cfg(test)]
thread_local! {
    pub static SETTINGS_OPENED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// System Settings at Privacy & Security → Full Disk Access. floe is in that list
/// because it has tried to open Safari's file.
pub fn open_disk_access() {
    #[cfg(test)]
    if true {
        SETTINGS_OPENED.set(SETTINGS_OPENED.get() + 1);
        return;
    }
    use objc2_app_kit::NSWorkspace;
    let page = if objc2::available!(macos = 13.0) {
        "com.apple.settings.PrivacySecurity.extension"
    } else {
        "com.apple.preference.security"
    };
    let url = format!("x-apple.systempreferences:{page}?Privacy_AllFiles");
    if let Some(url) = NSURL::URLWithString(&NSString::from_str(&url)) {
        NSWorkspace::sharedWorkspace().openURL(&url);
    }
}

/// The icon in the Dock moves once. Whoever is in another app stays there.
pub fn ask_attention(window: &tao::window::Window) {
    if !cfg!(test) {
        window.request_user_attention(Some(tao::window::UserAttentionType::Informational));
    }
}

pub fn set_default_browser(proxy: &Proxy, scheme: &'static str) {
    use objc2_app_kit::NSWorkspace;
    use objc2_foundation::NSBundle;

    let app = NSBundle::mainBundle();
    if objc2::available!(macos = 12.0)
        && app
            .bundleIdentifier()
            .is_some_and(|id| id.to_string() == BROWSER_ID)
    {
        let sender = proxy.sender.clone();
        let target = proxy.target.get();
        // macOS can change both schemes with one confirmation. Check again
        // on the event loop before requesting a second change.
        let done = RcBlock::new(move |error: *mut NSError| {
            let _ = sender.send_event((
                target,
                Event::BrowserChanged(error.is_null() && scheme == "http"),
            ));
        });
        NSWorkspace::sharedWorkspace()
            .setDefaultApplicationAtURL_toOpenURLsWithScheme_completionHandler(
                &app.bundleURL(),
                &NSString::from_str(scheme),
                Some(&done),
            );
    } else {
        open_browser_settings();
        let _ = proxy.send_event(Event::BrowserChanged(false));
    }
}

pub fn appearance(_: &tao::window::Window, dark: bool) {
    use objc2::{AllocAnyThread, MainThreadMarker};
    use objc2_app_kit::{NSApplication, NSImage};
    use objc2_foundation::NSData;
    let Some(main) = MainThreadMarker::new() else {
        return;
    };
    let bytes: &[u8] = if dark {
        include_bytes!("../../assets/icons/floe-dark-512.png")
    } else {
        include_bytes!("../../assets/icons/floe-512.png")
    };
    if let Some(icon) = NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(bytes)) {
        // Only the main thread sets the application-owned Dock image.
        unsafe { NSApplication::sharedApplication(main).setApplicationIconImage(Some(&icon)) };
    }
}

/// Pictures in pages are only pictures: no Live Text over a thumbnail.
///
/// WebKit has no setting for this. VisionKit, which reads the pictures for it
/// in this process, follows the system's Live Text setting. The argument domain
/// comes before every other one and is never saved, so neither that setting nor
/// other apps change. Call it before the first web view.
pub fn plain_pictures() {
    use objc2_foundation::{NSArgumentDomain, NSMutableDictionary, NSNumber, NSUserDefaults};
    let defaults = NSUserDefaults::standardUserDefaults();
    // SAFETY: a constant of Foundation, and a number is a property list.
    unsafe {
        let arguments = NSMutableDictionary::dictionaryWithDictionary(
            &defaults.volatileDomainForName(NSArgumentDomain),
        );
        arguments.insert(
            &*NSString::from_str("AppleLiveTextEnabled"),
            &NSNumber::new_bool(false),
        );
        defaults.setVolatileDomain_forName(&arguments, NSArgumentDomain);
    }
}

/// WebKit namespaces its default store by bundle ID (by executable name
/// for cargo run). Keep those profiles separate and never merge two stores.
pub fn migrate_webkit() -> std::io::Result<()> {
    use objc2_foundation::NSBundle;
    let bundle = NSBundle::mainBundle()
        .bundleIdentifier()
        .map(|id| id.to_string());
    let (name, prior): (&str, &[&str]) = match bundle.as_deref() {
        Some("org.floe.browser") => (
            "org.floe.browser",
            &["org.drift-browser.v02.dev", "org.drift-browser.v0.dev"],
        ),
        None | Some("floe") => ("floe", &["drift-browser"]),
        _ => return Ok(()),
    };
    if let Some(home) = std::env::var_os("HOME") {
        import_profile(&std::path::PathBuf::from(home).join("Library"), name, prior)?;
    }
    Ok(())
}

fn import_profile(library: &std::path::Path, name: &str, prior: &[&str]) -> std::io::Result<()> {
    use std::{
        fs, io,
        os::unix::fs::PermissionsExt,
        process::{Command, Stdio},
    };
    let webkit = library.join("WebKit");
    let destination = webkit.join(name).join("WebsiteData");
    if destination.try_exists()? {
        return Ok(());
    }
    let Some(old) = prior
        .iter()
        .find(|id| webkit.join(id).join("WebsiteData").is_dir())
    else {
        return Ok(());
    };
    // Publish only a complete copy, before the first WKWebView opens.
    // ditto preserves metadata and permissions on macOS.
    let copy = |from: &std::path::Path, to: &std::path::Path| -> io::Result<()> {
        if !from.try_exists()? || to.try_exists()? {
            return Ok(());
        }
        let parent = to
            .parent()
            .ok_or_else(|| io::Error::other("Missing profile directory"))?;
        if from.symlink_metadata()?.is_symlink()
            || parent.symlink_metadata()?.is_symlink()
            || from
                .parent()
                .is_none_or(|p| !p.symlink_metadata().is_ok_and(|m| m.is_dir()))
        {
            return Err(io::Error::other("Refusing a linked profile"));
        }
        let stage = tempfile::Builder::new()
            .prefix(".floe-migration-")
            .permissions(fs::Permissions::from_mode(0o700))
            .tempdir_in(parent)?;
        let tmp = stage.path().join("store");
        let status = Command::new("/usr/bin/ditto")
            .arg(from)
            .arg(&tmp)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()?;
        if !status.success() {
            return Err(io::Error::other(
                "could not import the existing WebKit profile",
            ));
        }
        let meta = tmp.symlink_metadata()?;
        if !meta.is_file() && !meta.is_dir() {
            return Err(io::Error::other("Unexpected profile entry"));
        }
        let mode = if meta.is_dir() { 0o700 } else { 0o600 };
        fs::set_permissions(&tmp, fs::Permissions::from_mode(mode))?;
        fs::rename(tmp, to)
    };
    let storage = library.join("HTTPStorages");
    for suffix in ["", ".binarycookies"] {
        copy(
            &storage.join(format!("{old}{suffix}")),
            &storage.join(format!("{name}{suffix}")),
        )?;
    }
    floe::storage::directory(&webkit.join(name))?;
    copy(&webkit.join(old).join("WebsiteData"), &destination)
}

#[test]
fn imports_one_profile_without_replacing_user_data() {
    use std::fs;
    let root = std::env::temp_dir().join(format!("floe-profile-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let from = root.join("WebKit/prior/WebsiteData");
    let to = root.join("WebKit/current/WebsiteData");
    fs::create_dir_all(&from).unwrap();
    fs::create_dir(root.join("HTTPStorages")).unwrap();
    fs::write(root.join("HTTPStorages/prior.binarycookies"), "fixture").unwrap();
    fs::write(from.join("fixture"), "original").unwrap();
    import_profile(&root, "current", &["absent", "prior"]).unwrap();
    assert_eq!(fs::read_to_string(to.join("fixture")).unwrap(), "original");
    assert_eq!(
        fs::read_to_string(root.join("HTTPStorages/current.binarycookies")).unwrap(),
        "fixture"
    );
    fs::write(to.join("fixture"), "new").unwrap();
    import_profile(&root, "current", &["prior"]).unwrap();
    assert_eq!(fs::read_to_string(to.join("fixture")).unwrap(), "new");
    assert_eq!(
        fs::read_to_string(from.join("fixture")).unwrap(),
        "original"
    );
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(
        fs::metadata(root.join("HTTPStorages/current.binarycookies"))
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o600
    );
    assert_eq!(
        fs::metadata(&to).unwrap().permissions().mode() & 0o777,
        0o700
    );
    assert_eq!(fs::read_dir(to.parent().unwrap()).unwrap().count(), 1);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn profile_migration_refuses_linked_cookies() {
    let root = tempfile::tempdir().unwrap();
    let library = root.path();
    std::fs::create_dir_all(library.join("WebKit/prior/WebsiteData")).unwrap();
    std::fs::create_dir(library.join("HTTPStorages")).unwrap();
    let target = library.join("fixture");
    std::fs::write(&target, "private").unwrap();
    std::os::unix::fs::symlink(target, library.join("HTTPStorages/prior.binarycookies")).unwrap();
    assert!(import_profile(library, "current", &["prior"]).is_err());
    assert!(!library.join("HTTPStorages/current.binarycookies").exists());
}

/// WebKit has no public word for a page that can be heard, or for muting it.
/// Safari uses these, so each is asked for before it is used.
const HEARD: &std::ffi::CStr = c"_isPlayingAudio";

pub struct EarsIvars {
    view: Retained<WryWebView>,
    proxy: Proxy,
    id: TabId,
}

objc2::define_class!(
    // SAFETY: NSObject has no subclassing requirements. Drop only removes the
    // observer and does not touch the superclass.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = EarsIvars]
    #[name = "FloeEars"]
    pub struct Listener;

    impl Listener {
        #[unsafe(method(observeValueForKeyPath:ofObject:change:context:))]
        fn changed(
            &self,
            _: Option<&NSString>,
            _: Option<&AnyObject>,
            _: Option<&AnyObject>,
            _: *mut std::ffi::c_void,
        ) {
            let me = self.ivars();
            // Checked when the listener was made.
            let on: bool = unsafe { msg_send![&*me.view, _isPlayingAudio] };
            let _ = me.proxy.send_event(Event::Sound(me.id, on));
        }
    }
);

impl Drop for Listener {
    fn drop(&mut self) {
        let key = NSString::from_str(HEARD.to_str().unwrap_or_default());
        let _: () =
            unsafe { msg_send![&*self.ivars().view, removeObserver: &*self, forKeyPath: &*key] };
    }
}

/// Tells the shell when a page can be heard.
pub struct Ears {
    _listener: Retained<Listener>,
}

impl Ears {
    pub fn new(view: &WebView, proxy: Proxy, id: TabId) -> Option<Self> {
        let main = MainThreadMarker::new()?;
        let view = view.webview();
        if !view.respondsToSelector(Sel::register(HEARD)) {
            return None;
        }
        let key = NSString::from_str(HEARD.to_str().ok()?);
        let listener = Listener::alloc(main).set_ivars(EarsIvars { view, proxy, id });
        let listener: Retained<Listener> = unsafe { msg_send![super(listener), init] };
        // No options and no context. The value is read when it changes.
        let _: () = unsafe {
            msg_send![
                &*listener.ivars().view,
                addObserver: &*listener,
                forKeyPath: &*key,
                options: 0usize,
                context: std::ptr::null_mut::<std::ffi::c_void>()
            ]
        };
        Some(Self {
            _listener: listener,
        })
    }
}

/// Ask the page to do something with its media. A script reaches only the page
/// itself, so WebKit pauses what plays in its frames.
pub fn press(
    view: &WebView,
    _: Option<&Ears>,
    name: &'static str,
    done: impl Fn(bool) + 'static,
) -> Result<()> {
    let page = view.webview();
    let answered = RcBlock::new(move |answer: *mut AnyObject, _: *mut NSError| {
        // A script that returns a boolean gives an NSNumber.
        let yes = !answer.is_null() && unsafe { msg_send![answer, boolValue] };
        if !yes && name == "pause" {
            unsafe { page.pauseAllMediaPlaybackWithCompletionHandler(None) };
        }
        done(yes);
    });
    unsafe {
        view.webview().evaluateJavaScript_completionHandler(
            &NSString::from_str(&super::ask(name)),
            Some(&answered),
        );
    }
    Ok(())
}

/// Mute the whole page, its frames included. False where WebKit cannot.
pub fn mute(view: &WebView, on: bool) -> bool {
    let page = view.webview();
    if !page.respondsToSelector(objc2::sel!(_setPageMuted:)) {
        return false;
    }
    // _WKMediaAudioMuted is the first bit.
    let _: () = unsafe { msg_send![&*page, _setPageMuted: isize::from(on)] };
    true
}

/// For a page that goes away. A picture in picture has a window of its own.
pub fn silence(view: &WebView) {
    mute(view, true);
    let page = view.webview();
    unsafe {
        page.pauseAllMediaPlaybackWithCompletionHandler(None);
        page.closeAllMediaPresentationsWithCompletionHandler(None);
    }
}

/// Put a view above its siblings.
pub fn raise(view: &WebView) -> Result<()> {
    let page = view.webview();
    let parent = unsafe { page.superview() }.ok_or("Missing WebKit parent")?;
    parent.addSubview(&page);
    Ok(())
}

pub fn shortcuts(chrome: &WebView, proxy: Proxy) -> Result<()> {
    menu()?;
    host(chrome)?;
    trackpad(proxy.clone())?;
    rim(proxy.clone())?;
    // The app-local monitor follows the focused Tao window.
    let handler = RcBlock::new(move |event: NonNull<NSEvent>| {
        // AppKit provides a valid event for the duration of the callback.
        let e = unsafe { event.as_ref() };
        if held(e) || strayed(e) {
            return std::ptr::null_mut();
        }
        let window = proxy.target.get();
        if e.keyCode() == DOWN && super::keyboard::chrome(window).is_some_and(|c| in_page(e, &c)) {
            super::keyboard::down(window);
        }
        let flags = e.modifierFlags();
        // Leave text and composition events entirely to the first responder.
        if !shortcut_modifiers(flags) {
            OFFERED.set(false);
            return event.as_ptr();
        }
        OFFERED.set(editing(e) && offer(e));
        if OFFERED.get() {
            return std::ptr::null_mut();
        }
        if flags.contains(Flags::Command) && !flags.intersects(Flags::Option | Flags::Control) {
            let popup = super::popup::owner(e);
            if let Some(action) = e
                .charactersIgnoringModifiers()
                .and_then(|s| s.to_string().chars().next())
                .filter(|&c| !flags.contains(Flags::Shift) || c == '+')
                .and_then(super::shortcut)
            {
                // The other shortcuts belong to the main window.
                let event = match (popup, action) {
                    (Some(id), super::Command::CloseActive) => {
                        Event::Popup(id, super::popup::News::Closed)
                    }
                    (Some(_), action) if !matches!(action, super::Command::Quit) => {
                        return event.as_ptr()
                    }
                    (_, action) => {
                        super::keyboard::claim(proxy.target.get(), &action);
                        Event::Command(action)
                    }
                };
                let _ = proxy.send_event(event);
                return std::ptr::null_mut();
            }
        }
        event.as_ptr()
    });
    unsafe {
        NSEvent::addLocalMonitorForEventsMatchingMask_handler(NSEventMask::KeyDown, &handler)
    }
    .ok_or("AppKit could not register keyboard shortcuts")?;
    Ok(())
}

/// The Edit menu: title, key, whether Shift goes with it, and the action.
/// AppKit sends each action to the view that has the keyboard, which is how
/// text fields in WebKit learn of Command-C and the others.
const EDIT: [Option<(&str, &str, bool, &std::ffi::CStr)>; 8] = [
    Some(("Undo", "z", false, c"undo:")),
    Some(("Redo", "z", true, c"redo:")),
    None,
    Some(("Cut", "x", false, c"cut:")),
    Some(("Copy", "c", false, c"copy:")),
    Some(("Paste", "v", false, c"paste:")),
    Some(("Delete", "", false, c"delete:")),
    Some(("Select All", "a", false, c"selectAll:")),
];

/// tao starts without a menu bar, and without one no edit shortcut works.
fn menu() -> Result<()> {
    use objc2::runtime::Sel;
    use objc2_app_kit::{NSApplication, NSMenu, NSMenuItem};
    let main = MainThreadMarker::new().ok_or("Expected main thread")?;
    let text = NSString::from_str;
    let item = |title: &str, key: &str, flags: Flags, action| {
        // Every action is a standard one that AppKit validates by its sender.
        let item = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(main),
                &text(title),
                Some(action),
                &text(key),
            )
        };
        item.setKeyEquivalentModifierMask(flags);
        item
    };
    let bar = NSMenu::new(main);
    let add = |title: &str| {
        let head = NSMenuItem::new(main);
        let menu = NSMenu::initWithTitle(NSMenu::alloc(main), &text(title));
        head.setSubmenu(Some(&menu));
        bar.addItem(&head);
        menu
    };
    let app = add("floe");
    app.addItem(&item("Hide floe", "h", Flags::Command, objc2::sel!(hide:)));
    app.addItem(&item(
        "Hide Others",
        "h",
        Flags::Command | Flags::Option,
        objc2::sel!(hideOtherApplications:),
    ));
    app.addItem(&item(
        "Show All",
        "",
        Flags::empty(),
        objc2::sel!(unhideAllApplications:),
    ));
    app.addItem(&NSMenuItem::separatorItem(main));
    app.addItem(&item(
        "Quit floe",
        "q",
        Flags::Command,
        objc2::sel!(terminate:),
    ));
    let edit = add("Edit");
    for entry in EDIT {
        let Some((title, key, shift, action)) = entry else {
            edit.addItem(&NSMenuItem::separatorItem(main));
            continue;
        };
        let shift = if shift { Flags::Shift } else { Flags::empty() };
        edit.addItem(&item(
            title,
            key,
            Flags::Command | shift,
            Sel::register(action),
        ));
    }
    NSApplication::sharedApplication(main).setMainMenu(Some(&bar));
    Ok(())
}

fn shortcut_modifiers(flags: Flags) -> bool {
    flags.contains(Flags::Command) && !flags.intersects(Flags::Option | Flags::Control)
}

#[test]
fn text_and_dead_keys_bypass_the_shortcut_monitor() {
    for flags in [Flags::empty(), Flags::Shift, Flags::Option, Flags::Control] {
        assert!(!shortcut_modifiers(flags));
    }
    assert!(shortcut_modifiers(Flags::Command));
    assert!(shortcut_modifiers(Flags::Command | Flags::Shift));
}

/// Keeps key presses until the palette can take them. It is a view with a process
/// of its own, and moving the keyboard to it in the middle of a word would leave
/// the letters that the other process is still busy with behind.
pub fn hold() {
    HELD.with_borrow_mut(|held| {
        held.get_or_insert_with(|| (std::time::Instant::now(), Vec::new()));
    });
}

/// Gives them to whatever has the keyboard now, before any later key.
pub fn release() {
    let Some((_, keys)) = HELD.take() else { return };
    let Some(main) = MainThreadMarker::new() else {
        return;
    };
    let app = objc2_app_kit::NSApplication::sharedApplication(main);
    // They pass the monitor again, so a shortcut among them can hold the rest.
    keys.iter().for_each(|e| app.sendEvent(e));
}

fn held(e: &NSEvent) -> bool {
    HELD.with_borrow_mut(|held| match held {
        // A palette that never loads must not take the keyboard with it. What was
        // meant for it is not typed anywhere else.
        Some((since, _)) if since.elapsed().as_secs() >= 5 => {
            *held = None;
            false
        }
        Some((_, keys)) => {
            keys.push(e.retain());
            true
        }
        None => false,
    })
}

/// WebKit sends a key that a page had no use for through the application once
/// more, so that the views around the page can have it. That happens a moment
/// later. If the keyboard has moved on by then, the key would be typed a second
/// time, into another view and behind the keys that followed it.
fn strayed(e: &NSEvent) -> bool {
    use objc2::ffi::{objc_getAssociatedObject, objc_setAssociatedObject};
    static KEY: u8 = 0;
    let Some(main) = MainThreadMarker::new() else {
        return false;
    };
    let window = e
        .window(main)
        .or_else(|| objc2_app_kit::NSApplication::sharedApplication(main).keyWindow());
    let Some(view) = window.and_then(|w| w.firstResponder()) else {
        return false;
    };
    let view = Retained::as_ptr(&view).cast_mut().cast::<AnyObject>();
    let event = std::ptr::from_ref(e).cast_mut().cast();
    let key = std::ptr::from_ref(&KEY).cast();
    // The address is only compared, never followed, so nothing has to hold it.
    unsafe {
        let first = objc_getAssociatedObject(event, key);
        if first.is_null() {
            objc_setAssociatedObject(event, key, view, objc2::ffi::OBJC_ASSOCIATION_ASSIGN);
        }
        !first.is_null() && first.cast_mut() != view
    }
}

const DOWN: u16 = 125;

/// Whether a page of the window with this chrome gets the key.
fn in_page(e: &NSEvent, chrome: &WebView) -> bool {
    let chrome = chrome.webview();
    let view = chrome
        .window()
        .and_then(|w| w.firstResponder())
        .and_then(|r| r.downcast::<objc2_web_kit::WKWebView>().ok());
    let here = chrome
        .window()
        .is_some_and(|w| w.windowNumber() == e.windowNumber());
    here && view.is_some_and(|v| Retained::as_ptr(&v).addr() != Retained::as_ptr(&chrome).addr())
}

/// Whether the Edit menu would take this Command key.
fn editing(e: &NSEvent) -> bool {
    let flags = e.modifierFlags();
    let key = e
        .charactersIgnoringModifiers()
        .map(|s| s.to_string().to_lowercase());
    EDIT.iter().flatten().any(|(_, k, shift, _)| {
        !k.is_empty() && key.as_deref() == Some(*k) && *shift == flags.contains(Flags::Shift)
    })
}

/// Let the page see an edit key before the menu does, as Safari does. Editors
/// that draw their own text handle Command-Z themselves. wry leaves this step
/// out for child views, so WebKit is asked directly. It answers `false` when
/// the key comes back from a page that had no use for it, and then the menu acts.
fn offer(e: &NSEvent) -> bool {
    use objc2::ClassType;
    let Some(main) = MainThreadMarker::new() else {
        return false;
    };
    let view = e
        .window(main)
        .and_then(|w| w.firstResponder())
        .and_then(|r| r.downcast::<objc2_web_kit::WKWebView>().ok());
    // WKWebView implements the method with this signature.
    view.is_some_and(|view| unsafe {
        objc2::msg_send![super(&*view, objc2_web_kit::WKWebView::class()), performKeyEquivalent: e]
    })
}

thread_local! {
    /// Since when keys are kept, and those keys.
    static HELD: RefCell<Option<(std::time::Instant, Vec<Retained<NSEvent>>)>> = const { RefCell::new(None) };
    /// A page is looking at an edit key.
    static OFFERED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// tao's content view is made for an app that reads the keys itself. Here the web
/// views in it do that, and two of its methods get in their way.
///
/// When a page has no use for an offered key, WebKit sends `noop:` up the
/// responder chain and gives the key back only if nobody there takes it. The view
/// takes every command and does nothing with it, so the key would be lost. For an
/// offered key it passes the question on.
///
/// A plain key that a page left unused also comes up to this view, after the web
/// view had it. The view hands it to the text input of the window once more, and
/// that writes into whatever has the keyboard, which is the page. Editors such as
/// the one on X cancel the letter and write it themselves, which counts as unused,
/// so every letter came twice. floe reads no keys from tao, so the way ends here.
fn host(chrome: &WebView) -> Result<()> {
    use objc2::{
        runtime::{Imp, Sel},
        sel,
    };
    use objc2_app_kit::NSView;
    extern "C-unwind" fn end(_: &NSView, _: Sel, _: &NSEvent) {}
    extern "C-unwind" fn pass(view: &NSView, _: Sel, command: Sel) {
        if !OFFERED.get() || command != sel!(noop:) {
            return;
        }
        // Every responder has this method, and this is its signature.
        if let Some(next) = unsafe { view.nextResponder() } {
            unsafe { objc2::msg_send![&*next, doCommandBySelector: command] }
        }
    }
    let host = unsafe { chrome.webview().superview() }.ok_or("Missing WebKit parent")?;
    let class = objc2::runtime::AnyObject::class(&host);
    // Only tao's own methods are replaced, never those that AppKit's views share.
    let methods = class.instance_methods();
    let replace = |name: Sel, with: Imp| {
        if let Some(method) = methods.iter().find(|m| m.name() == name) {
            // Both functions have the signature of the method they stand in for.
            unsafe { method.set_implementation(with) };
        }
    };
    unsafe {
        replace(
            sel!(doCommandBySelector:),
            std::mem::transmute::<extern "C-unwind" fn(&NSView, Sel, Sel), Imp>(pass),
        );
        replace(
            sel!(keyDown:),
            std::mem::transmute::<extern "C-unwind" fn(&NSView, Sel, &NSEvent), Imp>(end),
        );
    }
    Ok(())
}

// WebKit owns WebAuthn, including frame policy, RP validation and the system
// verification sheet. This manager only controls browser access to platform
// credentials. Its state must never decide which DOM APIs a page can call.
const PASSKEYS: &str = "com.apple.developer.web-browser.public-key-credential";

/// Whether pages in floe can use the passkeys of this Mac.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Access {
    /// This build has no entitlement, or macOS cannot tell.
    Unsupported,
    Authorized,
    Denied,
    Undecided,
}

impl Access {
    /// A ceremony is certain to fail. While macOS still asks, it is not.
    pub fn blocked(self) -> bool {
        matches!(self, Self::Unsupported | Self::Denied)
    }
}

pub fn passkeys() -> Access {
    passkey_access(false)
}

fn passkey_access(ask: bool) -> Access {
    use objc2::runtime::AnyClass;
    #[link(name = "AuthenticationServices", kind = "framework")]
    extern "C" {}
    // The signature of a running app does not change.
    static ENTITLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if !ENTITLED.get_or_init(|| entitled(PASSKEYS)) {
        return Access::Unsupported;
    }
    let Some(class) = AnyClass::get(c"ASAuthorizationWebBrowserPublicKeyCredentialManager") else {
        return Access::Unsupported;
    };
    // ASAuthorizationWebBrowserPublicKeyCredentialManagerAuthorizationState
    // is an NSInteger in the macOS 13.3+ public SDK.
    unsafe {
        let manager: Retained<AnyObject> = msg_send![class, new];
        let state: isize = msg_send![&*manager, authorizationStateForPlatformCredentials];
        match state {
            0 => Access::Authorized,
            1 => Access::Denied,
            2 if ask => {
                let held = manager.clone();
                let answered = RcBlock::new(move |_: isize| {
                    let _ = &held;
                });
                let _: () =
                    msg_send![&*manager, requestAuthorizationForPublicKeyCredentials: &*answered];
                Access::Undecided
            }
            2 => Access::Undecided,
            _ => Access::Unsupported,
        }
    }
}

pub fn ask_for_passkeys() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        passkey_access(true);
    });
}

/// Hear of ceremonies that cannot succeed here, in every frame. A build that can
/// use passkeys leaves its pages alone.
pub fn watch_passkeys(builder: wry::WebViewBuilder<'_>) -> wry::WebViewBuilder<'_> {
    if passkeys() == Access::Authorized {
        return builder;
    }
    builder.with_initialization_script_for_main_only(include_str!("ceremony.js"), false)
}

#[cfg(test)]
thread_local! {
    pub static HANDED: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Opens Safari itself, whatever the default browser is. LaunchServices gets the
/// address and nothing else. The caller has checked it with `address::handoff`.
pub fn open_in_safari(
    url: &url::Url,
    proxy: &Proxy,
    answer: impl Fn(bool) -> Event + Send + 'static,
) {
    // A test never opens anything. It sees what Safari would have been given.
    #[cfg(test)]
    if true {
        HANDED.with_borrow_mut(|all| all.push(url.to_string()));
        let _ = proxy.send_event(answer(true));
        return;
    }
    use objc2_app_kit::{NSRunningApplication, NSWorkspace, NSWorkspaceOpenConfiguration};
    use objc2_foundation::NSArray;
    let workspace = NSWorkspace::sharedWorkspace();
    let safari =
        workspace.URLForApplicationWithBundleIdentifier(&NSString::from_str("com.apple.Safari"));
    let target = NSURL::URLWithString(&NSString::from_str(url.as_str()));
    let (Some(safari), Some(target)) = (safari, target) else {
        let _ = proxy.send_event(answer(false));
        return;
    };
    let (sender, window) = (proxy.sender.clone(), proxy.target.get());
    // AppKit answers on a queue of its own.
    let done = RcBlock::new(move |_: *mut NSRunningApplication, error: *mut NSError| {
        let _ = sender.send_event((window, answer(error.is_null())));
    });
    workspace.openURLs_withApplicationAtURL_configuration_completionHandler(
        &NSArray::from_retained_slice(&[target]),
        &safari,
        &NSWorkspaceOpenConfiguration::configuration(),
        Some(&done),
    );
}

#[cfg(test)]
thread_local! {
    pub static FORWARD: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// In front of whatever somebody was using, after they pressed a card of floe.
pub fn come_forward(window: &tao::window::Window) {
    // A test stays out of sight. It counts how often it would have come.
    #[cfg(test)]
    if true {
        FORWARD.set(FORWARD.get() + 1);
        return;
    }
    use objc2_app_kit::{NSApplication, NSWindow};
    use tao::platform::macos::WindowExtMacOS;
    let Some(main) = MainThreadMarker::new() else {
        return;
    };
    // tao does not focus a window that is still on its way out of the Dock.
    // SAFETY: tao hands out its own NSWindow, which outlives this call.
    if let Some(window) = unsafe { window.ns_window().cast::<NSWindow>().as_ref() } {
        window.deminiaturize(None);
        window.makeKeyAndOrderFront(None);
    }
    #[allow(deprecated)]
    NSApplication::sharedApplication(main).activateIgnoringOtherApps(true);
}

fn entitled(name: &str) -> bool {
    use std::ffi::c_void;
    #[link(name = "Security", kind = "framework")]
    extern "C" {
        fn SecTaskCreateFromSelf(allocator: *const c_void) -> *const c_void;
        fn SecTaskCopyValueForEntitlement(
            task: *const c_void,
            entitlement: *const c_void,
            error: *mut *const c_void,
        ) -> *const c_void;
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        static kCFBooleanTrue: *const c_void;
        fn CFRelease(value: *const c_void);
    }
    let name = NSString::from_str(name);
    // NSString is a CFString. Both results are owned here and may be null.
    unsafe {
        let task = SecTaskCreateFromSelf(std::ptr::null());
        if task.is_null() {
            return false;
        }
        let value = SecTaskCopyValueForEntitlement(
            task,
            Retained::as_ptr(&name).cast(),
            std::ptr::null_mut(),
        );
        CFRelease(task);
        let yes = value == kCFBooleanTrue;
        if !value.is_null() {
            CFRelease(value);
        }
        yes
    }
}

#[test]
fn a_test_binary_has_no_entitlement_for_passkeys() {
    assert!(!entitled(PASSKEYS));
    ask_for_passkeys(); // asks nothing
    assert_eq!(passkeys(), Access::Unsupported);
    assert!(passkeys().blocked() && Access::Denied.blocked());
    // Safari is no help while macOS still asks, or when floe can do it itself.
    assert!(!Access::Undecided.blocked() && !Access::Authorized.blocked());
}

#[derive(Default)]
struct Stroke {
    dx: f64,
    dy: f64,
}

impl Stroke {
    fn step(&self) -> Option<i8> {
        (self.dx.abs() >= 48.0 && self.dx.abs() > self.dy * 1.8).then_some(if self.dx < 0.0 {
            1
        } else {
            -1
        })
    }
}

fn trackpad(proxy: Proxy) -> Result<()> {
    use objc2_app_kit::NSEventPhase as Phase;
    let active = std::cell::RefCell::new(None);
    let handler = RcBlock::new(move |event: NonNull<NSEvent>| {
        // Observe only. WebKit still receives the complete native sequence.
        let e = unsafe { event.as_ref() };
        let phase = e.phase();
        let mut gesture = active.borrow_mut();
        if super::popup::owner(e).is_some()
            || !e.hasPreciseScrollingDeltas()
            || !e.momentumPhase().is_empty()
            || phase.contains(Phase::Cancelled)
            || e.modifierFlags()
                .intersects(Flags::Command | Flags::Shift | Flags::Option | Flags::Control)
        {
            *gesture = None;
            return event.as_ptr();
        }
        if phase.contains(Phase::Began) {
            *gesture = Some((e.locationInWindow(), proxy.target.get(), Stroke::default()));
        }
        if let Some((point, window, stroke)) = gesture.as_mut() {
            stroke.dx += e.scrollingDeltaX();
            stroke.dy += e.scrollingDeltaY().abs();
            if phase.contains(Phase::Ended) {
                if let Some(step) = stroke.step().filter(|_| *window == proxy.target.get()) {
                    let _ = proxy.send_event(Event::Swipe(point.x, point.y, step));
                }
                *gesture = None;
            }
        }
        event.as_ptr()
    });
    unsafe {
        NSEvent::addLocalMonitorForEventsMatchingMask_handler(NSEventMask::ScrollWheel, &handler)
    }
    .ok_or("AppKit could not observe trackpad gestures")?;
    Ok(())
}

/// The widest a floating sidebar gets, and the strip that calls it in.
const SIDEBAR: f64 = 256.;
const RIM: f64 = 8.;

/// A page covers the window to its left edge, so the chrome never sees the
/// pointer arrive there. Watch for it here, and for it leaving the sidebar.
fn rim(proxy: Proxy) -> Result<()> {
    let near = std::cell::Cell::new(false);
    let handler = RcBlock::new(move |event: NonNull<NSEvent>| {
        // AppKit provides a valid event for the duration of the callback.
        let e = unsafe { event.as_ref() };
        if super::popup::owner(e).is_some() {
            return event.as_ptr();
        }
        let x = e.locationInWindow().x;
        if let Some(on) = crossed(near.get(), x) {
            near.set(on);
            let _ = proxy.send_event(Event::Rim(on));
        }
        event.as_ptr()
    });
    unsafe {
        NSEvent::addLocalMonitorForEventsMatchingMask_handler(NSEventMask::MouseMoved, &handler)
    }
    .ok_or("AppKit could not observe the pointer")?;
    Ok(())
}

fn crossed(near: bool, x: f64) -> Option<bool> {
    match near {
        false if (0. ..RIM).contains(&x) => Some(true),
        true if !(0. ..=SIDEBAR).contains(&x) => Some(false),
        _ => None,
    }
}

#[test]
fn the_left_edge_calls_the_sidebar_once() {
    assert_eq!(crossed(false, 40.), None);
    assert_eq!(crossed(false, 3.), Some(true));
    assert_eq!(crossed(true, 120.), None);
    assert_eq!(crossed(true, 300.), Some(false));
}

impl super::Shell {
    pub(super) fn swipe(&self, x: f64, bottom: f64, step: i8) -> Result<()> {
        if self.setup || self.menu.is_some() || self.model.workspaces.len() < 2 {
            return Ok(());
        }
        let y = f64::from(self.window.inner_size().height) / self.window.scale_factor() - bottom;
        let space = self.model.current().id;
        let hit = self.placed.iter().find(|p| {
            let b = p.bounds;
            let [l, t, r, d] = b.clip;
            let (u, v) = (x - f64::from(b.x), y - f64::from(b.y));
            u >= f64::from(l)
                && v >= f64::from(t)
                && u < f64::from(b.width.saturating_sub(r))
                && v < f64::from(b.height.saturating_sub(d))
        });
        if let Some(p) = hit {
            let Some(page) = self.pages.get(&p.id) else {
                return Ok(());
            };
            let web = page.view.webview();
            if unsafe {
                if step < 0 {
                    web.canGoBack()
                } else {
                    web.canGoForward()
                }
            } {
                return Ok(());
            }
            let id = p.id;
            let route = self.proxy.sender.clone();
            let window = self.window.id();
            let test = swipe_test(x - f64::from(p.bounds.x), y - f64::from(p.bounds.y));
            page.view
                .evaluate_script_with_callback(&test, move |answer| {
                    if answer == "true" {
                        let _ = route.send_event((window, Event::SwipeAllowed(space, id, step)));
                    }
                })?;
        } else {
            self.chrome.evaluate_script(&format!(
                "if ({}) window.containerStep({step})",
                swipe_test(x, y)
            ))?;
        }
        Ok(())
    }
}

fn swipe_test(x: f64, y: f64) -> String {
    format!("({})({x},{y})", include_str!("swipe.js"))
}

#[test]
fn deliberate_horizontal_strokes() {
    for (dx, dy, step) in [
        (-62., 3., Some(1)),
        (52., 1., Some(-1)),
        (40., 0., None),
        (60., 58., None),
    ] {
        assert_eq!(Stroke { dx, dy }.step(), step);
    }
}

/// Bare WKWebView omits Version/Safari, which can select basic search and which
/// Google refuses to sign in. Advertise desktop WebKit on page views only.
/// WebKit does not implement Chromium client hints.
pub fn desktop() -> &'static str {
    // On macOS 27, Sheets gives Version/26 a half-size canvas even at
    // DPR 2. Keep the Safari token in step with the system WebKit generation.
    if objc2::available!(macos = 27.0) {
        concat!(
            "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) ",
            "AppleWebKit/605.1.15 (KHTML, like Gecko) Version/27.0 Safari/605.1.15"
        )
    } else {
        concat!(
            "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) ",
            "AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Safari/605.1.15"
        )
    }
}

// Alternate identifiers so a new list (including the transport guard) can
// be installed before removing the previous one from a running view.
pub const RULE_IDS: [&str; 2] = ["org.floe.browser.shield-a", "org.floe.browser.shield-b"];

/// Compile once, including when several restored pages start together.
/// Weak controllers cover related tabs and native popups without keeping
/// closed pages (or their message handlers) alive.
#[derive(Default)]
pub struct Rules {
    current: Option<Retained<WKContentRuleList>>,
    slot: usize,
    views: Vec<objc2::rc::Weak<WKUserContentController>>,
    waiting: Vec<(Proxy, TabId)>,
    /// The page floe was started for, and where it goes.
    first: Option<(TabId, Retained<WryWebView>, Retained<NSURLRequest>)>,
    /// Who hears that a list has changed. Before there is a window, nobody.
    listener: Option<(tao::event_loop::EventLoopProxy<super::Message>, WindowId)>,
}

impl Rules {
    fn track(&mut self, controller: &WKUserContentController) {
        self.views.retain(|view| view.load().is_some());
        self.views.push(objc2::rc::Weak::new(controller));
    }
}

/// Begin with the rules while AppKit and the first views are still being made.
/// A page needs them before it may load anything. They are compiled anew at
/// every start, so a stale list on disk is never trusted. If this fails, the
/// first page tries again in `install` and stays paused until it succeeds.
pub fn prepare_rules(shield: &Rc<Shield>) -> Result<()> {
    compile(shield, None)
}

pub fn listen_to_rules(proxy: &Proxy) {
    proxy.shield.rules.borrow_mut().listener = Some((proxy.sender.clone(), proxy.target.get()));
}

/// Send the first page off as soon as the rules are on its view. The event that
/// says so waits until AppKit has finished launching. Returns false if the rules
/// are there already, because then that event is on its way.
pub fn send_first(view: &WebView, proxy: &Proxy, id: TabId, url: &str) -> bool {
    let mut rules = proxy.shield.rules.borrow_mut();
    let Some(url) = NSURL::URLWithString(&NSString::from_str(url)) else {
        return false;
    };
    if !rules.waiting.iter().any(|(_, waiting)| *waiting == id) {
        return false;
    }
    rules.first = Some((id, view.webview(), NSURLRequest::requestWithURL(&url)));
    true
}

/// A popup loads synchronously, after its opener has installed the rules.
pub fn block(controller: &WKUserContentController, proxy: &Proxy) -> Result<()> {
    let mut rules = proxy.shield.rules.borrow_mut();
    let list = rules
        .current
        .as_ref()
        .ok_or("Content rules are not ready")?;
    unsafe { controller.addContentRuleList(list) };
    rules.track(controller);
    Ok(())
}

pub fn install(view: &WebView, proxy: Proxy, id: TabId) -> Result<()> {
    let controller = unsafe { view.webview().configuration().userContentController() };
    if proxy.shield.rules.borrow().current.is_some() {
        block(&controller, &proxy)?;
        let _ = proxy.send_event(Event::Ready(id, true));
        return Ok(());
    }
    if !proxy.shield.updating.get() {
        compile(&proxy.shield, None)?;
    }
    let mut rules = proxy.shield.rules.borrow_mut();
    rules.track(&controller);
    rules.waiting.push((proxy.clone(), id));
    Ok(())
}

pub fn change_rules(proxy: &Proxy, next: Policy) -> Result<()> {
    compile(&proxy.shield, Some(next))
}

fn compile(shield: &Rc<Shield>, next: Option<Policy>) -> Result<()> {
    let main = MainThreadMarker::new().ok_or("WebKit requires the main thread")?;
    let store =
        unsafe { WKContentRuleListStore::defaultStore(main) }.ok_or("No WebKit rule store")?;
    let shield = shield.clone();
    let policy = next
        .as_ref()
        .cloned()
        .unwrap_or_else(|| shield.policy.borrow().clone());
    let json = shield.filter.webkit_policy(&policy);
    let slot = 1 - shield.rules.borrow().slot;
    shield.updating.set(true);
    let finished = RcBlock::new(move |list: *mut WKContentRuleList, error: *mut NSError| {
        // Keep the previous compiled list in force until both compilation
        // and the atomic settings write have succeeded. Never reload a POST.
        let mut rules = shield.rules.borrow_mut();
        let success = error.is_null()
            && !list.is_null()
            && next.as_ref().is_none_or(|p| shield.save(p.clone()).is_ok());
        if success {
            let previous = rules.current.take();
            for controller in rules.views.iter().filter_map(|v| v.load()) {
                unsafe {
                    controller.addContentRuleList(&*list);
                    if let Some(old) = previous.as_ref() {
                        controller.removeContentRuleList(old);
                    }
                }
            }
            rules.current = unsafe { Retained::retain(list) };
            rules.slot = slot;
        }
        shield.updating.set(false);
        // Every view that waits has the list by now. Without it, none loads.
        if let Some((_, view, request)) = rules.first.take().filter(|_| success) {
            super::trace("first page sent");
            unsafe { view.loadRequest(&request) };
        }
        for (route, id) in rules.waiting.drain(..) {
            let _ = route.send_event(Event::Ready(id, success));
        }
        if let Some((sender, window)) = &rules.listener {
            let _ = sender.send_event((*window, Event::ShieldChanged(success)));
        }
    });
    unsafe {
        store.compileContentRuleListForIdentifier_encodedContentRuleList_completionHandler(
            Some(&NSString::from_str(RULE_IDS[slot])),
            Some(&NSString::from_str(&json)),
            Some(&finished),
        );
    }
    Ok(())
}

/// WKWebView has no icon API. Use the native view URL only, never a URL
/// supplied by page script. An overloaded fetcher falls back to the globe.
pub fn icon(view: &WebView, proxy: &Proxy, id: TabId) -> Result<()> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static ACTIVE: AtomicUsize = AtomicUsize::new(0);
    let Some(page) = shown(view) else {
        return Ok(());
    };
    let Some(url) = super::icons::favicon(&page) else {
        return Ok(());
    };
    if ACTIVE
        .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| {
            (n < 6).then_some(n + 1)
        })
        .is_err()
    {
        return Ok(());
    }
    let sender = proxy.sender.clone();
    let target = proxy.target.get();
    std::thread::spawn(move || {
        let bytes = super::canvas::build_agent()
            .get(url.as_str())
            .call()
            .ok()
            .filter(|r| r.status().as_u16() == 200)
            .and_then(|mut r| {
                r.body_mut()
                    .with_config()
                    .limit(super::icons::LIMIT as u64)
                    .read_to_vec()
                    .ok()
            });
        ACTIVE.fetch_sub(1, Ordering::Relaxed);
        let _ = sender.send_event((target, Event::Icon(id, page, bytes)));
    });
    Ok(())
}

use objc2::{rc::Retained, MainThreadOnly};
use objc2_app_kit::{NSImage, NSImageScaling, NSImageView, NSView};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use std::cell::{Cell, RefCell};
use wry::WryWebView;

/// A viewport that clips the left edge of a full-width WKWebView during
/// sidebar overlay. Moving the viewport to a new window retains the page.
pub struct Frame {
    view: Retained<NSView>,
    turn: Rc<RefCell<Turn>>,
    /// WebKit only draws a view that is on screen. So a new page is there, but
    /// clear, until it has drawn itself. The skeleton is seen in the meantime.
    veiled: Cell<bool>,
}

/// A page that is taking a new width. WebKit lays a page out again in one
/// step, which is seen as a jump while the sidebar moves. A picture of the
/// page at its old width covers that step and dissolves along with the movement.
#[derive(Default)]
struct Turn {
    /// Changes whenever a running step is replaced.
    epoch: u32,
    /// The size to take once the picture has arrived.
    want: Option<NSSize>,
    picture: Option<Retained<NSImageView>>,
    /// How much of the picture is still seen, from 1 to 0.
    shade: f64,
    /// Left and top edge of the page, from the viewport's top left corner.
    origin: (f64, f64),
}

impl Turn {
    fn drop_picture(&mut self) {
        self.epoch = self.epoch.wrapping_add(1);
        self.want = None;
        if let Some(old) = self.picture.take() {
            old.removeFromSuperview();
        }
    }
}

/// Seconds a page takes to come in over its skeleton, or to leave for another
/// container.
const DISSOLVE: f64 = 0.26;

/// Less than this of a picture is not worth keeping.
const FAINT: f64 = 0.004;

/// AppKit's origin is at the bottom. Pages hang from the top of the viewport.
fn hang(viewport: &NSView, view: &NSView, (left, top): (f64, f64), size: NSSize) {
    let y = viewport.bounds().size.height - top - size.height;
    view.setFrame(NSRect::new(NSPoint::new(left, y), size));
}

/// Take a view to an opacity on floe's curve, then call `done`.
fn fade(view: &NSView, to: f64, done: impl Fn() + 'static) {
    use objc2_app_kit::{NSAnimatablePropertyContainer, NSAnimationContext};
    use objc2_quartz_core::CAMediaTimingFunction;
    let changes = RcBlock::new(|context: NonNull<NSAnimationContext>| {
        // AppKit owns the context for the duration of the callback.
        let context = unsafe { context.as_ref() };
        context.setDuration(DISSOLVE);
        context.setTimingFunction(Some(&CAMediaTimingFunction::functionWithControlPoints(
            0.65, 0., 0.35, 1.,
        )));
        view.animator().setAlphaValue(to);
    });
    let done = RcBlock::new(done);
    NSAnimationContext::runAnimationGroup_completionHandler(&changes, Some(&done));
}

impl Frame {
    pub fn new(view: &WebView) -> Result<Self> {
        let main = MainThreadMarker::new().ok_or("Expected main thread")?;
        let page = view.webview();
        let parent = unsafe { page.superview() }.ok_or("Missing WebKit parent")?;
        let frame = NSView::initWithFrame(NSView::alloc(main), page.frame());
        // Prior to macOS 14 NSView clips children by default.
        if objc2::available!(macos = 14.0) {
            frame.setClipsToBounds(true);
        }
        frame.setWantsLayer(true);
        parent.addSubview(&frame);
        frame.addSubview(&page);
        frame.setAlphaValue(0.);
        Ok(Self {
            view: frame,
            turn: Rc::default(),
            veiled: Cell::new(true),
        })
    }

    /// The page has drawn itself and comes in over its skeleton.
    pub fn rise(&self, _: &WebView) {
        if self.veiled.replace(false) {
            fade(&self.view, 1., || {});
        }
    }

    /// The page has come in, or will not say so any more.
    pub fn unveil(&self, _: &WebView) -> Result<()> {
        if self.veiled.replace(false) {
            self.view.setAlphaValue(1.);
        }
        Ok(())
    }

    pub fn show(&self, view: &WebView, visible: bool) -> Result<()> {
        self.turn.borrow_mut().drop_picture();
        self.view
            .setAlphaValue(if self.veiled.get() { 0. } else { 1. });
        self.view.setHidden(!visible);
        view.set_visible(visible)?;
        Ok(())
    }

    /// Fade out over the page that takes this one's place, then hide.
    pub fn leave(&self, view: &WebView, over: Option<&Self>) -> Result<()> {
        if self.view.isHidden() || self.veiled.get() {
            return self.show(view, false);
        }
        let epoch = {
            let mut turn = self.turn.borrow_mut();
            turn.drop_picture();
            turn.epoch
        };
        if let (Some(over), Some(parent)) = (over, unsafe { self.view.superview() }) {
            parent.addSubview_positioned_relativeTo(
                &self.view,
                NSWindowOrderingMode::Above,
                Some(&over.view),
            );
        }
        let (turn, frame, page) = (self.turn.clone(), self.view.clone(), view.webview());
        fade(&self.view, 0., move || {
            if turn.borrow().epoch == epoch {
                frame.setHidden(true);
                page.setHidden(true);
                frame.setAlphaValue(1.);
            }
        });
        Ok(())
    }

    /// Lay `over` on the part of the page that can be seen, cut to the same
    /// shape. It lies right above this page and under everything else of floe.
    pub fn cover(&self, over: &NSView) {
        let frame = self.view.frame();
        if over.frame() != frame {
            over.setFrame(frame);
        }
        if let (Some(from), Some(to)) = (self.view.layer(), over.layer()) {
            to.setMaskedCorners(from.maskedCorners());
            to.setCornerRadius(from.cornerRadius());
            to.setMasksToBounds(true);
        }
        if unsafe { over.superview() }.is_none() {
            if let Some(parent) = unsafe { self.view.superview() } {
                parent.addSubview_positioned_relativeTo(
                    over,
                    NSWindowOrderingMode::Above,
                    Some(&self.view),
                );
            }
        }
    }

    /// `goal` is the size a page has once a running change has landed, and how
    /// much of its old layout is still seen.
    pub fn place(
        &self,
        view: &WebView,
        b: super::Bounds,
        _: f64,
        goal: Option<[f64; 3]>,
    ) -> Result<()> {
        let parent = unsafe { self.view.superview() }.ok_or("Missing page container")?;
        let [left, top, right, bottom] = b.clip;
        let width = b.width.saturating_sub(left + right);
        let height = b.height.saturating_sub(top + bottom);
        let y = if parent.isFlipped() {
            f64::from(b.y) + f64::from(top)
        } else {
            parent.bounds().size.height - f64::from(b.y) - f64::from(b.height) + f64::from(bottom)
        };
        self.view.setFrame(NSRect::new(
            NSPoint::new(f64::from(b.x) + f64::from(left), y),
            NSSize::new(f64::from(width), f64::from(height)),
        ));
        if let Some(layer) = self.view.layer() {
            use objc2_quartz_core::CACornerMask as Corner;
            let far = Corner::LayerMaxXMinYCorner | Corner::LayerMaxXMaxYCorner;
            let near = Corner::LayerMinXMinYCorner | Corner::LayerMinXMaxYCorner;
            // The side that a sidebar covers is cut straight.
            layer.setMaskedCorners(if left > 0 { far } else { far | near });
            layer.setCornerRadius(b.round);
            layer.setMasksToBounds(true);
        }

        let page = view.webview();
        let [w, h, shade] = goal.unwrap_or([b.width.into(), b.height.into(), 0.]);
        let size = NSSize::new(w.max(1.), h.max(1.));
        let now = page.frame().size;
        let mut turn = self.turn.borrow_mut();
        turn.origin = (-f64::from(left), -f64::from(top));
        turn.shade = shade.clamp(0., 1.);
        if turn.shade <= FAINT && turn.want.is_none() {
            turn.drop_picture();
        } else if let Some(picture) = &turn.picture {
            hang(&self.view, picture, turn.origin, picture.frame().size);
            picture.setAlphaValue(turn.shade);
        }
        // Once everything has landed the size counts and no picture is waited for.
        if turn.want.is_some() && goal.is_some() {
            // The picture is on its way. Keep the old size until it is here.
            turn.want = Some(size);
            hang(&self.view, &page, turn.origin, now);
        } else if goal.is_some() && now != size && now.width > 1. && !self.view.isHidden() {
            turn.drop_picture();
            turn.want = Some(size);
            hang(&self.view, &page, turn.origin, now);
            let epoch = turn.epoch;
            drop(turn);
            self.picture(&page, epoch);
        } else {
            if now != size || turn.want.is_some() {
                turn.drop_picture();
            }
            hang(&self.view, &page, turn.origin, size);
        }
        Ok(())
    }

    fn picture(&self, page: &Retained<WryWebView>, epoch: u32) {
        use objc2_web_kit::WKSnapshotConfiguration;
        let Some(main) = MainThreadMarker::new() else {
            return;
        };
        // Any strip a wider page has not painted yet has the page's own color.
        if let Some(layer) = self.view.layer() {
            let paper = unsafe { page.underPageBackgroundColor() };
            layer.setBackgroundColor(Some(&paper.CGColor()));
        }
        let (turn, frame, web) = (self.turn.clone(), self.view.clone(), page.clone());
        let taken = RcBlock::new(move |image: *mut NSImage, _: *mut NSError| {
            let mut now = turn.borrow_mut();
            if now.epoch != epoch {
                return;
            }
            let Some(size) = now.want.take() else {
                return;
            };
            let origin = now.origin;
            // WebKit owns the picture for the duration of the callback. One that
            // arrives after everything has landed is of no use.
            let image = unsafe { image.as_ref() }.filter(|_| now.shade > FAINT);
            let old = image.map(|image| {
                let old = NSImageView::initWithFrame(NSImageView::alloc(main), web.frame());
                old.setImageScaling(NSImageScaling::ScaleAxesIndependently);
                old.setImage(Some(image));
                old.setAlphaValue(now.shade);
                frame.addSubview(&old);
                old
            });
            now.picture = old;
            drop(now);
            hang(&frame, &web, origin, size);
        });
        unsafe {
            let config = WKSnapshotConfiguration::new(main);
            config.setAfterScreenUpdates(false);
            page.takeSnapshotWithConfiguration_completionHandler(Some(&config), &taken);
        }
    }
}

impl Drop for Frame {
    fn drop(&mut self) {
        self.turn.borrow_mut().drop_picture();
        self.view.removeFromSuperview();
    }
}

pub fn containers(_: &WebView) -> bool {
    objc2::available!(macos = 14.0)
}

pub fn verify_store(view: &WebView, expected: Option<[u8; 16]>) -> Result<()> {
    // Reject an unexpected fallback to the default store before loading any URL.
    unsafe {
        let store = view.webview().configuration().websiteDataStore();
        if !store.isPersistent() {
            return Err("WebKit selected a temporary store".into());
        }
        if objc2::available!(macos = 14.0) {
            let actual = store.identifier().map(|uuid| uuid.as_bytes());
            if actual != expected {
                return Err("Unexpected WebKit container store".into());
            }
        }
    }
    Ok(())
}

pub fn delete_store(
    _: &tao::window::Window,
    _: &WebView,
    id: [u8; 16],
    proxy: Proxy,
) -> Result<()> {
    use wry::WebViewExtDarwin;
    let sender = proxy.sender.clone();
    let target = proxy.target.get();
    WebView::remove_data_store(&id, move |result| {
        if result.is_err() {
            let _ = sender.send_event((target, Event::DeleteFailed));
        }
    });
    Ok(())
}

/// Erase cookies, site data and cache, and keep the store itself. `done` hears
/// when WebKit has finished.
pub fn clear_store(
    _: &tao::window::Window,
    _: &WebView,
    id: Option<[u8; 16]>,
    done: impl FnOnce(bool) + 'static,
) -> Result<Option<WebView>> {
    clear_data(id, done)?;
    Ok(None)
}

/// Where a container keeps its cookies and site data. The caller has checked that
/// this system can keep containers apart.
pub(super) fn store(id: Option<[u8; 16]>) -> Option<Retained<objc2_web_kit::WKWebsiteDataStore>> {
    use objc2_foundation::NSUUID;
    use objc2_web_kit::WKWebsiteDataStore;
    let main = MainThreadMarker::new()?;
    Some(unsafe {
        match id {
            Some(id) => WKWebsiteDataStore::dataStoreForIdentifier(&NSUUID::from_bytes(id), main),
            None => WKWebsiteDataStore::defaultDataStore(main),
        }
    })
}

pub(super) fn clear_data(id: Option<[u8; 16]>, done: impl FnOnce(bool) + 'static) -> Result<()> {
    use objc2_foundation::NSDate;
    use objc2_web_kit::WKWebsiteDataStore;
    let main = MainThreadMarker::new().ok_or("WebKit requires the main thread")?;
    let done = std::cell::Cell::new(Some(done));
    let finished = RcBlock::new(move || {
        if let Some(done) = done.take() {
            done(true);
        }
    });
    let store = store(id).ok_or("WebKit requires the main thread")?;
    unsafe {
        store.removeDataOfTypes_modifiedSince_completionHandler(
            &WKWebsiteDataStore::allWebsiteDataTypes(main),
            &NSDate::distantPast(),
            &finished,
        );
    }
    Ok(())
}

use objc2_app_kit::{
    NSAppearance, NSAppearanceCustomization, NSAppearanceNameAqua, NSAppearanceNameDarkAqua,
    NSAutoresizingMaskOptions, NSGlassEffectView, NSVisualEffectBlendingMode,
    NSVisualEffectMaterial, NSVisualEffectState, NSVisualEffectView, NSWindowOrderingMode,
};

/// One sheet of system glass. Liquid Glass is there from macOS 26. Before that
/// it is the vibrant material that blurs what lies behind it.
struct Glass {
    view: Retained<NSView>,
    liquid: Option<Retained<NSGlassEffectView>>,
}
impl Glass {
    fn new(main: MainThreadMarker, bounds: NSRect, blending: NSVisualEffectBlendingMode) -> Self {
        if objc2::available!(macos = 26.0) {
            let glass = NSGlassEffectView::initWithFrame(NSGlassEffectView::alloc(main), bounds);
            glass.setCornerRadius(0.);
            return Self {
                view: Retained::into_super(glass.clone()),
                liquid: Some(glass),
            };
        }
        let blur = NSVisualEffectView::initWithFrame(NSVisualEffectView::alloc(main), bounds);
        blur.setMaterial(NSVisualEffectMaterial::HUDWindow);
        blur.setBlendingMode(blending);
        // Glass that turns to flat gray with every click elsewhere is no glass.
        blur.setState(NSVisualEffectState::Active);
        Self {
            view: Retained::into_super(blur),
            liquid: None,
        }
    }
    fn round(&self, radius: f64) {
        if let Some(glass) = &self.liquid {
            glass.setCornerRadius(radius);
            return;
        }
        self.view.setWantsLayer(true);
        if let Some(layer) = self.view.layer() {
            layer.setCornerRadius(radius);
            layer.setMasksToBounds(true);
        }
    }
}

/// `base` shows the desktop behind the window. The other two lie over a web
/// page: `front` under a floating sidebar, `slab` under the command view.
pub struct Material {
    base: Glass,
    front: Glass,
    slab: Glass,
    rail: Retained<NSView>,
}
impl Material {
    pub fn new(_: &tao::window::Window, chrome: &WebView) -> Option<Self> {
        let main = MainThreadMarker::new()?;
        let web = chrome.webview();
        let parent = unsafe { web.superview() }?;
        let bounds = parent.bounds();
        let base = Glass::new(main, bounds, NSVisualEffectBlendingMode::BehindWindow);
        base.view.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        parent.addSubview_positioned_relativeTo(
            &base.view,
            NSWindowOrderingMode::Below,
            Some(&web),
        );
        // Keep the page as a sibling, behind a clipped strip of trusted
        // chrome while floating. Hit testing outside the strip stays in WebKit.
        let rail = NSView::initWithFrame(NSView::alloc(main), bounds);
        if objc2::available!(macos = 14.0) {
            rail.setClipsToBounds(true);
        }
        let within = || Glass::new(main, bounds, NSVisualEffectBlendingMode::WithinWindow);
        Some(Self {
            base,
            front: within(),
            slab: within(),
            rail,
        })
    }
    pub fn peek(&self, chrome: &WebView, width: u32, glass: bool) -> Result<()> {
        let parent = unsafe { self.base.view.superview() }.ok_or("No window for glass")?;
        let web = chrome.webview();
        let raised = unsafe { self.rail.superview() }.is_some();
        if width == 0 || !glass {
            if raised {
                parent.addSubview_positioned_relativeTo(
                    &web,
                    NSWindowOrderingMode::Above,
                    Some(&self.base.view),
                );
                self.front.view.removeFromSuperview();
                self.rail.removeFromSuperview();
                web.setFrame(parent.bounds());
            }
        } else {
            let mut rect = parent.bounds();
            rect.size.width = f64::from(width);
            self.front.view.setFrame(rect);
            self.rail.setFrame(rect);
            if !raised {
                parent.addSubview(&self.front.view);
                parent.addSubview(&self.rail);
                self.rail.addSubview(&web);
            }
            web.setFrame(parent.bounds());
        }
        Ok(())
    }
    /// Glass under the command view, which is a web view of its own. The
    /// numbers are x, y, width, height, corner radius and opacity in that view.
    pub fn slab(
        &self,
        over: &WebView,
        glass: bool,
        dark: bool,
        [x, y, w, h, radius, alpha]: [f64; 6],
    ) {
        let over = over.webview();
        let parent =
            unsafe { over.superview() }.filter(|_| glass && alpha > 0. && w > 1. && h > 1.);
        let Some(parent) = parent else {
            return self.slab.view.removeFromSuperview();
        };
        let look = if dark {
            NSAppearance::appearanceNamed(unsafe { NSAppearanceNameDarkAqua })
        } else {
            self.base.view.appearance()
        };
        if self.slab.view.appearance() != look {
            self.slab.view.setAppearance(look.as_deref());
        }
        let host = over.frame();
        let top = if parent.isFlipped() {
            host.origin.y + y
        } else {
            host.origin.y + host.size.height - y - h
        };
        self.slab.view.setFrame(NSRect::new(
            NSPoint::new(host.origin.x + x, top),
            NSSize::new(w, h),
        ));
        self.slab.round(radius.min(h / 2.));
        self.slab.view.setAlphaValue(alpha.min(1.));
        if unsafe { self.slab.view.superview() }.is_none() {
            parent.addSubview_positioned_relativeTo(
                &self.slab.view,
                NSWindowOrderingMode::Below,
                Some(&over),
            );
        }
    }
    pub fn set(&self, on: bool) -> bool {
        self.base.view.setHidden(!on);
        true
    }
    pub fn dark(&self, _: bool) {}
    /// Glass follows the light or dark paper chosen in floe, not the system.
    pub fn edge(&self, rgb: u32) {
        let name = unsafe {
            if dark_paper(rgb) {
                NSAppearanceNameDarkAqua
            } else {
                NSAppearanceNameAqua
            }
        };
        let look = NSAppearance::appearanceNamed(name);
        for glass in [&self.base, &self.front, &self.slab] {
            glass.view.setAppearance(look.as_deref());
        }
    }
}

pub fn dark_paper(rgb: u32) -> bool {
    let [_, r, g, b] = rgb.to_be_bytes();
    u32::from(r) + u32::from(g) + u32::from(b) < 3 * 128
}

#[test]
fn glass_follows_the_paper() {
    assert!(dark_paper(0x11_0F_0D));
    assert!(!dark_paper(0xFC_F8_F2));
}
