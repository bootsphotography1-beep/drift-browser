use super::{Event, Proxy, Result, TabId};
use block2::RcBlock;
use floe::filter::Filter;
use objc2::MainThreadMarker;
use objc2_app_kit::{NSEvent, NSEventMask, NSEventModifierFlags as Flags};
use objc2_foundation::{NSError, NSString};
use objc2_web_kit::{WKContentRuleList, WKContentRuleListStore};
use std::{ptr::NonNull, rc::Rc};
use wry::{WebView, WebViewExtMacOS};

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
    use std::{fs, io, process::Command};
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
        let mut tmp_name = to.as_os_str().to_owned();
        tmp_name.push(format!(".{}.tmp", std::process::id()));
        let tmp = std::path::PathBuf::from(tmp_name);
        if tmp.try_exists()? {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "profile import already in progress",
            ));
        }
        let status = Command::new("/usr/bin/ditto")
            .arg(from)
            .arg(&tmp)
            .status()?;
        if !status.success() {
            return Err(io::Error::other(
                "could not import the existing WebKit profile",
            ));
        }
        fs::rename(tmp, to)
    };
    let storage = library.join("HTTPStorages");
    for suffix in ["", ".binarycookies"] {
        copy(
            &storage.join(format!("{old}{suffix}")),
            &storage.join(format!("{name}{suffix}")),
        )?;
    }
    fs::create_dir_all(webkit.join(name))?;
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
    fs::remove_dir_all(root).unwrap();
}

/// Put a view above its siblings.
pub fn raise(view: &WebView) -> Result<()> {
    let page = view.webview();
    let parent = unsafe { page.superview() }.ok_or("Missing WebKit parent")?;
    parent.addSubview(&page);
    Ok(())
}

