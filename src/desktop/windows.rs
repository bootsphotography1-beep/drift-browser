use super::{Event, Proxy, Result, TabId};
use floe::filter::{site, SLOTS};
use std::rc::Rc;
use webview2_com::{
    take_pwstr, AcceleratorKeyPressedEventHandler, ClearBrowsingDataCompletedHandler,
    ExecuteScriptCompletedHandler, FaviconChangedEventHandler, FrameCreatedEventHandler,
    GetFaviconCompletedHandler, IsDocumentPlayingAudioChangedEventHandler,
    Microsoft::Web::WebView2::Win32::*, NavigationCompletedEventHandler,
    NavigationStartingEventHandler, SourceChangedEventHandler, WebResourceRequestedEventHandler,
};
use windows::{
    core::{w, Interface, BOOL, HSTRING, PWSTR},
    Win32::System::Com::{IStream, STREAM_SEEK_END, STREAM_SEEK_SET},
    Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL, VK_DOWN, VK_MENU, VK_SHIFT},
};
use wry::{WebView, WebViewExtWindows};

/// Everything in a stream, unless it is empty or longer than `limit`.
fn contents(stream: &IStream, limit: u64) -> windows::core::Result<Option<Vec<u8>>> {
    // The buffer outlives the call and is exactly as long as Read is told.
    unsafe {
        let mut len = 0;
        stream.Seek(0, STREAM_SEEK_END, Some(&mut len))?;
        if len == 0 || len > limit {
            return Ok(None);
        }
        stream.Seek(0, STREAM_SEEK_SET, None)?;
        let mut bytes = vec![0; len as usize];
        let mut read = 0;
        stream
            .Read(bytes.as_mut_ptr().cast(), len as u32, Some(&mut read))
            .ok()?;
        Ok((u64::from(read) == len).then_some(bytes))
    }
}

/// Ask for the icon of the page that is open now. WebView2 has already found
/// and decoded it the way Edge would, `/favicon.ico` included.
fn favicon(
    core: &ICoreWebView2,
    proxy: Proxy,
    id: TabId,
    finished: bool,
) -> windows::core::Result<()> {
    // Runtimes before 1.0.1293 have no icon interface. Their tabs keep the globe.
    let Ok(core) = core.cast::<ICoreWebView2_15>() else {
        return Ok(());
    };
    unsafe {
        let (mut uri, mut page) = (PWSTR::null(), PWSTR::null());
        core.FaviconUri(&mut uri)?;
        let source = core.Source(&mut page);
        let (uri, page) = (take_pwstr(uri), take_pwstr(page));
        source?;
        // The icon of a site is kept by its name, so only https may bring one.
        if !url::Url::parse(&page).is_ok_and(|url| floe::address::permitted(&url)) {
            if finished {
                let _ = proxy.send_event(Event::Icon(id, page, None));
            }
            return Ok(());
        }
        if uri.is_empty() {
            // It is also empty for a moment at the start of every navigation.
            if finished {
                let _ = proxy.send_event(Event::Icon(id, page, None));
            }
            return Ok(());
        }
        core.GetFavicon(
            COREWEBVIEW2_FAVICON_IMAGE_FORMAT_PNG,
            &GetFaviconCompletedHandler::create(Box::new(move |result, stream| {
                result?;
                if let Some(stream) = stream {
                    let bytes = contents(&stream, super::favicon::LIMIT as u64)?;
                    // Drawn anew, so the chrome never gets the bytes of a site.
                    let bytes = bytes.and_then(|bytes| super::favicon::picture(&bytes));
                    if bytes.is_some() || finished {
                        let _ = proxy.send_event(Event::Icon(id, page, bytes));
                    }
                }
                Ok(())
            })),
        )
    }
}

pub fn icon(view: &WebView, proxy: &Proxy, id: TabId) -> Result<()> {
    Ok(favicon(&view.webview(), proxy.clone(), id, true)?)
}

// HWND siblings cannot participate in CSS backdrop-filter. Ask only what is
// visible for a preview, when a peek starts or the save prompt opens over it. It
// stays in memory, is never sent to a page, and is discarded when that leaves.
pub fn sample(
    view: &WebView,
    proxy: Proxy,
    event: impl FnOnce(String) -> Event + 'static,
) -> Result<()> {
    use base64::prelude::*;
    use windows::Win32::System::Com::StructuredStorage::CreateStreamOnHGlobal;
    unsafe {
        let stream = CreateStreamOnHGlobal(Default::default(), true)?;
        let data = stream.clone();
        let done = webview2_com::CapturePreviewCompletedHandler::create(Box::new(move |result| {
            result?;
            if let Some(bytes) = contents(&data, 4 * 1024 * 1024)? {
                let _ = proxy.send_event(event(BASE64_STANDARD.encode(bytes)));
            }
            Ok(())
        }));
        view.webview().CapturePreview(
            COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_JPEG,
            &stream,
            &done,
        )?;
    }
    Ok(())
}

