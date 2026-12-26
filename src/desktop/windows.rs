use super::{Event, Proxy, Result, TabId};
use drift_browser::filter::Filter;
use std::rc::Rc;
use webview2_com::{
    take_pwstr, AcceleratorKeyPressedEventHandler, Microsoft::Web::WebView2::Win32::*,
    WebResourceRequestedEventHandler,
};
use windows::{
    core::{w, Interface, PWSTR},
    Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL, VK_MENU, VK_SHIFT},
};
use wry::{WebView, WebViewExtWindows};

pub fn shortcuts(view: &WebView, proxy: Proxy) -> Result<()> {
    // WebView2 has keyboard focus inside its own child HWND. Post actions
    // back to Tao instead of re-entering the controller in this callback.
    unsafe {
        view.controller().add_AcceleratorKeyPressed(
            &AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else { return Ok(()) };
                let mut kind = COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN;
                args.KeyEventKind(&mut kind)?;
                if kind == COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN
                    && GetKeyState(VK_CONTROL.0.into()) < 0
                    && GetKeyState(VK_MENU.0.into()) >= 0
                    && GetKeyState(VK_SHIFT.0.into()) >= 0
                {
                    let mut code = 0;
                    args.VirtualKey(&mut code)?;
                    if let Some(key) = char::from_u32(code).and_then(super::shortcut) {
                        args.SetHandled(true)?;
                        let _ = proxy.send_event(Event::Command(key));
                    }
                }
                Ok(())
            })),
            &mut 0,
        )?;
    }
    Ok(())
}

pub fn install(view: &WebView, filter: Rc<Filter>, proxy: Proxy, id: TabId) -> Result<()> {
    shortcuts(view, proxy.clone())?;
    let core = view.webview();
    let environment = view.environment();
    // The controller owns its handlers. Do not capture the controller or
    // webview itself, so dropping a tab cannot leave a COM reference cycle.
    unsafe {
        if let Ok(v22) = core.cast::<ICoreWebView2_22>() {
            v22.AddWebResourceRequestedFilterWithRequestSourceKinds(
                w!("*"),
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
            )?;
        } else {
            core.AddWebResourceRequestedFilter(w!("*"), COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL)?;
        }
        core.add_WebResourceRequested(
            &WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else { return Ok(()) };
                let mut uri = PWSTR::null();
                args.Request()?.Uri(&mut uri)?;
                if filter.blocks(&take_pwstr(uri)) {
                    let response = environment.CreateWebResourceResponse(
                        None,
                        403,
                        w!("Blocked by Drift"),
                        w!("Cache-Control: no-store"),
                    )?;
                    args.SetResponse(&response)?;
                }
                Ok(())
            })),
            &mut 0,
        )?;
    }
    proxy.send_event(Event::Ready(id, true)).ok();
    Ok(())
}
