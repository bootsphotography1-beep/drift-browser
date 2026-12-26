use super::{Event, Proxy, Result, TabId};
use block2::RcBlock;
use drift_browser::filter::Filter;
use objc2::MainThreadMarker;
use objc2_app_kit::{NSEvent, NSEventMask, NSEventModifierFlags as Flags};
use objc2_foundation::{NSError, NSString};
use objc2_web_kit::{WKContentRuleList, WKContentRuleListStore};
use std::{ptr::NonNull, rc::Rc};
use wry::{WebView, WebViewExtMacOS};

pub fn shortcuts(_: &WebView, proxy: Proxy) -> Result<()> {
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
            Some(&NSString::from_str("org.drift-browser.starter-v0")),
            Some(&NSString::from_str(&filter.webkit_rules())),
            Some(&finished),
        );
    }
    Ok(())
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
        let y = if parent.isFlipped() {
            f64::from(b.y)
        } else {
            parent.bounds().size.height - f64::from(b.y) - f64::from(b.height)
        };
        let clip = b.clip.min(b.width);
        self.0.setFrame(NSRect::new(
            NSPoint::new(f64::from(b.x) + f64::from(clip), y),
            NSSize::new(f64::from(b.width - clip), f64::from(b.height)),
        ));
        view.webview().setFrame(NSRect::new(
            NSPoint::new(-f64::from(clip), 0.),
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