/// Tells the shell when a page can be heard, and knows its embedded frames.
pub struct Ears(Frames);
type Frames = Rc<std::cell::RefCell<Vec<ICoreWebView2Frame2>>>;

impl Ears {
    /// None on runtimes before 1.0.1072, where the page's own events have to do.
    pub fn new(view: &WebView, proxy: Proxy, id: TabId) -> Option<Self> {
        let core = view.webview().cast::<ICoreWebView2_8>().ok()?;
        let frames = Frames::default();
        // Embedded players are on another site, which the page cannot reach.
        let known = Rc::downgrade(&frames);
        unsafe {
            core.add_FrameCreated(
                &FrameCreatedEventHandler::create(Box::new(move |_, args| {
                    let (Some(known), Some(args)) = (known.upgrade(), args) else {
                        return Ok(());
                    };
                    let mut known = known.borrow_mut();
                    known.retain(|frame| {
                        let mut gone = BOOL::default();
                        frame.IsDestroyed(&mut gone).is_ok() && !gone.as_bool()
                    });
                    known.push(args.Frame()?.cast()?);
                    Ok(())
                })),
                &mut 0,
            )
            .ok()?;
            core.add_IsDocumentPlayingAudioChanged(
                &IsDocumentPlayingAudioChangedEventHandler::create(Box::new(move |view, _| {
                    let Some(view) = view else { return Ok(()) };
                    let mut on = BOOL::default();
                    view.cast::<ICoreWebView2_8>()?
                        .IsDocumentPlayingAudio(&mut on)?;
                    let _ = proxy.send_event(Event::Sound(id, on.as_bool()));
                    Ok(())
                })),
                &mut 0,
            )
            .ok()?;
        }
        Some(Self(frames))
    }
}

/// Ask the page to do something with its media, then every frame in it if the
/// page itself had nothing to do.
pub fn press(
    view: &WebView,
    ears: Option<&Ears>,
    name: &str,
    done: impl Fn(bool) + 'static,
) -> Result<()> {
    let code = HSTRING::from(super::ask(name));
    let frames = ears.map(|ears| ears.0.clone()).unwrap_or_default();
    let done = Rc::new(done);
    let script = code.clone();
    let answered = ExecuteScriptCompletedHandler::create(Box::new(move |_, answer| {
        // Drop the borrow first. A frame may be created while these run.
        let inside = frames.borrow().clone();
        if answer == "true" || inside.is_empty() {
            done(answer == "true");
            return Ok(());
        }
        let left = Rc::new(std::cell::Cell::new((inside.len(), false)));
        for frame in inside {
            let (left, done) = (left.clone(), done.clone());
            let answered = move |yes: bool| {
                let (count, any) = left.get();
                left.set((count - 1, any || yes));
                if count == 1 {
                    done(any || yes);
                }
            };
            let failed = answered.clone();
            let handler = ExecuteScriptCompletedHandler::create(Box::new(move |_, answer| {
                answered(answer == "true");
                Ok(())
            }));
            if unsafe { frame.ExecuteScript(&script, &handler) }.is_err() {
                failed(false);
            }
        }
        Ok(())
    }));
    unsafe { view.webview().ExecuteScript(&code, &answered) }?;
    Ok(())
}

/// Mute the whole page, its frames included. False on runtimes that cannot.
pub fn mute(view: &WebView, on: bool) -> bool {
    view.webview()
        .cast::<ICoreWebView2_8>()
        .is_ok_and(|core| unsafe { core.SetIsMuted(on) }.is_ok())
}

/// For a page that goes away. Muting works at once, also when its script is busy.
pub fn silence(view: &WebView) {
    if !mute(view, true) {
        let _ = view.evaluate_script(&super::ask("mute"));
    }
    let _ = view.evaluate_script(&super::ask("pause"));
}

/// Put a view above its siblings.
pub fn raise(view: &WebView) -> Result<()> {
    use windows::Win32::{
        Foundation::HWND,
        UI::WindowsAndMessaging::{SetWindowPos, HWND_TOP, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE},
    };
    unsafe {
        let mut hwnd = HWND::default();
        view.controller().ParentWindow(&mut hwnd)?;
        SetWindowPos(
            hwnd,
            Some(HWND_TOP),
            0,
            0,
            0,
            0,
            SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
        )?;
    }
    Ok(())
}

pub fn appearance(window: &tao::window::Window, dark: bool) {
    use tao::{
        dpi::PhysicalSize,
        platform::windows::{IconExtWindows, WindowExtWindows},
        window::Icon,
    };
    let resource = if dark { 2 } else { 1 };
    let icon = |size: f64| {
        let pixels = (size * window.scale_factor()).round() as u32;
        Icon::from_resource(resource, Some(PhysicalSize::new(pixels, pixels))).ok()
    };
    window.set_window_icon(icon(16.0));
    window.set_taskbar_icon(icon(32.0));
}

