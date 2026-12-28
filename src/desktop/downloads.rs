//! Files that pages hand over instead of showing.
//!
//! The desk decides where a file goes and holds the native download until it
//! ends. A page that is closed meanwhile is parked, because its download ends
//! with it on Windows. Pages never learn where a file went.
use super::{session, Event, Proxy, Result, TabId};
use floe::{
    downloads::{Downloads, State},
    preferences,
};
use serde_json::json;
use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    rc::Rc,
    time::Duration,
};
use wry::WebView;

pub use native::{listen, Watch};

/// How often a running download reports its size.
pub const PACE: Duration = Duration::from_millis(200);
/// A page that starts more than this at once is flooding the folder.
const CROWD: usize = 10;

/// The view that asked for a download.
#[derive(Clone, Copy, Debug)]
pub struct Origin {
    pub tab: TabId,
    /// Set when it was a window that the tab had opened.
    pub popup: Option<u32>,
}

struct Live {
    id: u64,
    from: Origin,
    native: native::Transfer,
    /// Attempts that broke. Without them WebView2 is silent about the next one.
    #[cfg(windows)]
    broken: Vec<native::Transfer>,
}

#[derive(Default)]
pub struct Desk {
    list: RefCell<Downloads>,
    live: RefCell<Vec<Live>>,
    /// Ended without a file. They are let go outside of their own callbacks.
    spent: RefCell<Vec<native::Transfer>>,
    file: Option<PathBuf>,
}

impl Desk {
    pub fn load() -> Self {
        let file = preferences::path().map(|p| p.with_file_name("downloads.json"));
        let list = file.as_deref().map(Downloads::load).unwrap_or_default();
        Self {
            list: RefCell::new(list),
            file,
            ..Default::default()
        }
    }

    pub fn busy(&self) -> bool {
        !self.live.borrow().is_empty()
    }

    /// Whether this tab, or a window it opened, has a download running.
    pub fn holds(&self, tab: TabId) -> bool {
        self.live.borrow().iter().any(|l| l.from.tab == tab)
    }

    pub fn holds_popup(&self, id: u32) -> bool {
        (self.live.borrow().iter()).any(|l| l.from.popup == Some(id))
    }

    /// Take a new download in. The file goes to the path this returns.
    fn begin(
        &self,
        from: Origin,
        suggested: &str,
        total: Option<u64>,
        native: native::Transfer,
    ) -> Result<(u64, PathBuf)> {
        let mut live = self.live.borrow_mut();
        if live.iter().filter(|l| l.from.tab == from.tab).count() >= CROWD {
            return Err("Too many downloads from one page".into());
        }
        let folder = native::folder().ok_or("No Downloads folder")?;
        std::fs::create_dir_all(&folder)?;
        let (id, path) = {
            let mut list = self.list.borrow_mut();
            let new = list.start(&folder, suggested, total);
            (new.id, new.path.clone())
        };
        live.push(Live {
            id,
            from,
            native,
            #[cfg(windows)]
            broken: Vec::new(),
        });
        drop(live);
        self.save();
        Ok((id, path))
    }

    /// Another attempt at a download that `broke` goes on under its number and name.
    #[cfg(windows)]
    fn again(
        &self,
        broke: impl Fn(&native::Transfer) -> bool,
        native: &native::Transfer,
    ) -> Option<(u64, PathBuf)> {
        let mut live = self.live.borrow_mut();
        let old = live.iter_mut().find(|l| broke(&l.native))?;
        let broken = std::mem::replace(&mut old.native, native.clone());
        old.broken.push(broken);
        Some((old.id, self.path(old.id)?))
    }

    fn take(&self, id: u64) -> Option<Live> {
        let mut live = self.live.borrow_mut();
        let at = live.iter().position(|l| l.id == id)?;
        Some(live.remove(at))
    }

    fn end(&self, id: u64, state: State) {
        let Some(gone) = self.take(id) else {
            return;
        };
        let path = self.path(id);
        let size = path.as_deref().and_then(|p| p.metadata().ok());
        self.list
            .borrow_mut()
            .finish(id, state, size.map(|m| m.len()));
        if state != State::Completed {
            self.spent.borrow_mut().push(gone.native);
        }
        self.save();
    }

    fn path(&self, id: u64) -> Option<PathBuf> {
        self.list.borrow().get(id).map(|d| d.path.clone())
    }

