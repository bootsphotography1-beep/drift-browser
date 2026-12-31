//! Windows that a page opens for itself, such as "Sign in with Google".
//!
//! A popup shares the profile, the process group and `window.opener` with the
//! tab that asked for it. It belongs to that tab and closes with it.
use super::{
    address,
    downloads::{self, Desk, Origin},
    Event, Proxy, Result, TabId, BLANK,
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
use url::Url;
use wry::{PageLoadEvent, WebViewBuilder};

#[derive(Debug)]
pub enum News {
    Title(String),
    /// Another document is shown. Its title is not known yet.
    Page,
    Closed,
}

struct Popup {
    id: u32,
    opener: TabId,
    title: String,
    /// Another document than the empty first one was shown.
    used: bool,
    native: native::Native,
    _downloads: downloads::Watch,
}

/// The popups of one window. Page callbacks hold it weakly, because the views
/// that own those callbacks live in here.
pub struct Popups {
    desk: Rc<Desk>,
    open: RefCell<Vec<Popup>>,
    /// Closed ones that still have a download running.
    parked: RefCell<Vec<Popup>>,
    next: Cell<u32>,
    #[cfg(windows)]
    asked: RefCell<Vec<native::Ask>>,
    /// Tabs whose page WebKit already holds, on their way to the window.
    #[cfg(target_os = "macos")]
    opened: RefCell<Vec<native::Opened>>,
    /// Ids for the next of them. WebKit does not wait for the window to give one.
    #[cfg(target_os = "macos")]
    spare: RefCell<Vec<TabId>>,
    #[cfg(target_os = "macos")]
    pub dialogs: super::dialogs::Dialogs,
}

impl Popups {
    pub fn new(desk: Rc<Desk>) -> Self {
        Self {
            desk,
            open: RefCell::default(),
            parked: RefCell::default(),
            next: Cell::default(),
            #[cfg(windows)]
            asked: RefCell::default(),
            #[cfg(target_os = "macos")]
            opened: RefCell::default(),
            #[cfg(target_os = "macos")]
            spare: RefCell::default(),
            #[cfg(target_os = "macos")]
            dialogs: Default::default(),
        }
    }

    /// Close it now, or as soon as its download has ended.
    fn put_away(&self, popup: Popup) {
        #[cfg(target_os = "macos")]
        self.dialogs.forget(Origin {
            tab: popup.opener,
            popup: Some(popup.id),
        });
        if self.desk.holds_popup(popup.id) {
            popup.native.hide();
            // WebView2 does not end a download whose window still waits for a page.
            let _ = popup.native.view.load_url(BLANK);
            self.parked.borrow_mut().push(popup);
        }
    }

    pub fn unpark(&self) {
        let (stay, gone) =
            (self.parked.take().into_iter()).partition(|p| self.desk.holds_popup(p.id));
        self.parked.replace(stay);
        drop::<Vec<Popup>>(gone);
    }

    /// Whether it has only ever been empty.
    pub fn unused(&self, id: u32) -> bool {
        self.open.borrow().iter().any(|p| p.id == id && !p.used)
    }

    fn id(&self) -> u32 {
        self.next.set(self.next.get().wrapping_add(1));
        self.next.get()
    }

    /// Whether a page still waits to ask something. It may not sleep over that.
    pub fn asks(&self, tab: TabId) -> bool {
        #[cfg(target_os = "macos")]
        return self.dialogs.holds(tab);
        #[cfg(not(target_os = "macos"))]
        {
            let _ = tab;
            false
        }
    }

    #[cfg(target_os = "macos")]
    pub fn origin(&self, id: u32) -> Option<Origin> {
        let open = self.open.borrow();
        let popup = open.iter().find(|p| p.id == id)?;
        Some(Origin {
            tab: popup.opener,
            popup: Some(id),
        })
    }

    /// Tabs with an open popup that may still answer them.
    pub fn answering(&self) -> std::collections::HashSet<TabId> {
        self.open.borrow().iter().map(|p| p.opener).collect()
    }

    /// Close every popup whose tab is not kept. The views go after the borrow
    /// has ended, since closing a window can call back in here.
    pub fn retain(&self, keep: impl Fn(TabId) -> bool) {
        let (stay, gone) = self.open.take().into_iter().partition(|p| keep(p.opener));
        self.open.replace(stay);
        let gone: Vec<Popup> = gone;
        gone.into_iter().for_each(|p| self.put_away(p));
    }

    /// Returns the tab to go back to, if the popup had the keyboard.
    pub fn close(&self, id: u32) -> Option<TabId> {
        let at = self.open.borrow().iter().position(|p| p.id == id)?;
        let gone = self.open.borrow_mut().remove(at);
        let back = gone.native.focused().then_some(gone.opener);
        self.put_away(gone);
        back
    }

    pub fn describe(&self, id: u32, title: String) {
        if let Some(popup) = self.open.borrow_mut().iter_mut().find(|p| p.id == id) {
            popup.title = title;
            let url = super::platform::shown(&popup.native.view).unwrap_or_default();
            popup.used |= !url.is_empty() && url != BLANK;
            popup.native.name(&caption(&url, &popup.title));
        }
    }
}

/// Only pages that a tab could show, and the empty page a site fills later.
fn allowed(url: &str) -> bool {
    url.is_empty() || url == BLANK || Url::parse(url).is_ok_and(|u| address::permitted(&u))
}

/// A site that may have no https gets a tab of its own, where the address field
/// can say so. It is not tied to the page that opened it.
fn without_https(proxy: &Proxy, opener: TabId, url: &str) {
    if let Some(url) = Url::parse(url).ok().filter(address::viewable) {
        let _ = proxy.send_event(Event::Plain(opener, url, true));
    }
}

/// What a page asked of its window besides the address.
#[derive(Debug, Default, Clone, Copy)]
struct Features {
    /// The engine reads the features as those of a popup, as with `popup` alone.
    popup: bool,
    width: Option<f64>,
    height: Option<f64>,
}

impl Features {
    /// A window of its own is for a page that asks for one, and for a sign-in.
    /// Everything else is a tab, as in any browser.
    fn window(&self, url: &str) -> bool {
        self.popup || self.width.is_some() || self.height.is_some() || signs_in(url)
    }
}

/// The step of a sign-in that answers the page that opened it. Other pages of
/// the same hosts, such as a list of accounts that leads on to a site, are not.
fn signs_in(url: &str) -> bool {
    let Ok(url) = Url::parse(url) else {
        return false;
    };
    let path = url.path();
    let under = |roots: &[&str]| roots.iter().any(|root| path.starts_with(root));
    url.scheme() == "https"
        && match url.host_str().unwrap_or_default() {
            "accounts.google.com" => under(&["/o/oauth2/", "/gsi/", "/signin/oauth"]),
            "appleid.apple.com" => under(&["/auth/"]),
            "login.microsoftonline.com" | "login.live.com" => {
                path.contains("/oauth2/") || under(&["/oauth20_"])
            }
            "github.com" => under(&["/login/oauth/"]),
            _ => false,
        }
}

/// The size a page asked for, kept usable and on the screen.
fn fit(asked: &Features, url: &str, room: (f64, f64)) -> (f64, f64) {
    let usual = if signs_in(url) {
        (520., 680.)
    } else {
        (980., 760.)
    };
    let w = asked.width.filter(|w| *w > 0.).unwrap_or(usual.0);
    let h = asked.height.filter(|h| *h > 0.).unwrap_or(usual.1);
    (
        w.max(360.).min(room.0.max(360.)),
        h.max(320.).min(room.1.max(320.)),
    )
}

/// A popup has no address bar, so its title starts with the site. A long host
/// keeps its end, which is the part that says who owns it.
pub(super) fn caption(url: &str, title: &str) -> String {
    let Some(url) = Url::parse(url).ok().filter(address::permitted) else {
        return "floe".into();
    };
    let host = url.host_str().unwrap_or_default();
    let skip = host.chars().count().saturating_sub(48);
    let mut name = String::new();
    if url.scheme() == "http" {
        name.push_str("http://");
    }
    if skip > 0 {
        name.push('…');
    }
    name.extend(host.chars().skip(skip));
    let title: String = title.chars().filter(|c| !c.is_control()).take(80).collect();
    if !title.trim().is_empty() {
        name.push_str(" · ");
        name.push_str(title.trim());
    }
    name
}

/// The same limits as a page in a tab.
fn dress<'a>(builder: WebViewBuilder<'a>, id: u32, proxy: &Proxy) -> WebViewBuilder<'a> {
    let (title, load) = (proxy.clone(), proxy.clone());
    builder
        .with_navigation_handler(|url| allowed(&url))
        .with_document_title_changed_handler(move |text| {
            let _ = title.send_event(Event::Popup(id, News::Title(text)));
        })
        .with_on_page_load_handler(move |phase, _| {
            if matches!(phase, PageLoadEvent::Started) {
                let _ = load.send_event(Event::Popup(id, News::Page));
            }
        })
}