pub fn shortcuts(_: &WebView, proxy: Proxy) -> Result<()> {
    trackpad(proxy.clone())?;
    // The app-local monitor follows the focused Tao window.
    let handler = RcBlock::new(move |event: NonNull<NSEvent>| {
        // AppKit provides a valid event for the duration of the callback.
        let e = unsafe { event.as_ref() };
        let flags = e.modifierFlags();
        if flags.contains(Flags::Command)
            && !flags.intersects(Flags::Option | Flags::Shift | Flags::Control)
        {
            if let Some(action) = e
                .charactersIgnoringModifiers()
                .and_then(|s| s.to_string().chars().next())
                .and_then(super::shortcut)
            {
                let _ = proxy.send_event(Event::Command(action));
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
        if !e.hasPreciseScrollingDeltas()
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

impl super::Shell {
    pub(super) fn swipe(&self, x: f64, bottom: f64, step: i8) -> Result<()> {
        if self.setup || self.detached || self.menu.is_some() || self.model.workspaces.len() < 2 {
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

pub fn install(view: &WebView, filter: Rc<Filter>, proxy: Proxy, id: TabId) -> Result<()> {
    let main = MainThreadMarker::new().ok_or("WebKit requires the main thread")?;
    // WKWebView and its content controller are used only on the main
    // thread. Keep the controller alive until WebKit completes compilation.
    unsafe {
        let store = WKContentRuleListStore::defaultStore(main).ok_or("No WebKit rule store")?;
        let controller = view.webview().configuration().userContentController();
        let finished = RcBlock::new(move |list: *mut WKContentRuleList, error: *mut NSError| {
            let success = !list.is_null() && error.is_null();
            if success {
                controller.addContentRuleList(&*list);
            }
            let _ = proxy.send_event(Event::Ready(id, success));
        });
        store.compileContentRuleListForIdentifier_encodedContentRuleList_completionHandler(
            Some(&NSString::from_str("org.floe.browser.starter-v0")),
            Some(&NSString::from_str(&filter.webkit_rules())),
            Some(&finished),
        );
    }
    Ok(())
}

/// WebKit has no icon API. Read what the page declares, best first, and
/// download it outside the page, where its content policy does not apply.
pub fn icon(view: &WebView, proxy: &Proxy, id: TabId) -> Result<()> {
    const FIND: &str = r#"(() => {
        const size = l => /svg/.test(l.type + l.href) ? 64 : Math.max(0, ...(l.sizes?.value || "").split(/\s/).map(s => parseInt(s) || 0)) || 16;
        const near = l => { const s = size(l); return s < 32 ? 1000 - s : s; };
        const all = [...document.querySelectorAll("link[rel][href]")];
        const plain = all.filter(l => l.relList.contains("icon")).sort((a, b) => near(a) - near(b));
        const touch = all.filter(l => /^apple-touch-icon/i.test(l.rel));
        const found = [...plain.slice(0, 3), ...touch.slice(0, 1)].map(l => l.href);
        return [location.href, ...found, new URL("/favicon.ico", location.href).href];
    })()"#;
    let sender = proxy.sender.clone();
    let target = proxy.target.get();
    view.evaluate_script_with_callback(FIND, move |found| {
        let Ok(mut urls) = serde_json::from_str::<Vec<String>>(&found) else {
            return;
        };
        if urls.is_empty() {
            return;
        }
        let page = urls.remove(0);
        urls.reverse();
        let sender = sender.clone();
        download(
            urls,
            std::sync::Arc::new(move |bytes| {
                let _ = sender.send_event((target, Event::Icon(id, page.clone(), bytes)));
            }),
        );
    })?;
    Ok(())
}

type Found = std::sync::Arc<dyn Fn(Option<Vec<u8>>) + Send + Sync>;

/// Try each address from the back until one of them is a picture.
fn download(mut urls: Vec<String>, done: Found) {
    use base64::prelude::*;
    use objc2_foundation::{NSData, NSURLResponse, NSURLSession, NSURLSessionConfiguration, NSURL};
    let Some(next) = urls.pop() else {
        return done(None);
    };
    if let Some((_, data)) = next
        .strip_prefix("data:image/")
        .and_then(|rest| rest.split_once(";base64,"))
    {
        return match BASE64_STANDARD.decode(data) {
            Ok(bytes) if super::icons::usable(&bytes) => done(Some(bytes)),
            _ => download(urls, done),
        };
    }
    let allowed = super::Url::parse(&next).is_ok_and(|url| floe::address::permitted(&url));
    let url = allowed
        .then(|| NSURL::URLWithString(&NSString::from_str(&next)))
        .flatten();
    let Some(url) = url else {
        return download(urls, done);
    };
    // No cookies are read or stored, so containers stay apart.
    let session = NSURLSession::sessionWithConfiguration(
        &NSURLSessionConfiguration::ephemeralSessionConfiguration(),
    );
    let finished = RcBlock::new(
        move |data: *mut NSData, _: *mut NSURLResponse, _: *mut NSError| {
            // The session owns the data for the duration of the callback.
            let bytes = unsafe { data.as_ref() }.map(NSData::to_vec);
            match bytes.filter(|bytes| super::icons::usable(bytes)) {
                Some(bytes) => done(Some(bytes)),
                None => download(urls.clone(), done.clone()),
            }
        },
    );
    unsafe { session.dataTaskWithURL_completionHandler(&url, &finished) }.resume();
    session.finishTasksAndInvalidate();
}

use objc2::{rc::Retained, MainThreadOnly};
use objc2_app_kit::NSView;
use objc2_foundation::{NSPoint, NSRect, NSSize};

/// A viewport that clips the left edge of a full-width WKWebView during
/// sidebar overlay. Moving the viewport to a new window retains the page.
pub struct Frame(Retained<NSView>);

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
        parent.addSubview(&frame);
        frame.addSubview(&page);
        Ok(Self(frame))
    }

    pub fn transfer(&self, chrome: &WebView) -> Result<()> {
        let parent = unsafe { chrome.webview().superview() }.ok_or("Missing destination window")?;
        parent.addSubview(&self.0);
        Ok(())
    }

    pub fn show(&self, view: &WebView, visible: bool) -> Result<()> {
        self.0.setHidden(!visible);
        view.set_visible(visible)?;
        Ok(())
    }

    pub fn place(&self, view: &WebView, b: super::Bounds, _: f64) -> Result<()> {
        let parent = unsafe { self.0.superview() }.ok_or("Missing page container")?;
        let [left, top, right, bottom] = b.clip;
        let width = b.width.saturating_sub(left + right);
        let height = b.height.saturating_sub(top + bottom);
        let y = if parent.isFlipped() {
            f64::from(b.y) + f64::from(top)
        } else {
            parent.bounds().size.height - f64::from(b.y) - f64::from(b.height) + f64::from(bottom)
        };

        self.0.setFrame(NSRect::new(
            NSPoint::new(f64::from(b.x) + f64::from(left), y),
            NSSize::new(f64::from(width), f64::from(height)),
        ));
        view.webview().setFrame(NSRect::new(
            NSPoint::new(-f64::from(left), -f64::from(bottom)),
            NSSize::new(f64::from(b.width), f64::from(b.height)),
        ));
        Ok(())
    }
}

impl Drop for Frame {
    fn drop(&mut self) {
        self.0.removeFromSuperview();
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

use objc2_app_kit::{
    NSAutoresizingMaskOptions, NSVisualEffectBlendingMode, NSVisualEffectMaterial,
    NSVisualEffectState, NSVisualEffectView,
};
pub struct Material {
    base: Retained<NSVisualEffectView>,
    front: Retained<NSView>,
    rail: Retained<NSView>,
}
impl Material {
    pub fn new(_: &tao::window::Window, chrome: &WebView) -> Option<Self> {
        let main = MainThreadMarker::new()?;
        let web = chrome.webview();
        let parent = unsafe { web.superview() }?;
        let layer =
            NSVisualEffectView::initWithFrame(NSVisualEffectView::alloc(main), parent.bounds());
        layer.setMaterial(NSVisualEffectMaterial::Sidebar);
        layer.setBlendingMode(NSVisualEffectBlendingMode::BehindWindow);
        layer.setState(NSVisualEffectState::FollowsWindowActiveState);
        layer.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        parent.addSubview_positioned_relativeTo(
            &layer,
            objc2_app_kit::NSWindowOrderingMode::Below,
            Some(&web),
        );
        // Keep the page as a sibling, behind a clipped strip of trusted
        // chrome while floating. Hit testing outside the strip stays in WebKit.
        let rail = NSView::initWithFrame(NSView::alloc(main), parent.bounds());
        if objc2::available!(macos = 14.0) {
            rail.setClipsToBounds(true);
        }
        let front: Retained<NSView> = if objc2::available!(macos = 26.0) {
            use objc2_app_kit::NSGlassEffectView;
            let glass =
                NSGlassEffectView::initWithFrame(NSGlassEffectView::alloc(main), parent.bounds());
            glass.setCornerRadius(14.);
            Retained::into_super(glass)
        } else {
            let blur =
                NSVisualEffectView::initWithFrame(NSVisualEffectView::alloc(main), parent.bounds());
            blur.setMaterial(NSVisualEffectMaterial::Sidebar);
            blur.setBlendingMode(NSVisualEffectBlendingMode::WithinWindow);
            blur.setState(NSVisualEffectState::Active);
            Retained::into_super(blur)
        };
        Some(Self {
            base: layer,
            front,
            rail,
        })
    }
    pub fn peek(&self, chrome: &WebView, width: u32, glass: bool) -> Result<()> {
        use objc2_app_kit::NSWindowOrderingMode;
        let parent = unsafe { self.base.superview() }.ok_or("No window for glass")?;
        let web = chrome.webview();
        let raised = unsafe { self.rail.superview() }.is_some();
        if width == 0 || !glass {
            if raised {
                parent.addSubview_positioned_relativeTo(
                    &web,
                    NSWindowOrderingMode::Above,
                    Some(&self.base),
                );
                self.front.removeFromSuperview();
                self.rail.removeFromSuperview();
                web.setFrame(parent.bounds());
            }
        } else {
            let mut rect = parent.bounds();
            rect.size.width = f64::from(width);
            self.front.setFrame(rect);
            self.rail.setFrame(rect);
            if !raised {
                parent.addSubview(&self.front);
                parent.addSubview(&self.rail);
                self.rail.addSubview(&web);
            }
            web.setFrame(parent.bounds());
        }
        Ok(())
    }
    pub fn set(&self, on: bool) -> bool {
        self.base.setHidden(!on);
        true
    }
    pub fn dark(&self, _: bool) {}
    pub fn edge(&self, _: u32) {}
}