    fn save(&self) {
        let Some(file) = &self.file else {
            return;
        };
        let saved = (self.list.borrow().to_json().map_err(std::io::Error::from))
            .and_then(|bytes| session::write_atomic(file, &bytes));
        if let Err(error) = saved {
            eprintln!("floe: downloads were not saved: {error}");
        }
    }

    /// Ask every running download how far it is.
    pub fn poll(&self) -> bool {
        let live = self.live.borrow();
        let mut list = self.list.borrow_mut();
        live.iter().fold(false, |changed, l| {
            let (received, total) = l.native.progress();
            list.progress(l.id, received, total) || changed
        })
    }

    pub fn sweep(&self) {
        for native in self.spent.take() {
            native.cancel(None);
        }
    }

    fn stop(&self, which: impl Fn(&Live) -> bool, state: State) {
        let (gone, stay): (Vec<_>, Vec<_>) = self.live.take().into_iter().partition(which);
        self.live.replace(stay);
        for l in gone {
            self.list.borrow_mut().finish(l.id, state, None);
            l.native.cancel(self.path(l.id));
        }
        self.save();
    }

    pub fn cancel(&self, id: u64) {
        self.stop(|l| l.id == id, State::Canceled);
    }

    pub fn cancel_from(&self, tab: TabId) {
        if self.holds(tab) {
            self.stop(|l| l.from.tab == tab, State::Canceled);
        }
    }

    /// floe is closing. What has not arrived will not.
    pub fn close(&self) {
        if self.busy() {
            self.stop(|_| true, State::Failed);
        }
    }

    pub fn clear(&self) {
        self.list.borrow_mut().clear();
        self.save();
    }

    /// The file of a finished download, if it is still there.
    fn finished(&self, id: u64) -> Option<PathBuf> {
        let list = self.list.borrow();
        let d = list.get(id).filter(|d| d.state == State::Completed)?;
        d.path.exists().then(|| d.path.clone())
    }

    /// Returns whether there was a file to open.
    pub fn open(&self, id: u64) -> Result<bool> {
        self.finished(id)
            .map_or(Ok(false), |path| native::open(&path).map(|()| true))
    }

    pub fn show(&self, id: u64) -> Result<bool> {
        self.finished(id)
            .map_or(Ok(false), |path| native::show(&path).map(|()| true))
    }

    /// What the chrome draws. It never needs the path.
    pub fn state(&self) -> serde_json::Value {
        let list = self.list.borrow();
        (list.items().iter())
            .map(|d| {
                json!({
                    "id": d.id, "name": d.name, "state": d.state,
                    "received": d.received, "total": d.total,
                    "gone": d.state == State::Completed && !d.path.exists(),
                })
            })
            .collect()
    }
}

/// Tests must not write into anybody's real folder.
fn chosen_folder() -> Option<PathBuf> {
    std::env::var_os("FLOE_DOWNLOADS")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
}