#[cfg(target_os = "macos")]
#[cfg(test)]
pub use native::Anchor;
#[cfg(windows)]
pub use native::{listen, open};
#[cfg(target_os = "macos")]
pub use native::{owner, popup_of, Host};

#[cfg(target_os = "macos")]
mod native {
    use super::*;
    use crate::desktop::{
        dialogs::{site, Kind},
        offer, page, platform, Observation,
    };
    use block2::DynBlock;
    use objc2::{
        define_class, msg_send,
        rc::{Retained, Weak as WeakRef},
        runtime::{AnyObject, Bool, NSObject, NSObjectProtocol, ProtocolObject, Sel},
        sel, DefinedClass, MainThreadMarker, MainThreadOnly,
    };
    use objc2_app_kit::{
        NSAutoresizingMaskOptions, NSBackingStoreType, NSEvent, NSView, NSWindow, NSWindowDelegate,
        NSWindowOrderingMode, NSWindowStyleMask,
    };
    use objc2_foundation::{NSNotification, NSPoint, NSRect, NSSize, NSString};
    use objc2_web_kit::{
        WKFrameInfo, WKNavigationAction, WKUIDelegate, WKUserContentController, WKWebView,
        WKWebViewConfiguration, WKWindowFeatures,
    };
    use std::{ptr::NonNull, rc::Weak};
    use wry::{
        dpi::{LogicalPosition, LogicalSize},
        raw_window_handle::{
            AppKitWindowHandle, HandleError, HasWindowHandle, RawWindowHandle, WindowHandle,
        },
        Rect, WebView, WebViewBuilderExtMacos, WebViewExtMacOS,
    };

