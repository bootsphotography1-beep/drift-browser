//! The menu bar. `menubar.rs` says what is in it.
//!
//! A plain Command key is taken by the monitor in `macos.rs` before AppKit looks for
//! it here. The menu names it, and acts for the pointer and for the other keys.
use super::{
    menubar::{self, Does, Front, Now, With},
    platform, popup, Command, Event, Proxy, Result,
};
use floe::update::Phase;
use objc2::{
    define_class, msg_send,
    rc::{Retained, Weak},
    runtime::{NSObjectProtocol, Sel},
    sel, DefinedClass, MainThreadMarker, MainThreadOnly,
};
use objc2_app_kit::{
    NSApplication, NSEventModifierFlags as Flags, NSMenu, NSMenuItem, NSWindow, NSWindowStyleMask,
};
use objc2_foundation::{ns_string, NSObject, NSString, NSUserDefaults};
use objc2_web_kit::WKWebView;
use std::cell::{Cell, RefCell};
use wry::{WebView, WebViewExtMacOS};

struct Ivars {
    proxy: Proxy,
    /// The window of floe itself.
    window: Weak<NSWindow>,
}

define_class!(
    /// Hears of every item that runs a command.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Ivars]
    struct Target;

    unsafe impl NSObjectProtocol for Target {}

    impl Target {
        #[unsafe(method(floeRun:))]
        fn run(&self, item: &NSMenuItem) {
            let Some(command) = command(item) else { return };
            let front = self.front();
            if !menubar::allowed(&command, front, now()) {
                return;
            }
            match front {
                Front::Main => {
                    // Whatever it does would not be seen in the Dock.
                    if let Some(window) = self.ivars().window.load().filter(|w| w.isMiniaturized()) {
                        window.deminiaturize(None);
                    }
                    platform::issue(&self.ivars().proxy, command);
                }
                Front::Popup(id) => {
                    let _ = self.ivars().proxy.send_event(Event::Popup(id, popup::News::Closed));
                }
                Front::Other(_) => {
                    let app = NSApplication::sharedApplication(self.mtm());
                    if let Some(window) = app.keyWindow() {
                        window.performClose(None);
                    }
                }
                Front::Modal => {}
            }
        }

        #[unsafe(method(validateMenuItem:))]
        fn validate(&self, item: &NSMenuItem) -> bool {
            command(item).is_some_and(|command| {
                let now = now();
                if let Some(title) = menubar::title(&command, now) {
                    item.setTitle(&NSString::from_str(title));
                }
                menubar::allowed(&command, self.front(), now)
            })
        }
    }
);

impl Target {
    fn new(main: MainThreadMarker, ivars: Ivars) -> Retained<Self> {
        let this = Self::alloc(main).set_ivars(ivars);
        // NSObject's initializer has this signature.
        unsafe { msg_send![super(this), init] }
    }

    fn front(&self) -> Front {
        let app = NSApplication::sharedApplication(self.mtm());
        if app.modalWindow().is_some() {
            return Front::Modal;
        }
        // Without a key window the main one is hidden, in the Dock, or behind another app.
        app.keyWindow().map_or(Front::Main, |key| self.kind(&key))
    }

    fn kind(&self, window: &NSWindow) -> Front {
        if let Some(id) = popup::popup_of(window) {
            Front::Popup(id)
        } else if (self.ivars().window.load()).is_some_and(|own| std::ptr::eq(&*own, window)) {
            // A sheet can lie on it without having the keyboard.
            match window.attachedSheet() {
                Some(_) => Front::Other(false),
                None => Front::Main,
            }
        } else {
            Front::Other(window.styleMask().contains(NSWindowStyleMask::Closable))
        }
    }
}

thread_local! {
    /// Menu items do not hold their target.
    static TARGET: RefCell<Option<Retained<Target>>> = const { RefCell::new(None) };
    static NOW: Cell<Now> = const { Cell::new(Now {
        setup: true, page: false, back: false, forward: false, restore: false, sidebar: false,
        update: Phase::Idle,
    }) };
    static PAGE: RefCell<Weak<WKWebView>> = RefCell::default();
}

fn command(item: &NSMenuItem) -> Option<Command> {
    let nth = usize::try_from(item.tag()).ok()?;
    match menubar::items().nth(nth)?.does {
        Does::Run(command) => Some(command()),
        Does::Native(_) => None,
    }
}

/// The page itself knows best where it can go.
fn now() -> Now {
    let page = PAGE.with_borrow(Weak::load);
    Now {
        page: page.is_some(),
        back: page.as_ref().is_some_and(|p| unsafe { p.canGoBack() }),
        forward: page.as_ref().is_some_and(|p| unsafe { p.canGoForward() }),
        ..NOW.get()
    }
}