#[cfg(windows)]
mod native {
    use super::*;
    use webview2_com::{
        take_pwstr, DownloadStartingEventHandler, Microsoft::Web::WebView2::Win32::*,
        StateChangedEventHandler,
    };
    use windows::{
        core::{Interface, HSTRING, PWSTR},
        Win32::{
            System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED},
            UI::{
                Shell::{
                    FOLDERID_Downloads, ILCreateFromPathW, ILFree, SHGetKnownFolderPath,
                    SHOpenFolderAndSelectItems, ShellExecuteW, KF_FLAG_DEFAULT,
                },
                WindowsAndMessaging::SW_SHOWNORMAL,
            },
        },
    };
    use wry::WebViewExtWindows;

    /// WebView2 owns the handler.
    pub type Watch = ();

    #[derive(Clone)]
    pub struct Transfer(ICoreWebView2DownloadOperation);

    impl Transfer {
        pub fn progress(&self) -> (u64, Option<u64>) {
            let (mut received, mut total) = (0, 0);
            unsafe {
                let _ = self.0.BytesReceived(&mut received);
                let _ = self.0.TotalBytesToReceive(&mut total);
            }
            (received.max(0) as u64, known(total))
        }
        fn address(&self) -> Option<String> {
            let mut uri = PWSTR::null();
            unsafe { self.0.Uri(&mut uri).ok()? };
            Some(take_pwstr(uri))
        }
        /// WebView2 tries a broken connection again with a new operation. The
        /// old one stays in progress for good, but it has a reason.
        fn broke(&self) -> bool {
            let mut state = COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED;
            let mut reason = COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_NONE;
            unsafe {
                let _ = self.0.State(&mut state);
                let _ = self.0.InterruptReason(&mut reason);
            }
            state == COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS
                && reason != COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_NONE
        }
        /// WebView2 removes what it has written so far.
        pub fn cancel(&self, _: Option<PathBuf>) {
            unsafe {
                let _ = self.0.Cancel();
            }
        }
    }

    fn known(total: i64) -> Option<u64> {
        u64::try_from(total).ok().filter(|n| *n > 0)
    }

    pub fn folder() -> Option<PathBuf> {
        chosen_folder().or_else(|| unsafe {
            // take_pwstr frees the string with CoTaskMemFree, as it must be.
            let path = SHGetKnownFolderPath(&FOLDERID_Downloads, KF_FLAG_DEFAULT, None).ok()?;
            Some(take_pwstr(path).into())
        })
    }

    pub fn listen(view: &WebView, desk: &Rc<Desk>, proxy: Proxy, from: Origin) -> Result<Watch> {
        let core = view.webview().cast::<ICoreWebView2_4>()?;
        let desk = Rc::downgrade(desk);
        let starting = DownloadStartingEventHandler::create(Box::new(move |_, args| {
            let Some(args) = args else { return Ok(()) };
            unsafe {
                // floe shows its own list.
                args.SetHandled(true)?;
                let operation = args.DownloadOperation()?;
                let mut suggested = PWSTR::null();
                args.ResultFilePath(&mut suggested)?;
                let suggested = PathBuf::from(take_pwstr(suggested));
                let name = suggested.file_name().unwrap_or_default().to_string_lossy();
                let mut total = 0;
                operation.TotalBytesToReceive(&mut total)?;
                let begun = desk.upgrade().ok_or("The window is closing".into());
                let begun = begun.and_then(|desk| {
                    let native = Transfer(operation.clone());
                    let address = native.address();
                    match desk.again(|old| old.broke() && old.address() == address, &native) {
                        Some(same) => Ok(same),
                        None => desk.begin(from, &name, known(total), native),
                    }
                });
                match begun {
                    Ok((id, path)) => {
                        args.SetResultFilePath(&HSTRING::from(path.as_path()))?;
                        watch(&operation, id, desk.clone(), proxy.clone(), from)?;
                    }
                    Err(error) => {
                        eprintln!("floe: download refused: {error}");
                        args.SetCancel(true)?;
                    }
                }
            }
            let _ = proxy.send_event(Event::Download(from, true));
            Ok(())
        }));
        unsafe { core.add_DownloadStarting(&starting, &mut 0)? };
        Ok(())
    }

    fn watch(
        operation: &ICoreWebView2DownloadOperation,
        id: u64,
        desk: std::rc::Weak<Desk>,
        proxy: Proxy,
        from: Origin,
    ) -> windows::core::Result<()> {
        let changed = StateChangedEventHandler::create(Box::new(move |operation, _| {
            let (Some(operation), Some(desk)) = (operation, desk.upgrade()) else {
                return Ok(());
            };
            let mut state = COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS;
            let mut reason = COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_NONE;
            unsafe {
                operation.State(&mut state)?;
                operation.InterruptReason(&mut reason)?;
            }
            desk.end(
                id,
                match state {
                    COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS => return Ok(()),
                    COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED => State::Completed,
                    _ if reason == COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_USER_CANCELED => {
                        State::Canceled
                    }
                    _ => {
                        eprintln!("floe: a download failed, reason {}", reason.0);
                        State::Failed
                    }
                },
            );
            let _ = proxy.send_event(Event::Download(from, false));
            Ok(())
        }));
        unsafe { operation.add_StateChanged(&changed, &mut 0) }
    }

    /// Windows itself warns about programs, because WebView2 marks every file
    /// as one from the internet.
    pub fn open(path: &Path) -> Result<()> {
        let file = HSTRING::from(path);
        let done = unsafe { ShellExecuteW(None, None, &file, None, None, SW_SHOWNORMAL) };
        // Values up to 32 are errors.
        if done.0 as usize <= 32 {
            return Err(format!("Windows could not open the file ({})", done.0 as usize).into());
        }
        Ok(())
    }

    /// The call waits until Explorer has selected the file, and fails when its
    /// window is closed before that. Neither may reach the window of floe.
    pub fn show(path: &Path) -> Result<()> {
        let file = HSTRING::from(path);
        std::thread::Builder::new().spawn(move || unsafe {
            if CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_err() {
                return eprintln!("floe: Explorer is not available");
            }
            let item = ILCreateFromPathW(&file);
            if !item.is_null() {
                if let Err(error) = SHOpenFolderAndSelectItems(item, None, 0) {
                    eprintln!("floe: Explorer did not select the file: {error}");
                }
                ILFree(Some(item));
            }
            CoUninitialize();
        })?;
        Ok(())
    }
}