/// WebView2 originally stored its profile beside the executable. Reopen
/// that directory in place so a browser upgrade never copies a live profile.
pub fn profile_directory() -> Option<std::path::PathBuf> {
    let legacy = std::env::current_exe()
        .ok()?
        .with_file_name("drift-browser.exe.WebView2");
    if legacy.is_dir() {
        return Some(legacy);
    }
    floe::preferences::path().map(|file| file.with_file_name("WebView2"))
}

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
                {
                    let mut code = 0;
                    args.VirtualKey(&mut code)?;
                    // Translate OEM and keypad virtual keys explicitly. Other
                    // virtual keys (including function keys) are not ASCII.
                    if GetKeyState(VK_SHIFT.0.into()) < 0 && code != 0xbb {
                        return Ok(());
                    }
                    let key = match code {
                        0xbc => ',',
                        0xbb | 0x6b => '+',
                        0xbd | 0x6d => '-',
                        0xdb => '[',
                        0xdd => ']',
                        0x60 => '0',
                        0x30..=0x5a => code as u8 as char,
                        _ => return Ok(()),
                    };
                    if let Some(key) = super::shortcut(key) {
                        args.SetHandled(true)?;
                        super::keyboard::claim(proxy.target.get(), &key);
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

pub fn install(view: &WebView, proxy: Proxy, id: TabId) -> Result<()> {
    shortcuts(view, proxy.clone())?;
    block(view, proxy.clone())?;
    let window = proxy.target.clone();
    unsafe {
        view.controller().add_AcceleratorKeyPressed(
            &AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else { return Ok(()) };
                let (mut kind, mut code) = (COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN, 0);
                args.KeyEventKind(&mut kind)?;
                args.VirtualKey(&mut code)?;
                if kind == COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN && code == u32::from(VK_DOWN.0) {
                    super::keyboard::down(window.get());
                }
                Ok(())
            })),
            &mut 0,
        )?;
    }
    let tab = id;
    // currententrychange fires before WebView2 updates Source.
    let location = proxy.clone();
    unsafe {
        view.webview().add_SourceChanged(
            &SourceChangedEventHandler::create(Box::new(move |_, _| {
                let _ = location.send_event(Event::Page(id, super::Observation::Location));
                Ok(())
            })),
            &mut 0,
        )?;
    }
    // A navigation that gives way to another also completes. Only the last one
    // says that the page stays where it is.
    let last = Rc::new(std::cell::Cell::new(0));
    // The last one that was not refused, so the one a document can come from.
    let coming = Rc::new(std::cell::Cell::new(0));
    let (begun, started, stopped) = (last.clone(), proxy.clone(), proxy.clone());
    let let_go = coming.clone();
    // Where it goes, and the last one that met a certificate nobody trusts.
    let heading = Rc::new(std::cell::RefCell::new(String::new()));
    let untrusted = Rc::new(std::cell::Cell::new(0));
    let (to, met, refused_by) = (heading.clone(), coming.clone(), untrusted.clone());
    unsafe {
        view.webview().add_NavigationStarting(
            &NavigationStartingEventHandler::create(Box::new(move |view, args| {
                if let Some(args) = args {
                    let mut id = 0;
                    args.NavigationId(&mut id)?;
                    begun.set(id);
                    let _ = started.send_event(Event::Begun(tab));
                    let mut uri = PWSTR::null();
                    args.Uri(&mut uri)?;
                    let url = url::Url::parse(&take_pwstr(uri)).ok();
                    let plain = &started.plain;
                    let Some(url) = url else { return Ok(()) };
                    let (mut redirected, mut form) = Default::default();
                    args.IsRedirected(&mut redirected)?;
                    args.RequestHeaders()?
                        .Contains(w!("Content-Type"), &mut form)?;
                    let refused = !plain.passes(tab, &url, redirected.as_bool());
                    let form = form.as_bool() && !floe::address::permitted(&url);
                    if refused
                        || form && !super::plain::sends(top_url(view).as_deref(), redirected.into())
                    {
                        // wry only knew the address, and may have let it through.
                        args.SetCancel(true)?;
                        // Never send a form again, not even without what is in it.
                        if refused && !form && floe::address::viewable(&url) {
                            let _ = started.send_event(Event::Plain(tab, url, false));
                        }
                        return Ok(());
                    }
                    let_go.set(id);
                    to.replace(whole(url.as_str()).to_owned());
                    if !redirected.as_bool() {
                        plain.left(tab, &url);
                    }
                }
                Ok(())
            })),
            &mut 0,
        )?;
        let plain = proxy.plain.clone();
        view.webview().add_ContentLoading(
            &webview2_com::ContentLoadingEventHandler::create(Box::new(move |view, args| {
                let Some(args) = args else { return Ok(()) };
                let (mut id, mut error) = Default::default();
                args.NavigationId(&mut id)?;
                args.IsErrorPage(&mut error)?;
                if id != coming.get() {
                    return Ok(());
                }
                if error.as_bool() {
                    plain.fail(tab);
                } else if let Some(url) = top_url(view).and_then(|url| url::Url::parse(&url).ok()) {
                    plain.came(tab, &url);
                }
                Ok(())
            })),
            &mut 0,
        )?;
        // `block` cancels such a load, which then ends like any other that was
        // called off.
        view.webview()
            .cast::<ICoreWebView2_14>()?
            .add_ServerCertificateErrorDetected(
                &webview2_com::ServerCertificateErrorDetectedEventHandler::create(Box::new(
                    move |_, args| {
                        let Some(args) = args else { return Ok(()) };
                        let mut uri = PWSTR::null();
                        args.RequestUri(&mut uri)?;
                        let page = url::Url::parse(&take_pwstr(uri))
                            .is_ok_and(|url| whole(url.as_str()) == *heading.borrow());
                        if page {
                            untrusted.set(met.get());
                        }
                        Ok(())
                    },
                )),
                &mut 0,
            )?;
        view.webview().add_NavigationCompleted(
            &NavigationCompletedEventHandler::create(Box::new(move |_, args| {
                if let Some(args) = args {
                    let mut id = 0;
                    args.NavigationId(&mut id)?;
                    if id == last.get() {
                        let mut status = COREWEBVIEW2_WEB_ERROR_STATUS_UNKNOWN;
                        let mut arrived = BOOL::default();
                        args.WebErrorStatus(&mut status)?;
                        args.IsSuccess(&mut arrived)?;
                        let missing =
                            !arrived.as_bool() && (no_https(status) || id == refused_by.get());
                        let _ = stopped.send_event(Event::Stopped(tab, None, missing));
                    }
                }
                Ok(())
            })),
            &mut 0,
        )?;
    }
    if let Ok(core) = view.webview().cast::<ICoreWebView2_15>() {
        let proxy = proxy.clone();
        // The controller owns its handlers and must not be captured here.
        unsafe {
            core.add_FaviconChanged(
                &FaviconChangedEventHandler::create(Box::new(move |view, _| match view {
                    Some(view) => favicon(&view, proxy.clone(), id, false),
                    None => Ok(()),
                })),
                &mut 0,
            )?;
        }
    }
    proxy.send_event(Event::Ready(id, true)).ok();
    Ok(())
}