    pub struct Native {
        pub view: WebView,
        window: Retained<NSWindow>,
        parent: WeakRef<NSWindow>,
        _host: Retained<Host>,
    }

    /// The page of a tab that another page opened. WebKit loads it by itself.
    pub struct Opened {
        pub id: TabId,
        pub opener: TabId,
        pub url: String,
        // Declared first, so the view goes before its delegate.
        pub view: WebView,
        pub host: Retained<Host>,
    }

    impl Popups {
        /// Ids for tabs that pages will open.
        pub fn reserve(&self, mut id: impl FnMut() -> TabId) {
            let mut spare = self.spare.borrow_mut();
            while spare.len() < 4 {
                spare.push(id());
            }
        }
        pub fn window(&self, id: u32) -> Option<Retained<NSWindow>> {
            let open = self.open.borrow();
            let popup = open.iter().find(|p| p.id == id)?;
            Some(popup.native.window.clone())
        }
        pub fn opened(&self, id: TabId) -> Option<Opened> {
            let mut opened = self.opened.borrow_mut();
            let at = opened.iter().position(|o| o.id == id)?;
            Some(opened.remove(at))
        }
    }

    impl Native {
        pub fn focused(&self) -> bool {
            self.window.isKeyWindow()
        }
        pub fn name(&self, title: &str) {
            self.window.setTitle(&NSString::from_str(title));
        }
        pub fn hide(&self) {
            self.window.setDelegate(None);
            if let Some(parent) = self.parent.load() {
                parent.removeChildWindow(&self.window);
            }
            self.window.orderOut(None);
        }
    }

    impl Drop for Native {
        fn drop(&mut self) {
            let focused = self.focused();
            self.window.setDelegate(None);
            if let Some(parent) = self.parent.load() {
                parent.removeChildWindow(&self.window);
                if focused {
                    parent.makeKeyWindow();
                }
            }
            self.window.close();
        }
    }

    pub struct Ivars {
        popups: Weak<Popups>,
        proxy: Proxy,
        opener: TabId,
        profile: Option<[u8; 16]>,
        /// Set when this view is itself a popup.
        popup: Option<u32>,
        /// wry's delegate, which picks files and answers for the camera.
        rest: Retained<ProtocolObject<dyn WKUIDelegate>>,
    }

    define_class!(
        /// Opens and closes windows for one web view, and leaves everything
        /// else that WebKit asks to wry.
        // SAFETY: NSObject has no subclassing requirements and Host has no Drop.
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        #[ivars = Ivars]
        #[name = "FloePageHost"]
        pub struct Host;

        impl Host {
            #[unsafe(method(respondsToSelector:))]
            fn responds(&self, name: Sel) -> bool {
                let own: bool = unsafe { msg_send![super(self), respondsToSelector: name] };
                own || self.ivars().rest.respondsToSelector(name)
            }
            #[unsafe(method(forwardingTargetForSelector:))]
            fn forward(&self, _: Sel) -> *const AnyObject {
                Retained::as_ptr(&self.ivars().rest).cast()
            }
        }

        unsafe impl NSObjectProtocol for Host {}

        unsafe impl WKUIDelegate for Host {
            #[unsafe(method_id(webView:createWebViewWithConfiguration:forNavigationAction:windowFeatures:))]
            fn create(
                &self,
                view: &WKWebView,
                config: &WKWebViewConfiguration,
                action: &WKNavigationAction,
                features: &WKWindowFeatures,
            ) -> Option<Retained<WKWebView>> {
                self.open(view, config, action, features)
                    .unwrap_or_else(|_| {
                        eprintln!("floe: popup refused");
                        None
                    })
            }

            #[unsafe(method(webViewDidClose:))]
            fn did_close(&self, _: &WKWebView) {
                self.closed();
            }

            // Without these WebKit answers for the user: no, and at once.
            #[unsafe(method(webView:runJavaScriptAlertPanelWithMessage:initiatedByFrame:completionHandler:))]
            fn alert(
                &self,
                _: &WKWebView,
                text: &NSString,
                frame: &WKFrameInfo,
                done: &DynBlock<dyn Fn()>,
            ) {
                let done = done.copy();
                self.question(frame, Kind::Alert, text, move |_| done.call(()));
            }

            #[unsafe(method(webView:runJavaScriptConfirmPanelWithMessage:initiatedByFrame:completionHandler:))]
            fn confirm(
                &self,
                _: &WKWebView,
                text: &NSString,
                frame: &WKFrameInfo,
                done: &DynBlock<dyn Fn(Bool)>,
            ) {
                let done = done.copy();
                self.question(frame, Kind::Confirm, text, move |answer| {
                    done.call((Bool::new(answer.is_some()),));
                });
            }

            #[unsafe(method(webView:runJavaScriptTextInputPanelWithPrompt:defaultText:initiatedByFrame:completionHandler:))]
            fn prompt(
                &self,
                _: &WKWebView,
                text: &NSString,
                filled: Option<&NSString>,
                frame: &WKFrameInfo,
                done: &DynBlock<dyn Fn(*mut NSString)>,
            ) {
                let done = done.copy();
                let filled = filled.map(|s| s.to_string()).unwrap_or_default();
                self.question(frame, Kind::Prompt(filled), text, move |answer| {
                    let answer = answer.map(|s| NSString::from_str(&s));
                    let text = answer.as_ref().map_or(std::ptr::null(), Retained::as_ptr);
                    done.call((text.cast_mut(),));
                });
            }
        }

        unsafe impl NSWindowDelegate for Host {
            #[unsafe(method(windowWillClose:))]
            fn will_close(&self, _: &NSNotification) {
                self.closed();
            }
        }
    );

