//! WKWebView has no icon API. `favicon.js` reads the icon links of a page in a
//! script world of its own, and `favicon.rs` looks for the icon outside the page.
//!
//! The site is the one WebKit names as the sender of the message, never one that
//! a page or a script supplies. So a page can choose its own icon and no other.
use super::{favicon, platform, Event, Proxy, Result, TabId, Url};
use block2::RcBlock;
use objc2::{
    define_class, msg_send,
    rc::Retained,
    runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject},
    DefinedClass, MainThreadMarker, MainThreadOnly,
};
use objc2_foundation::{NSError, NSNumber, NSString};
use objc2_web_kit::{
    WKContentWorld, WKScriptMessage, WKScriptMessageHandler, WKSecurityOrigin,
    WKUserContentController, WKUserScript, WKUserScriptInjectionTime,
};
use tao::window::WindowId;
use wry::{WebView, WebViewExtMacOS};

const NAME: &str = "floeIcons";

static QUEUE: favicon::Queue<(WindowId, TabId)> = favicon::Queue::new();

fn world(main: MainThreadMarker) -> Retained<WKContentWorld> {
    unsafe { WKContentWorld::worldWithName(&NSString::from_str(NAME), main) }
}

fn site(origin: &WKSecurityOrigin) -> Option<Url> {
    let (scheme, host, port) = unsafe { (origin.protocol(), origin.host(), origin.port()) };
    let host = host.to_string();
    // WebKit gives an IPv6 address without its brackets.
    let host = if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]")
    } else {
        host
    };
    let port = if port > 0 {
        format!(":{port}")
    } else {
        String::new()
    };
    Url::parse(&format!("{scheme}://{host}{port}/")).ok()
}

/// Hears the site of a page and what it says about its icons.
type Hear = Box<dyn Fn(Url, String)>;

pub struct EarIvars {
    hear: Hear,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = EarIvars]
    #[name = "FloeIconEar"]
    struct Ear;

    unsafe impl NSObjectProtocol for Ear {}

    unsafe impl WKScriptMessageHandler for Ear {
        #[unsafe(method(userContentController:didReceiveScriptMessage:))]
        fn heard(&self, _: &WKUserContentController, message: &WKScriptMessage) {
            let (body, frame) = unsafe { (message.body(), message.frameInfo()) };
            if !unsafe { frame.isMainFrame() } {
                return;
            }
            let Some(said) = body.downcast_ref::<NSString>() else {
                return;
            };
            if said.len() <= favicon::WORDS {
                let origin = unsafe { frame.securityOrigin() };
                if let Some(site) = site(&origin) {
                    (self.ivars().hear)(site, said.to_string());
                }
            }
        }
    }
);

/// Lets `hear` know about the icons of every page of this view. Call it before
/// the view loads anything.
pub fn listen(view: &WebView, hear: Hear) -> Result<()> {
    let main = MainThreadMarker::new().ok_or("WebKit requires the main thread")?;
    let world = world(main);
    let ear = Ear::alloc(main).set_ivars(EarIvars { hear });
    let ear: Retained<Ear> = unsafe { msg_send![super(ear), init] };
    unsafe {
        let script = WKUserScript::initWithSource_injectionTime_forMainFrameOnly_inContentWorld(
            WKUserScript::alloc(main),
            &NSString::from_str(include_str!("favicon.js")),
            WKUserScriptInjectionTime::AtDocumentStart,
            true,
            &world,
        );
        let controller = view.webview().configuration().userContentController();
        controller.addScriptMessageHandler_contentWorld_name(
            ProtocolObject::from_ref(&*ear),
            &world,
            &NSString::from_str(NAME),
        );
        controller.addUserScript(&script);
    }
    Ok(())
}

pub fn watch(view: &WebView, proxy: Proxy, id: TabId) -> Result<()> {
    listen(
        view,
        Box::new(move |site, said| look(&proxy, id, site, &said)),
    )
}

/// A page has finished loading. A document that has no scripts, such as a PDF,
/// cannot say what its icon is, so its site is asked in the usual place.
pub fn loaded(view: &WebView, proxy: &Proxy, id: TabId) {
    let (Some(main), Some(page)) = (MainThreadMarker::new(), platform::shown(view)) else {
        return;
    };
    let proxy = proxy.clone();
    let answered = RcBlock::new(move |answer: *mut AnyObject, _: *mut NSError| {
        // WebKit owns the answer for the duration of the callback.
        let answer = unsafe { answer.as_ref() };
        if answer.is_some_and(|a| a.downcast_ref::<NSNumber>().is_some()) {
            return;
        }
        let site = Url::parse(&page).and_then(|page| page.join("/"));
        if let Ok(site) = site {
            look(&proxy, id, site, "[]");
        }
    });
    unsafe {
        view.webview()
            .evaluateJavaScript_inFrame_inContentWorld_completionHandler(
                &NSString::from_str("floeIcons()"),
                None,
                &world(main),
                Some(&answered),
            );
    }
}

fn look(proxy: &Proxy, id: TabId, site: Url, said: &str) {
    let mut sources = favicon::sources(&site, said);
    // The page itself could not load these either.
    let policy = proxy.shield.policy.borrow();
    sources.retain(|source| match source {
        favicon::Source::There(url) => {
            let top = || Some(site.to_string());
            !(proxy.shield.filter).blocks_request(url.as_str(), &policy, top)
        }
        favicon::Source::Here(_) => true,
    });
    if sources.is_empty() {
        return;
    }
    let (sender, target) = (proxy.sender.clone(), proxy.target.get());
    let page = site.to_string();
    QUEUE.ask(
        (target, id),
        Box::new(move || favicon::search(&site, &sources, platform::desktop())),
        Box::new(move |png| {
            let _ = sender.send_event((target, Event::Icon(id, page, png)));
        }),
    );
}