/// Whether a page that did not come says that there is no https. A name that is
/// not known, or a computer that is offline, says nothing about the site. Nor does
/// CONNECTION_ABORTED: a load that was replaced or became a download ends with it.
fn no_https(status: COREWEBVIEW2_WEB_ERROR_STATUS) -> bool {
    matches!(
        status,
        COREWEBVIEW2_WEB_ERROR_STATUS_CANNOT_CONNECT
            | COREWEBVIEW2_WEB_ERROR_STATUS_CONNECTION_RESET
            | COREWEBVIEW2_WEB_ERROR_STATUS_TIMEOUT
            | COREWEBVIEW2_WEB_ERROR_STATUS_SERVER_UNREACHABLE
            | COREWEBVIEW2_WEB_ERROR_STATUS_ERROR_HTTP_INVALID_SERVER_RESPONSE
            | COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_COMMON_NAME_IS_INCORRECT
            | COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_EXPIRED
            | COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_IS_INVALID
            | COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_REVOKED
            // Chromium has no status of its own for a failed handshake.
            | COREWEBVIEW2_WEB_ERROR_STATUS_UNEXPECTED_ERROR
            | COREWEBVIEW2_WEB_ERROR_STATUS_UNKNOWN
    )
}

/// The address of the document that can be seen. WebView2 changes `Source` when
/// it takes the place of the one before. That may be a page about an error.
pub fn shown(view: &WebView) -> Option<String> {
    top_url(Some(view.webview()))
}

/// `Stopped` only comes for the last navigation, so nothing else is on its way.
pub fn busy(_: &WebView) -> bool {
    false
}

pub fn title(view: &WebView) -> Option<String> {
    let mut title = PWSTR::null();
    unsafe { view.webview().DocumentTitle(&mut title).ok()? };
    Some(take_pwstr(title)).filter(|title| !title.is_empty())
}

fn top_url(view: Option<ICoreWebView2>) -> Option<String> {
    let mut source = PWSTR::null();
    unsafe {
        view?.Source(&mut source).ok()?;
    }
    Some(take_pwstr(source))
}

/// `uri` without its fragment, which no request has.
fn whole(uri: &str) -> &str {
    uri.split_once('#').map_or(uri, |(uri, _)| uri)
}