    impl Host {
        /// Take over from wry as the delegate of `view`. WebKit does not
        /// retain it, so it has to live as long as the view.
        pub fn attach(
            view: &WebView,
            popups: Weak<Popups>,
            proxy: Proxy,
            opener: TabId,
            profile: Option<[u8; 16]>,
            popup: Option<u32>,
        ) -> Result<Retained<Self>> {
            let main = MainThreadMarker::new().ok_or("WebKit requires the main thread")?;
            let web = view.webview();
            let rest = unsafe { web.UIDelegate() }.ok_or("No WebKit delegate")?;
            let host = Self::alloc(main).set_ivars(Ivars {
                popups,
                proxy,
                opener,
                profile,
                popup,
                rest,
            });
            let host: Retained<Self> = unsafe { msg_send![super(host), init] };
            unsafe {
                web.setUIDelegate(Some(ProtocolObject::from_ref(&*host)));
                // WebKit then opens a window only for a click or a key press.
                web.configuration()
                    .preferences()
                    .setJavaScriptCanOpenWindowsAutomatically(false);
            }
            Ok(host)
        }

        /// The shell shows it as soon as the page can be seen.
        fn question(
            &self,
            frame: &WKFrameInfo,
            kind: Kind,
            text: &NSString,
            reply: impl FnOnce(Option<String>) + 'static,
        ) {
            let me = self.ivars();
            let Some(popups) = me.popups.upgrade() else {
                return reply(None);
            };
            let from = Origin {
                tab: me.opener,
                popup: me.popup,
            };
            let origin = unsafe { frame.securityOrigin() };
            let (scheme, host) = unsafe { (origin.protocol(), origin.host()) };
            let site = site(&scheme.to_string(), &host.to_string());
            if (popups.dialogs).ask(from, site, kind, &text.to_string(), reply) {
                let _ = me.proxy.send_event(Event::Dialog);
            }
        }

        /// The view is still on the stack here, so it goes on the next turn.
        fn closed(&self) {
            let me = self.ivars();
            let _ = me.proxy.send_event(match me.popup {
                Some(id) => Event::Popup(id, News::Closed),
                None => Event::Shut(me.opener),
            });
        }