/// Called after each event, for the items that depend on it.
pub fn tell(setup: bool, restore: bool, sidebar: bool, update: Phase, page: Option<&WebView>) {
    NOW.set(Now {
        setup,
        restore,
        sidebar,
        update,
        ..Now::default()
    });
    PAGE.set(page.map_or_else(Weak::default, |view| {
        Weak::from_retained(&Retained::into_super(view.webview()))
    }));
}

/// The window a key was meant for, as far as shortcuts are concerned.
pub fn meant_for(window: Option<&NSWindow>) -> Front {
    TARGET.with_borrow(|target| match (target, window) {
        (Some(target), Some(window)) => target.kind(window),
        (Some(target), None) => target.front(),
        _ => Front::Main,
    })
}

/// tao starts without a menu bar, and without one no edit shortcut works.
pub fn install(chrome: &WebView, proxy: Proxy) -> Result<()> {
    let main = MainThreadMarker::new().ok_or("Expected main thread")?;
    let window = chrome.webview().window().ok_or("Missing window")?;
    let target = Target::new(
        main,
        Ivars {
            proxy,
            window: Weak::from_retained(&window),
        },
    );
    // floe has tabs of its own, so AppKit's stay out of the menus.
    NSWindow::setAllowsAutomaticWindowTabbing(false, main);
    let app = NSApplication::sharedApplication(main);
    let bar = NSMenu::new(main);
    let mut tag = 0;
    for (title, items) in menubar::BAR {
        let title_ns = NSString::from_str(title);
        let menu = NSMenu::initWithTitle(NSMenu::alloc(main), &title_ns);
        for entry in *items {
            let Some(entry) = entry else {
                menu.addItem(&NSMenuItem::separatorItem(main));
                continue;
            };
            let action = match entry.does {
                Does::Run(_) => sel!(floeRun:),
                Does::Native(action) => Sel::register(action),
            };
            // Every action is one of `Target` or a standard one, which AppKit
            // validates by its sender.
            let item = unsafe {
                NSMenuItem::initWithTitle_action_keyEquivalent(
                    NSMenuItem::alloc(main),
                    &NSString::from_str(entry.title),
                    Some(action),
                    &NSString::from_str(entry.key),
                )
            };
            item.setKeyEquivalentModifierMask(match entry.with {
                With::Command => Flags::Command,
                With::Shift => Flags::Command | Flags::Shift,
                With::Option => Flags::Command | Flags::Option,
            });
            item.setTag(tag);
            tag += 1;
            if matches!(entry.does, Does::Run(_)) {
                // `TARGET` keeps it for as long as the menu bar is there.
                unsafe { item.setTarget(Some(&target)) };
            }
            menu.addItem(&item);
        }
        let head = NSMenuItem::new(main);
        head.setTitle(&title_ns);
        head.setSubmenu(Some(&menu));
        bar.addItem(&head);
        // AppKit lists the open windows in one and puts its search in the other.
        match *title {
            menubar::WINDOW => app.setWindowsMenu(Some(&menu)),
            menubar::HELP => app.setHelpMenu(Some(&menu)),
            _ => {}
        }
    }
    TARGET.set(Some(target));
    app.setMainMenu(Some(&bar));
    Ok(())
}

/// WebKit's own inspector, for one page, because somebody picked it in the menu.
/// Until then no page can be inspected, and closing it here ends that again. It is
/// never open to Safari or another process (`isInspectable`), and never asked for
/// the views of floe itself.
pub fn inspect(view: &WebView) -> Result<()> {
    use objc2::runtime::AnyObject;
    let view = view.webview();
    let settings = unsafe { view.configuration().preferences() };
    if !view.respondsToSelector(sel!(_inspector))
        || !settings.respondsToSelector(sel!(_setDeveloperExtrasEnabled:))
    {
        return Err("This WebKit has no inspector".into());
    }
    let allow = |on: bool| {
        let _: () = unsafe { msg_send![&*settings, _setDeveloperExtrasEnabled: on] };
    };
    let tool: Option<Retained<AnyObject>> = unsafe { msg_send![&*view, _inspector] };
    let tool = tool.ok_or("This page has no inspector")?;
    for name in [sel!(show), sel!(close), sel!(isVisible)] {
        let known: bool = unsafe { msg_send![&*tool, respondsToSelector: name] };
        if !known {
            return Err("This WebKit has another inspector".into());
        }
    }
    let open: bool = unsafe { msg_send![&*tool, isVisible] };
    if open {
        let _: () = unsafe { msg_send![&*tool, close] };
        allow(false);
    } else {
        allow(true);
        // A window of its own. Inside this one, which WebKit picks when there is room,
        // it would move the page, which floe places. `detach` only works once it is up.
        NSUserDefaults::standardUserDefaults().setBool_forKey(
            false,
            ns_string!("__WebInspectorPageGroupLevel1__.WebKit2InspectorStartsAttached"),
        );
        let _: () = unsafe { msg_send![&*tool, show] };
    }
    Ok(())
}