/// Whether this cleartext request belongs to a page of a site without https: the
/// page itself, on its way, or something in it. `coming` is the page on its way.
fn brings_http(
    proxy: &Proxy,
    uri: &str,
    coming: Option<&str>,
    view: Option<ICoreWebView2>,
    args: &ICoreWebView2WebResourceRequestedEventArgs,
) -> bool {
    let mut context = COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL;
    let document = unsafe { args.ResourceContext(&mut context) }.is_ok()
        && context == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT;
    (document
        && coming == Some(whole(uri))
        && url::Url::parse(uri).is_ok_and(|url| proxy.plain.known(&url)))
        || top_url(view)
            .is_some_and(|top| top.starts_with("http://") && floe::address::plaintext_remote(&top))
}

/// Answer blocked requests of a page or popup before they leave.
pub fn block(view: &WebView, proxy: Proxy) -> Result<()> {
    let core = view.webview();
    // Include popups and same-document navigations (pushState, fragments).
    // The completion handler also catches redirects and the HTTP cache write.
    unsafe {
        core.add_SourceChanged(
            &SourceChangedEventHandler::create(Box::new(|web, args| {
                if let (Some(web), Some(args)) = (web, args) {
                    let mut new_document = BOOL::default();
                    args.IsNewDocument(&mut new_document)?;
                    if !new_document.as_bool() {
                        forget_visits(&web, || {})?;
                    }
                }
                Ok(())
            })),
            &mut 0,
        )?;
        core.add_NavigationCompleted(
            &NavigationCompletedEventHandler::create(Box::new(|web, _| {
                if let Some(web) = web {
                    forget_visits(&web, || {})?;
                }
                Ok(())
            })),
            &mut 0,
        )?;
        // No browser-managed password suggestions or certificate bypass interstitials.
        let settings = core.Settings()?.cast::<ICoreWebView2Settings4>()?;
        settings.SetIsPasswordAutosaveEnabled(false)?;
        settings.SetIsGeneralAutofillEnabled(false)?;
        core.cast::<ICoreWebView2_14>()?
            .add_ServerCertificateErrorDetected(
                &webview2_com::ServerCertificateErrorDetectedEventHandler::create(Box::new(
                    |_, args| {
                        if let Some(args) = args {
                            args.SetAction(COREWEBVIEW2_SERVER_CERTIFICATE_ERROR_ACTION_CANCEL)?;
                        }
                        Ok(())
                    },
                )),
                &mut 0,
            )?;
    }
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
        // WebView2 calls both top navigations and frames DOCUMENT and can
        // omit Sec-Fetch-Dest. Only NavigationStarting identifies the main
        // frame. Keep just its destination host through redirects and POSTs.
        let destination = Rc::new(std::cell::RefCell::new(None));
        let pending = destination.clone();
        // The very address, and only until its document is there. A frame of the
        // same site inside another page is not that.
        let coming = Rc::new(std::cell::RefCell::new(None::<(u64, String)>));
        let (next, here, over) = (coming.clone(), coming.clone(), coming.clone());
        core.add_NavigationStarting(
            &NavigationStartingEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else { return Ok(()) };
                let mut uri = PWSTR::null();
                args.Uri(&mut uri)?;
                let uri = take_pwstr(uri);
                let mut id = 0;
                args.NavigationId(&mut id)?;
                next.replace((uri.starts_with("http://")).then(|| (id, whole(&uri).to_owned())));
                pending.replace(site(&uri));
                Ok(())
            })),
            &mut 0,
        )?;
        core.add_ContentLoading(
            &webview2_com::ContentLoadingEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else { return Ok(()) };
                let mut id = 0;
                args.NavigationId(&mut id)?;
                here.borrow_mut().take_if(|(of, _)| *of == id);
                Ok(())
            })),
            &mut 0,
        )?;
        core.add_NavigationCompleted(
            &NavigationCompletedEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else { return Ok(()) };
                let mut id = 0;
                args.NavigationId(&mut id)?;
                over.borrow_mut().take_if(|(of, _)| *of == id);
                Ok(())
            })),
            &mut 0,
        )?;
        core.add_WebResourceRequested(
            &WebResourceRequestedEventHandler::create(Box::new(move |sender, args| {
                let Some(args) = args else { return Ok(()) };
                let mut uri = PWSTR::null();
                let request = args.Request()?;
                request.Uri(&mut uri)?;
                let uri = take_pwstr(uri);
                // WebView2 supplies a canonical URI. Avoid parsing normal
                // HTTPS traffic twice while preserving the HTTP/WS guard.
                let plaintext = !uri.starts_with("https://")
                    && floe::address::plaintext_remote(&uri)
                    && !brings_http(
                        &proxy,
                        &uri,
                        coming.borrow().as_ref().map(|(_, uri)| uri.as_str()),
                        sender.clone(),
                        &args,
                    );
                let shield = &proxy.shield;
                let ad = !plaintext
                    && shield
                        .filter
                        .blocks_request(&uri, &shield.policy.borrow(), || {
                            let mut context = COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL;
                            args.ResourceContext(&mut context).ok()?;
                            if context == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT
                                && site(&uri) == *destination.borrow()
                            {
                                return None;
                            }
                            top_url(sender)
                        });
                if plaintext || ad {
                    let response = environment.CreateWebResourceResponse(
                        None,
                        403,
                        w!("Blocked by floe"),
                        w!("Cache-Control: no-store"),
                    )?;
                    args.SetResponse(&response)?;
                    if ad {
                        proxy.blocked();
                    }
                } else {
                    // Leave the engine's referrer policy intact for web requests.
                    // A same-origin preload can still carry a callback secret.
                    let headers = request.Headers()?;
                    let mut value = PWSTR::null();
                    if headers.GetHeader(w!("Referer"), &mut value).is_ok() {
                        let referer = take_pwstr(value);
                        if let Ok(url) = url::Url::parse(&referer) {
                            if floe::address::sensitive(&url) {
                                let root = format!("{}/", url.origin().ascii_serialization());
                                headers.SetHeader(w!("Referer"), &HSTRING::from(root))?;
                            }
                        }
                    }
                }
                Ok(())
            })),
            &mut 0,
        )?;
    }
    Ok(())
}