        fn open(
            &self,
            view: &WKWebView,
            config: &WKWebViewConfiguration,
            action: &WKNavigationAction,
            features: &WKWindowFeatures,
        ) -> Result<Option<Retained<WKWebView>>> {
            let me = self.ivars();
            let main = self.mtm();
            let (url, asked) = unsafe {
                (
                    (action.request().URL())
                        .and_then(|url| url.absoluteString())
                        .map_or_else(String::new, |url| url.to_string()),
                    Features {
                        popup: wants_popup(features),
                        width: features.width().map(|w| w.doubleValue()),
                        height: features.height().map(|h| h.doubleValue()),
                    },
                )
            };
            if !allowed(&url) {
                without_https(&me.proxy, me.opener, &url);
                return Ok(None);
            }
            // Return a related view even for target=_blank. WebKit keeps
            // the request and applies rel=opener/noopener and referrer policy.
            let popups = me.popups.upgrade().ok_or("The window is closing")?;
            let parent = view.window().ok_or("The page is not on screen")?;

            // Everything WebKit put in the configuration stays: the store, the
            // process group and the opener. Only the scripts of the tab, which
            // report to the tab, are left out.
            let controller = unsafe { WKUserContentController::new(main) };
            platform::block(&controller, &me.proxy)?;
            unsafe { config.setUserContentController(&controller) };
            if !asked.window(&url) {
                let window = match me.popup {
                    Some(_) => parent.parentWindow().ok_or("The window is closing")?,
                    None => parent,
                };
                return self.tab(&popups, &window, view, config, url).map(Some);
            }
            let id = popups.id();

            let around = parent.frame();
            let room = parent.screen().map_or(around, |s| s.visibleFrame());
            let (w, h) = fit(&asked, &url, (room.size.width, room.size.height - 28.));
            let middle = |from: f64, length: f64, own: f64, low: f64, space: f64| {
                (from + (length - own) / 2.).clamp(low, low + (space - own).max(0.))
            };
            let rect = NSRect::new(
                NSPoint::new(
                    middle(
                        around.origin.x,
                        around.size.width,
                        w,
                        room.origin.x,
                        room.size.width,
                    ),
                    middle(
                        around.origin.y,
                        around.size.height,
                        h,
                        room.origin.y,
                        room.size.height - 28.,
                    ),
                ),
                NSSize::new(w, h),
            );
            let window = unsafe {
                NSWindow::initWithContentRect_styleMask_backing_defer(
                    NSWindow::alloc(main),
                    rect,
                    NSWindowStyleMask::Titled
                        | NSWindowStyleMask::Closable
                        | NSWindowStyleMask::Resizable,
                    NSBackingStoreType::Buffered,
                    false,
                )
            };
            // Native owns the window. AppKit must not release it as well.
            unsafe { window.setReleasedWhenClosed(false) };
            window.setTitle(&NSString::from_str(&caption(&url, "")));

            let content = window.contentView().ok_or("No content view")?;
            let builder = WebViewBuilder::new()
                .with_webview_configuration(config.into())
                .with_user_agent(platform::desktop())
                // Only then does wry turn a response into a download. Desk decides.
                .with_download_started_handler(|_, _| false);
            // Safari could not answer the page behind this window. The offer is made
            // for that page, and this is all that the window can say to it.
            let (opener, asks) = (me.opener, me.proxy.clone());
            let builder = platform::watch_passkeys(builder).with_ipc_handler(move |request| {
                if let Ok(Observation::Passkey) = serde_json::from_str(request.body()) {
                    let _ = asks.send_event(Event::PasskeyBehind(opener));
                }
            });
            let built = dress(builder, id, &me.proxy).build_as_child(&Anchor(content.clone()))?;
            platform::verify_store(&built, me.profile)?;
            let from = Origin {
                tab: me.opener,
                popup: Some(id),
            };
            let watch = downloads::listen(&built, &popups.desk, me.proxy.clone(), from)?;
            let host = Self::attach(
                &built,
                me.popups.clone(),
                me.proxy.clone(),
                me.opener,
                me.profile,
                Some(id),
            )?;
            let page = built.webview();
            page.setFrame(content.bounds());
            page.setAutoresizingMask(
                NSAutoresizingMaskOptions::ViewWidthSizable
                    | NSAutoresizingMaskOptions::ViewHeightSizable,
            );
            window.setDelegate(Some(ProtocolObject::from_ref(&*host)));
            unsafe { parent.addChildWindow_ordered(&window, NSWindowOrderingMode::Above) };
            window.makeKeyAndOrderFront(None);
            window.makeFirstResponder(Some(&page));
            popups.open.borrow_mut().push(Popup {
                id,
                opener: me.opener,
                title: String::new(),
                used: false,
                native: Native {
                    view: built,
                    window,
                    parent: WeakRef::from_retained(&parent),
                    _host: host,
                },
                _downloads: watch,
            });
            Ok(Some(Retained::into_super(page)))
        }

        /// A tab for a page that `view` opens. WebKit wants its view now, or
        /// the page is told that its window was blocked. The shell gives it a
        /// place in the window on the next turn.
        fn tab(
            &self,
            popups: &Popups,
            window: &NSWindow,
            view: &WKWebView,
            config: &WKWebViewConfiguration,
            url: String,
        ) -> Result<Retained<WKWebView>> {
            let me = self.ivars();
            let id = (popups.spare.borrow_mut().pop()).ok_or("Too many tabs at once")?;
            let content = window.contentView().ok_or("No content view")?;
            let size = view.frame().size;
            let builder = WebViewBuilder::new()
                .with_webview_configuration(config.into())
                .with_user_agent(platform::desktop())
                // Only then does wry turn a response into a download. Desk decides.
                .with_download_started_handler(|_, _| false)
                .with_bounds(Rect {
                    position: LogicalPosition::new(0., 0.).into(),
                    size: LogicalSize::new(size.width.max(1.), size.height.max(1.)).into(),
                });
            let built = page(builder, id, &me.proxy).build_as_child(&Anchor(content))?;
            platform::verify_store(&built, me.profile)?;
            offer::watch(&built, me.proxy.clone(), id)?;
            let host = Self::attach(
                &built,
                me.popups.clone(),
                me.proxy.clone(),
                id,
                me.profile,
                None,
            )?;
            let page = built.webview();
            popups.opened.borrow_mut().push(Opened {
                id,
                opener: me.opener,
                url,
                view: built,
                host,
            });
            let _ = me.proxy.send_event(Event::Opened(id));
            Ok(Retained::into_super(page))
        }
    }

