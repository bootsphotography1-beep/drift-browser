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
    // One app-local monitor for the lifetime of this single-window process.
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