/// One small stylesheet per document. A site CSP can decline it. Never
/// publish the list of paused sites, observe the DOM or run a polling loop.
pub fn cosmetics(view: &WebView, proxy: &Proxy) -> Result<()> {
    let Some(host) = shown(view).and_then(|url| site(&url)) else {
        return Ok(());
    };
    let shield = &proxy.shield;
    let active = shield.filter.active(&host, &shield.policy.borrow());
    let host = serde_json::to_string(&host)?;
    view.evaluate_script(&format!(
        r#"(() => {{
        if (location.hostname.replace(/\.$/, "") !== {host}) return;
        const old = document.querySelector("style[data-floe-slots]");
        if (!{active}) {{ old?.remove(); return; }}
        if (old || !document.head) return;
        const style = document.createElement("style");
        style.dataset.floeSlots = "";
        style.textContent = "{SLOTS} {{display:none!important}}";
        document.head.append(style);
    }})()"#
    ))?;
    Ok(())
}

type Viewport = (i32, i32, u32, u32, f64);

/// Expose the rail below the webview's HWND without changing the page's
/// viewport size. Windows owns the region after SetWindowRgn succeeds.
pub struct Frame {
    clip: std::cell::Cell<[i32; 4]>,
    viewport: std::cell::Cell<Option<Viewport>>,
}

impl Frame {
    pub fn new(_: &WebView) -> Result<Self> {
        Ok(Self {
            clip: std::cell::Cell::new([0; 4]),
            viewport: std::cell::Cell::new(None),
        })
    }

    /// The page has come in. A document without a background gets paper.
    pub fn unveil(&self, view: &WebView) -> Result<()> {
        Ok(view.set_background_color((255, 255, 255, 255))?)
    }

    pub fn show(&self, view: &WebView, visible: bool) -> Result<()> {
        view.set_visible(visible)?;
        // Let WebView2 trim a background tab without suspending audio,
        // form state or script execution. Older runtimes lack this hint.
        if let Ok(core) = view.webview().cast::<ICoreWebView2_19>() {
            let target = if visible {
                COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
            } else {
                COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
            };
            unsafe {
                let _ = core.SetMemoryUsageTargetLevel(target);
            }
        }
        Ok(())
    }

    pub fn place(
        &self,
        view: &WebView,
        rect: super::Bounds,
        scale: f64,
        _: Option<[f64; 3]>,
    ) -> Result<()> {
        use windows::Win32::{
            Foundation::HWND,
            Graphics::Gdi::{CreateRoundRectRgn, DeleteObject, SetWindowRgn},
        };
        let viewport = (rect.x, rect.y, rect.width, rect.height, scale);
        if self.viewport.get() != Some(viewport) {
            view.set_bounds(rect.rect())?;
            self.viewport.set(Some(viewport));
        }
        let px = |x| (f64::from(x) * scale).round() as i32;
        let [left, top, right, bottom] = rect.clip;
        let cut = {
            [
                px(left),
                px(top),
                px(rect.width.saturating_sub(right)),
                px(rect.height.saturating_sub(bottom)),
            ]
        };
        if self.clip.get() == cut {
            return Ok(());
        }
        unsafe {
            let mut hwnd = HWND::default();
            view.controller().ParentWindow(&mut hwnd)?;
            let region = Some(CreateRoundRectRgn(
                cut[0],
                cut[1],
                cut[2] + 1,
                cut[3] + 1,
                px(28),
                px(28),
            ));
            if SetWindowRgn(hwnd, region, true) == 0 {
                if let Some(owned) = region {
                    let _ = DeleteObject(owned.into());
                }
                return Err("Unable to clip page".into());
            }
        }
        self.clip.set(cut);
        Ok(())
    }
}