    /// WebKit's public features say nothing about `popup` without a size. Its
    /// own reading of them does, and is left alone should it ever go away.
    fn wants_popup(features: &WKWindowFeatures) -> bool {
        let name = sel!(_wantsPopup);
        features.respondsToSelector(name) && unsafe { msg_send![features, _wantsPopup] }
    }

    /// The popup an event was sent to.
    pub fn owner(event: &NSEvent) -> Option<u32> {
        popup_of(&*event.window(MainThreadMarker::new()?)?)
    }

    /// The popup that a window belongs to.
    pub fn popup_of(window: &NSWindow) -> Option<u32> {
        let host = window.delegate()?;
        let host: &AnyObject = (*host).as_ref();
        host.downcast_ref::<Host>()?.ivars().popup
    }

    pub struct Anchor(pub Retained<NSView>);
    impl HasWindowHandle for Anchor {
        fn window_handle(&self) -> std::result::Result<WindowHandle<'_>, HandleError> {
            let view = NonNull::from(&*self.0).cast();
            // The view outlives the borrow of this handle.
            Ok(unsafe {
                WindowHandle::borrow_raw(RawWindowHandle::AppKit(AppKitWindowHandle::new(view)))
            })
        }
    }
}

#[cfg(windows)]
mod native {
    use super::*;
    use crate::desktop::{platform, window_bounds, Message, Shell};
    use std::rc::Rc;
    use tao::{
        dpi::{LogicalSize, PhysicalPosition},
        event::WindowEvent,
        event_loop::EventLoopWindowTarget,
        platform::windows::{WindowBuilderExtWindows, WindowExtWindows},
        window::{Window, WindowBuilder, WindowId},
    };
    use webview2_com::{
        take_pwstr, AcceleratorKeyPressedEventHandler, Microsoft::Web::WebView2::Win32::*,
        NewWindowRequestedEventHandler, WindowCloseRequestedEventHandler,
    };
    use windows::{
        core::PWSTR,
        Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL},
    };
    use wry::{WebView, WebViewBuilderExtWindows, WebViewExtWindows};

    pub struct Native {
        // Declared first, so the view goes before its window.
        pub view: WebView,
        window: Window,
    }

    impl Native {
        pub fn focused(&self) -> bool {
            self.window.is_focused()
        }
        pub fn name(&self, title: &str) {
            self.window.set_title(title);
        }
        pub fn hide(&self) {
            self.window.set_visible(false);
        }
    }

    /// A page waiting for its window. WebView2 keeps the script running and
    /// the request open until this is answered or dropped.
    pub struct Ask {
        args: ICoreWebView2NewWindowRequestedEventArgs,
        deferral: ICoreWebView2Deferral,
        features: Features,
        pub opener: TabId,
        pub url: String,
    }

    impl Ask {
        pub fn is_tab(&self) -> bool {
            !self.features.window(&self.url)
        }
        pub fn answer(&self, view: &WebView) -> Result<()> {
            unsafe { self.args.SetNewWindow(&view.webview())? };
            Ok(())
        }
    }

    impl Drop for Ask {
        fn drop(&mut self) {
            let _ = unsafe { self.deferral.Complete() };
        }
    }

    /// Hear from `view` when it opens a window. `closed` is sent when the page
    /// calls `window.close()`.
    pub fn listen(
        view: &WebView,
        popups: &Rc<Popups>,
        proxy: Proxy,
        opener: TabId,
        closed: impl Fn() -> Event + 'static,
    ) -> Result<()> {
        let core = view.webview();
        let popups = Rc::downgrade(popups);
        let close = proxy.clone();
        unsafe {
            core.add_NewWindowRequested(
                &NewWindowRequestedEventHandler::create(Box::new(move |_, args| {
                    let (Some(args), Some(popups)) = (args, popups.upgrade()) else {
                        return Ok(());
                    };
                    // wry has no handler for this view and marks the request as
                    // handled, so returning early refuses it.
                    let mut wanted = Default::default();
                    args.IsUserInitiated(&mut wanted)?;
                    let mut uri = PWSTR::null();
                    args.Uri(&mut uri)?;
                    let url = take_pwstr(uri);
                    if !wanted.as_bool() {
                        return Ok(());
                    }
                    if !allowed(&url) {
                        without_https(&proxy, opener, &url);
                        return Ok(());
                    }
                    let features = args.WindowFeatures()?;
                    let (mut sized, mut bar) = Default::default();
                    features.HasSize(&mut sized)?;
                    // A popup is a window without the bars of a browser.
                    features.ShouldDisplayToolbar(&mut bar)?;
                    let (mut w, mut h) = (0, 0);
                    features.Width(&mut w)?;
                    features.Height(&mut h)?;
                    let deferral = args.GetDeferral()?;
                    popups.asked.borrow_mut().push(Ask {
                        args,
                        deferral,
                        features: Features {
                            popup: !bar.as_bool(),
                            width: sized.as_bool().then_some(w.into()),
                            height: sized.as_bool().then_some(h.into()),
                        },
                        opener,
                        url,
                    });
                    // A new view cannot be made inside a WebView2 callback.
                    let _ = proxy.send_event(Event::Asked);
                    Ok(())
                })),
                &mut 0,
            )?;
            core.add_WindowCloseRequested(
                &WindowCloseRequestedEventHandler::create(Box::new(move |_, _| {
                    let _ = close.send_event(closed());
                    Ok(())
                })),
                &mut 0,
            )?;
        }
        Ok(())
    }

    impl Popups {
        pub fn asked(&self) -> Vec<Ask> {
            self.asked.take()
        }

        /// Whether the event was for one of these windows.
        pub fn window_event(&self, id: WindowId, event: &WindowEvent) -> bool {
            let open = self.open.borrow();
            let Some(popup) = open.iter().find(|p| p.native.window.id() == id) else {
                return false;
            };
            match event {
                WindowEvent::CloseRequested => {
                    let popup = popup.id;
                    drop(open);
                    self.close(popup);
                }
                WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                    let bounds = window_bounds(&popup.native.window);
                    let _ = popup.native.view.set_bounds(bounds);
                }
                _ => {}
            }
            true
        }
    }

    /// Open a window for `ask` in the environment and profile of its tab.
    pub fn open(shell: &Shell, ask: &Ask, target: &EventLoopWindowTarget<Message>) -> Result<()> {
        let tab = shell.pages.get(&ask.opener).ok_or("The page is gone")?;
        let (popups, owner, proxy) = (&shell.popups, &shell.window, &shell.proxy);
        let profile = shell.model.current().profile;
        let id = popups.id();
        let scale = owner.scale_factor();
        let screen = owner.current_monitor().ok_or("No screen")?;
        let room = screen.size().to_logical::<f64>(screen.scale_factor());
        let (w, h) = fit(
            &ask.features,
            &ask.url,
            (room.width - 40., room.height - 100.),
        );
        let (at, around) = (owner.outer_position()?, owner.outer_size());
        let middle = |from: i32, length: u32, own: f64, low: i32, space: u32| {
            let own = (own * scale) as i32;
            (from + (length as i32 - own) / 2).clamp(low, low + (space as i32 - own).max(0))
        };
        let (corner, space) = (screen.position(), screen.size());
        let window = WindowBuilder::new()
            .with_visible(false)
            .with_title(caption(&ask.url, ""))
            .with_inner_size(LogicalSize::new(w, h))
            .with_min_inner_size(LogicalSize::new(320., 280.))
            .with_position(PhysicalPosition::new(
                middle(at.x, around.width, w, corner.x, space.width),
                // Leave room for the title bar.
                middle(at.y, around.height, h + 40., corner.y, space.height),
            ))
            .with_owner_window(owner.hwnd())
            .build(target)?;
        let mut builder = WebViewBuilder::new().with_environment(tab.view.environment());
        if let Some(key) = profile {
            builder = builder.with_profile_name(platform::profile_name(key));
        }
        let view = dress(builder, id, proxy)
            .with_bounds(window_bounds(&window))
            .build_as_child(&window)?;
        platform::verify_store(&view, profile)?;
        platform::block(&view, proxy.clone())?;
        let from = Origin {
            tab: ask.opener,
            popup: Some(id),
        };
        downloads::listen(&view, &popups.desk, proxy.clone(), from)?;
        listen(&view, popups, proxy.clone(), ask.opener, move || {
            Event::Popup(id, News::Closed)
        })?;
        keys(&view, id, proxy.clone())?;
        ask.answer(&view)?;
        window.set_visible(true);
        window.set_focus();
        view.focus()?;
        popups.open.borrow_mut().push(Popup {
            id,
            opener: ask.opener,
            title: String::new(),
            used: false,
            native: Native { view, window },
            _downloads: (),
        });
        Ok(())
    }

    /// Ctrl + W closes the popup. The other shortcuts belong to the main window.
    fn keys(view: &WebView, id: u32, proxy: Proxy) -> Result<()> {
        unsafe {
            view.controller().add_AcceleratorKeyPressed(
                &AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
                    let Some(args) = args else { return Ok(()) };
                    let (mut kind, mut code) = (COREWEBVIEW2_KEY_EVENT_KIND_KEY_UP, 0);
                    args.KeyEventKind(&mut kind)?;
                    args.VirtualKey(&mut code)?;
                    if kind == COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN
                        && code == u32::from(b'W')
                        && GetKeyState(VK_CONTROL.0.into()) < 0
                    {
                        args.SetHandled(true)?;
                        let _ = proxy.send_event(Event::Popup(id, News::Closed));
                    }
                    Ok(())
                })),
                &mut 0,
            )?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SITE: &str = "https://studio.youtube.com/";
    const GOOGLE: &str = "https://accounts.google.com/o/oauth2/v2/auth?client_id=1";

    #[test]
    fn a_popup_names_its_site_first() {
        assert_eq!(caption(GOOGLE, "Sign in"), "accounts.google.com · Sign in");
        assert_eq!(caption(GOOGLE, " \n"), "accounts.google.com");
        assert_eq!(caption("http://localhost/", ""), "http://localhost");
        assert_eq!(caption(BLANK, "accounts.google.com"), "floe");
        let long = format!(
            "https://accounts.google.com.{}.evil.example/",
            "a".repeat(50)
        );
        let shown = caption(&long, "Google");
        assert!(shown.starts_with('…') && shown.contains(".evil.example · Google"));
        assert!(!shown.contains("google.com"));
    }

    #[test]
    fn a_popup_fits_the_screen() {
        let room = (1440., 860.);
        let fit = |w: Option<f64>, h: Option<f64>, url, room| {
            let asked = Features {
                popup: true,
                width: w,
                height: h,
            };
            super::fit(&asked, url, room)
        };
        assert_eq!(fit(Some(500.), Some(600.), SITE, room), (500., 600.));
        assert_eq!(fit(Some(1.), Some(1.), SITE, room), (360., 320.));
        assert_eq!(fit(Some(9000.), Some(9000.), SITE, room), room);
        assert_eq!(fit(Some(0.), Some(0.), SITE, room), (980., 760.));
        assert_eq!(fit(Some(500.), None, SITE, room), (500., 760.));
        assert_eq!(fit(None, None, GOOGLE, room), (520., 680.));
        // A screen smaller than the minimum must not panic.
        assert_eq!(fit(None, None, SITE, (100., 100.)), (360., 320.));
    }

    #[test]
    fn a_page_without_popup_features_opens_as_a_tab() {
        for url in [
            SITE,
            "",
            BLANK,
            "https://docs.example.org/guide",
            // These lead on to a site and answer nobody.
            "https://accounts.google.com/ServiceLogin?continue=https://studio.youtube.com/",
            "https://accounts.google.com/AccountChooser",
            "https://github.com/login",
            "https://github.com/tauri-apps/wry",
            // Not the hosts they look like.
            "https://accounts.google.com.evil.example/o/oauth2/v2/auth",
            "http://accounts.google.com/o/oauth2/v2/auth",
        ] {
            assert!(!Features::default().window(url), "{url}");
        }
    }

    #[test]
    fn popup_features_open_a_window() {
        let sized = |width, height| Features {
            popup: false,
            width,
            height,
        };
        let popup = Features {
            popup: true,
            ..Features::default()
        };
        for asked in [
            sized(Some(500.), Some(600.)),
            sized(Some(500.), None),
            sized(None, Some(600.)),
            popup,
        ] {
            for url in [SITE, "", BLANK, GOOGLE] {
                assert!(asked.window(url), "{asked:?} {url}");
            }
        }
    }

    #[test]
    fn a_sign_in_opens_a_window_without_features() {
        for url in [
            GOOGLE,
            "https://accounts.google.com/gsi/select?client_id=1",
            "https://appleid.apple.com/auth/authorize?client_id=1",
            "https://login.microsoftonline.com/common/oauth2/v2.0/authorize",
            "https://login.live.com/oauth20_authorize.srf",
            "https://github.com/login/oauth/authorize?client_id=1",
        ] {
            assert!(Features::default().window(url), "{url}");
        }
    }

    #[test]
    fn sign_in_hops_are_permitted_without_rewriting_or_blocking() {
        let filter = floe::filter::Filter::default();
        for url in [
            "https://login.microsoftonline.com/tenant/saml2?SAMLRequest=fixture",
            "https://us.azureauth.duosecurity.com/frame/v4/auth?state=fixture",
            "https://aadcdn.msauth.net/scripts/login.js",
            "https://accounts.google.com/o/oauth2/v2/auth",
            "https://school.okta.com/app/sso/saml",
            "https://appleid.apple.com/auth/authorize",
        ] {
            assert!(allowed(url));
            assert!(!filter.blocks(url));
            assert_eq!(
                address::destination(Url::parse(url).unwrap())
                    .unwrap()
                    .as_str(),
                url
            );
        }
    }

    #[test]
    fn a_popup_opens_only_web_pages() {
        for url in ["", BLANK, "https://appleid.apple.com/auth/authorize"] {
            assert!(allowed(url), "{url}");
        }
        for url in [
            "http://example.org/",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "data:text/html,x",
            "https://user:pass@example.org/",
        ] {
            assert!(!allowed(url), "{url}");
        }
    }
}