#[cfg(target_os = "macos")]
mod native {
    use super::*;
    use block2::{DynBlock, RcBlock};
    use objc2::{
        define_class, msg_send,
        rc::Retained,
        runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject, Sel},
        DefinedClass, MainThreadMarker, MainThreadOnly, Message,
    };
    use objc2_app_kit::NSWorkspace;
    use objc2_foundation::{
        NSArray, NSData, NSDictionary, NSError, NSProgressReporting, NSString, NSURLResponse, NSURL,
    };
    use objc2_web_kit::{
        WKDownload, WKDownloadDelegate, WKNavigationAction, WKNavigationDelegate,
        WKNavigationResponse, WKWebView,
    };
    use std::{cell::Cell, rc::Weak};
    use wry::WebViewExtMacOS;

    /// Must live as long as the view, which does not retain it.
    pub type Watch = Retained<Gate>;

    /// WebKit does not retain the delegate, so both live in here.
    pub struct Transfer {
        download: Retained<WKDownload>,
        _carrier: Retained<Carrier>,
    }

    impl Transfer {
        pub fn progress(&self) -> (u64, Option<u64>) {
            let progress = self.download.progress();
            let count = |n: i64| u64::try_from(n).ok();
            (
                count(progress.completedUnitCount()).unwrap_or(0),
                count(progress.totalUnitCount()).filter(|n| *n > 0),
            )
        }
        /// WebKit writes into the final place and leaves a part of the file.
        /// `partial` was free when the download began, so it is ours.
        pub fn cancel(&self, partial: Option<PathBuf>) {
            let Some(partial) = partial else {
                return;
            };
            let _ = std::fs::remove_file(&partial);
            let done = RcBlock::new(move |_: *mut NSData| {
                let _ = std::fs::remove_file(&partial);
            });
            unsafe { self.download.cancel(Some(&done)) };
        }
    }

    pub struct Rules {
        desk: Weak<Desk>,
        proxy: Proxy,
        from: Origin,
        /// wry's delegate, which allows, loads and turns responses into downloads.
        rest: Retained<ProtocolObject<dyn WKNavigationDelegate>>,
    }

    define_class!(
        /// Takes the downloads of one web view and leaves all else to wry.
        // SAFETY: NSObject has no subclassing requirements and Gate has no Drop.
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        #[ivars = Rules]
        #[name = "FloeDownloadGate"]
        pub struct Gate;

        impl Gate {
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

        unsafe impl NSObjectProtocol for Gate {}

        unsafe impl WKNavigationDelegate for Gate {
            #[unsafe(method(webView:navigationAction:didBecomeDownload:))]
            fn from_action(&self, _: &WKWebView, _: &WKNavigationAction, download: &WKDownload) {
                self.take(download);
            }
            #[unsafe(method(webView:navigationResponse:didBecomeDownload:))]
            fn from_response(&self, _: &WKWebView, _: &WKNavigationResponse, download: &WKDownload) {
                self.take(download);
            }
        }
    );

    impl Gate {
        fn take(&self, download: &WKDownload) {
            let me = self.ivars();
            let carrier = Carrier::alloc(self.mtm()).set_ivars(Load {
                desk: me.desk.clone(),
                proxy: me.proxy.clone(),
                from: me.from,
                id: Cell::new(None),
                waiting: RefCell::new(None),
            });
            let carrier: Retained<Carrier> = unsafe { msg_send![super(carrier), init] };
            unsafe { download.setDelegate(Some(ProtocolObject::from_ref(&*carrier))) };
            // Nothing else holds it until the desk knows the download.
            let same = carrier.clone();
            carrier.ivars().waiting.replace(Some(same));
        }
    }

    pub struct Load {
        desk: Weak<Desk>,
        proxy: Proxy,
        from: Origin,
        id: Cell<Option<u64>>,
        waiting: RefCell<Option<Retained<Carrier>>>,
    }

    define_class!(
        /// Follows one download from its name to its end.
        // SAFETY: NSObject has no subclassing requirements and Carrier has no Drop.
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        #[ivars = Load]
        #[name = "FloeDownload"]
        pub struct Carrier;

        unsafe impl NSObjectProtocol for Carrier {}

        unsafe impl WKDownloadDelegate for Carrier {
            #[unsafe(method(download:decideDestinationUsingResponse:suggestedFilename:completionHandler:))]
            fn decide(
                &self,
                download: &WKDownload,
                response: &NSURLResponse,
                suggested: &NSString,
                answer: &DynBlock<dyn Fn(*mut NSURL)>,
            ) {
                let _me = self.ivars().waiting.take();
                let url = self.begin(download, response, suggested);
                answer.call((url
                    .as_ref()
                    .map_or(std::ptr::null_mut(), |u| Retained::as_ptr(u).cast_mut()),));
                self.tell(true);
            }

            #[unsafe(method(downloadDidFinish:))]
            fn finished(&self, _: &WKDownload) {
                self.end(State::Completed);
            }

            #[unsafe(method(download:didFailWithError:resumeData:))]
            fn failed(&self, _: &WKDownload, _: &NSError, _: Option<&NSData>) {
                self.end(State::Failed);
            }
        }
    );

    impl Carrier {
        fn begin(
            &self,
            download: &WKDownload,
            response: &NSURLResponse,
            suggested: &NSString,
        ) -> Option<Retained<NSURL>> {
            let me = self.ivars();
            let total = u64::try_from(response.expectedContentLength()).ok();
            let native = Transfer {
                download: download.retain(),
                _carrier: self.retain(),
            };
            let begun = me.desk.upgrade()?.begin(
                me.from,
                &suggested.to_string(),
                total.filter(|n| *n > 0),
                native,
            );
            match begun {
                Ok((id, path)) => {
                    me.id.set(Some(id));
                    Some(url(&path))
                }
                Err(error) => {
                    eprintln!("floe: download refused: {error}");
                    None
                }
            }
        }

        fn end(&self, state: State) {
            // The desk lets go of this object while it is still running.
            let _me = (self.retain(), self.ivars().waiting.take());
            let me = self.ivars();
            if let Some((desk, id)) = me.desk.upgrade().zip(me.id.take()) {
                let path = desk.path(id);
                if let Some(path) = path.as_deref() {
                    if state == State::Completed {
                        quarantine(path);
                    } else {
                        let _ = std::fs::remove_file(path);
                    }
                }
                desk.end(id, state);
                self.tell(false);
            }
        }

        fn tell(&self, began: bool) {
            let me = self.ivars();
            let _ = me.proxy.send_event(Event::Download(me.from, began));
        }
    }

    fn url(path: &Path) -> Retained<NSURL> {
        NSURL::fileURLWithPath_isDirectory(&NSString::from_str(&path.to_string_lossy()), false)
    }

    /// WebKit does not mark files for an app without a sandbox. With the mark,
    /// Gatekeeper checks a program before it runs for the first time.
    fn quarantine(path: &Path) {
        let text = NSString::from_str;
        let mark = NSDictionary::from_slices(
            &[&*text("LSQuarantineAgentName"), &*text("LSQuarantineType")],
            &[&*text("floe"), &*text("LSQuarantineTypeWebDownload")],
        );
        // Documented key, with a dictionary of strings as its value.
        let marked = unsafe {
            url(path)
                .setResourceValue_forKey_error(Some(&mark), &text("NSURLQuarantinePropertiesKey"))
        };
        if let Err(error) = marked {
            eprintln!("floe: a download could not be quarantined: {error}");
        }
    }

    pub fn folder() -> Option<PathBuf> {
        chosen_folder()
            .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join("Downloads")))
    }

    pub fn listen(view: &WebView, desk: &Rc<Desk>, proxy: Proxy, from: Origin) -> Result<Watch> {
        let main = MainThreadMarker::new().ok_or("WebKit requires the main thread")?;
        let web = view.webview();
        let rest = unsafe { web.navigationDelegate() }.ok_or("No navigation delegate")?;
        let gate = Gate::alloc(main).set_ivars(Rules {
            desk: Rc::downgrade(desk),
            proxy,
            from,
            rest,
        });
        let gate: Retained<Gate> = unsafe { msg_send![super(gate), init] };
        unsafe { web.setNavigationDelegate(Some(ProtocolObject::from_ref(&*gate))) };
        Ok(gate)
    }

    pub fn open(path: &Path) -> Result<()> {
        if NSWorkspace::sharedWorkspace().openURL(&url(path)) {
            Ok(())
        } else {
            Err("macOS could not open the file".into())
        }
    }

    pub fn show(path: &Path) -> Result<()> {
        let files = NSArray::from_retained_slice(&[url(path)]);
        NSWorkspace::sharedWorkspace().activateFileViewerSelectingURLs(&files);
        Ok(())
    }
}