/// Whether a view draws. Its native window stays, and with it the keyboard focus.
pub fn draw(view: &WebView, on: bool) {
    unsafe {
        let _ = view.controller().SetIsVisible(on);
    }
}

// Keep cookies, local storage and IndexedDB across restarts. ClearBrowsingDataAll
// is reserved for the user's explicit Clear browsing data command.
fn forget_visits(web: &ICoreWebView2, done: impl FnOnce() + 'static) -> windows::core::Result<()> {
    let finished = ClearBrowsingDataCompletedHandler::create(Box::new(move |result| {
        if result.is_err() {
            eprintln!("floe: WebView2 history cleanup failed");
        }
        done();
        Ok(())
    }));
    unsafe {
        let profile = web.cast::<ICoreWebView2_13>()?.Profile()?;
        profile.cast::<ICoreWebView2Profile2>()?.ClearBrowsingData(
            COREWEBVIEW2_BROWSING_DATA_KINDS_BROWSING_HISTORY
                | COREWEBVIEW2_BROWSING_DATA_KINDS_DOWNLOAD_HISTORY
                | COREWEBVIEW2_BROWSING_DATA_KINDS_DISK_CACHE,
            &finished,
        )
    }
    .inspect_err(|_| eprintln!("floe: could not start WebView2 history cleanup"))
}

pub fn containers(chrome: &WebView) -> bool {
    chrome
        .environment()
        .cast::<ICoreWebView2Environment10>()
        .is_ok()
}

// Keep browser flags identical for every controller opening a given user-data folder.
pub fn browser(context: &mut wry::WebContext) -> wry::WebViewBuilder<'_> {
    use wry::WebViewBuilderExtWindows;
    wry::WebViewBuilder::new_with_web_context(context).with_additional_browser_args(concat!(
        "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,SkiaGraphite",
        // Suppress WebView2's own background startup traffic, including
        // Edge configuration lookups. Page traffic still uses native TLS.
        " --disable-background-networking",
        " --autoplay-policy=no-user-gesture-required",
    ))
}

fn container_directory(key: [u8; 16]) -> Result<std::path::PathBuf> {
    let root = floe::preferences::path().ok_or("No persistent profile directory")?;
    Ok(root.with_file_name("Containers").join(profile_name(key)))
}

pub fn container_context(key: [u8; 16]) -> Result<wry::WebContext> {
    Ok(wry::WebContext::new(Some(container_directory(key)?)))
}

pub fn verify_store(view: &WebView, expected: Option<[u8; 16]>) -> Result<()> {
    unsafe {
        let profile = view.webview().cast::<ICoreWebView2_13>()?.Profile()?;
        // Never automatically erase a profile redirected outside floe by a
        // runtime override. Require the selective cleanup interface up front.
        profile.cast::<ICoreWebView2Profile2>()?;
        let folder = match expected {
            Some(id) => container_directory(id)?,
            None => profile_directory().ok_or("Missing WebView2 directory")?,
        };
        let mut path = PWSTR::null();
        profile.ProfilePath(&mut path)?;
        let actual = std::path::PathBuf::from(take_pwstr(path));
        if floe::storage::linked(&folder.symlink_metadata()?)
            || !actual.canonicalize()?.starts_with(folder.canonicalize()?)
        {
            return Err("Unexpected WebView2 profile directory".into());
        }
        let mut private = BOOL::default();
        profile.IsInPrivateModeEnabled(&mut private)?;
        if private.as_bool() {
            return Err("WebView2 selected a temporary profile".into());
        }
        if let Some(key) = expected {
            let mut actual = PWSTR::null();
            profile.ProfileName(&mut actual)?;
            if !take_pwstr(actual).eq_ignore_ascii_case(&profile_name(key)) {
                return Err("Unexpected WebView2 profile".into());
            }
        }
    }
    Ok(())
}

pub fn profile_name(id: [u8; 16]) -> String {
    format!("floe-{}", uuid::Uuid::from_bytes(id).simple())
}

/// A sleeping container may have no controller. Open its named profile
/// without navigating, and verify the name before anything is erased.
fn hidden(window: &tao::window::Window, chrome: &WebView, id: [u8; 16]) -> Result<WebView> {
    use wry::WebViewBuilderExtWindows;
    if !containers(chrome) {
        return Err("Profiles unavailable".into());
    }
    let name = profile_name(id);
    let mut context = container_context(id)?;
    let view = browser(&mut context)
        .with_visible(false)
        .with_focused(false)
        .with_profile_name(&name)
        .build_as_child(window)?;
    verify_store(&view, Some(id))?;
    Ok(view)
}

// Keep hidden controllers alive until the asynchronous clears finish. Use
// Tao's event loop even during close so a hung renderer cannot block exit.
#[derive(Default)]
pub struct VisitCleanup {
    pending: Vec<(Rc<std::cell::Cell<bool>>, Option<WebView>)>,
    deadline: Option<std::time::Instant>,
}

impl VisitCleanup {
    pub fn start(&mut self, window: &tao::window::Window, chrome: &WebView) -> Result<()> {
        verify_store(chrome, None)?;
        self.clear(chrome, None)?;
        // Include sleeping containers, even if their session file was lost.
        let parent = floe::preferences::path()
            .ok_or("Missing profile")?
            .with_file_name("Containers");
        if parent.try_exists()? {
            floe::storage::directory(&parent)?;
            for entry in std::fs::read_dir(parent)? {
                let entry = entry?;
                let name = entry.file_name();
                let Some(id) = name
                    .to_str()
                    .and_then(|s| s.strip_prefix("floe-"))
                    .and_then(|s| uuid::Uuid::parse_str(s).ok())
                    .map(|id| *id.as_bytes())
                else {
                    continue;
                };
                if name != std::ffi::OsStr::new(&profile_name(id))
                    || !entry.file_type()?.is_dir()
                    || floe::storage::linked(&entry.metadata()?)
                {
                    continue;
                }
                let view = hidden(window, chrome, id)?;
                self.clear(chrome, Some(view))?;
            }
        }
        Ok(())
    }

    fn clear(&mut self, chrome: &WebView, view: Option<WebView>) -> Result<()> {
        let done = Rc::new(std::cell::Cell::new(false));
        let signal = done.clone();
        forget_visits(&view.as_ref().unwrap_or(chrome).webview(), move || {
            signal.set(true)
        })?;
        self.pending.push((done, view));
        self.deadline = Some(std::time::Instant::now() + std::time::Duration::from_secs(5));
        Ok(())
    }

    pub fn pending(&mut self, now: std::time::Instant) -> bool {
        self.pending.retain(|(done, _)| !done.get());
        if !self.pending.is_empty() && self.deadline.is_some_and(|at| now >= at) {
            eprintln!("floe: WebView2 history cleanup timed out");
            self.pending.clear();
        }
        !self.pending.is_empty()
    }
}

pub fn delete_store(
    window: &tao::window::Window,
    chrome: &WebView,
    id: [u8; 16],
    _: Proxy,
) -> Result<()> {
    let view = hidden(window, chrome, id)?;
    unsafe {
        let profile = view.webview().cast::<ICoreWebView2_13>()?.Profile()?;
        profile.cast::<ICoreWebView2Profile8>()?.Delete()?;
    }
    Ok(())
}

/// Erase cookies, site data and cache, and keep the profile itself. The view
/// that is returned has to live until `done` is called.
pub fn clear_store(
    window: &tao::window::Window,
    chrome: &WebView,
    id: Option<[u8; 16]>,
    done: impl FnOnce(bool) + 'static,
) -> Result<Option<WebView>> {
    // The window's own view has the default profile, as Personal does.
    let view = id.map(|id| hidden(window, chrome, id)).transpose()?;
    let web = view.as_ref().unwrap_or(chrome);
    verify_store(web, id)?;
    let finished = ClearBrowsingDataCompletedHandler::create(Box::new(move |result| {
        done(result.is_ok());
        Ok(())
    }));
    unsafe {
        let profile = web.webview().cast::<ICoreWebView2_13>()?.Profile()?;
        (profile.cast::<ICoreWebView2Profile2>()?).ClearBrowsingDataAll(&finished)?;
    }
    Ok(view)
}

pub struct Material(windows::Win32::Foundation::HWND);
impl Material {
    pub fn new(window: &tao::window::Window, _: &WebView) -> Option<Self> {
        use tao::platform::windows::WindowExtWindows;
        let value = Self(windows::Win32::Foundation::HWND(window.hwnd() as _));
        value.set(true).then_some(value)
    }
    fn attribute(&self, key: i32, value: i32) -> bool {
        use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWINDOWATTRIBUTE};
        // The Tao window owns the HWND for the lifetime of this material.
        unsafe {
            DwmSetWindowAttribute(
                self.0,
                DWMWINDOWATTRIBUTE(key),
                std::ptr::from_ref(&value).cast(),
                4,
            )
            .is_ok()
        }
    }
    pub fn set(&self, on: bool) -> bool {
        self.attribute(38, if on { 3 } else { 1 })
    }
    /// DWMWA_BORDER_COLOR. Windows outlines the window, which is loudest while the
    /// search has the keyboard. The outer pixel stays outside of the web view, and
    /// without a border the backdrop shines through it, so it wears floe's paper.
    pub fn edge(&self, rgb: u32) {
        let [_, r, g, b] = rgb.to_be_bytes();
        self.attribute(34, i32::from_be_bytes([0, b, g, r]));
    }
    pub fn dark(&self, on: bool) {
        self.attribute(20, i32::from(on));
    }
}
