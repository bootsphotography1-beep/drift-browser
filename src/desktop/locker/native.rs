//! The few things the engine and the system have to say.
use super::{count, passwords, Result, Shell, TabId};
use crate::desktop::Proxy;
use std::{
    hash::{BuildHasher, Hash, Hasher, RandomState},
    sync::Mutex,
    time::Duration,
};
use wry::WebView;

thread_local!(static SEED: RandomState = RandomState::new());

/// How long a copied secret stays on the clipboard.
const LOAN: Duration = Duration::from_secs(60);
/// The last secret that floe has put there: which copy it was, and its mark.
static LENT: Mutex<Option<(u64, u64)>> = Mutex::new(None);

fn loan() -> std::sync::MutexGuard<'static, Option<(u64, u64)>> {
    LENT.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

pub fn lent() -> bool {
    loan().is_some()
}

/// Copy a secret, and take it back after a while. The thread does not depend on
/// the window, which may be closed by then.
pub fn lend(secret: &str) -> Result<()> {
    let id = {
        let mut lent = loan();
        passwords::copy(secret)?;
        let id = count();
        *lent = Some((id, system::mark(secret)));
        id
    };
    if let Err(error) = std::thread::Builder::new()
        .name("clipboard".into())
        .spawn(move || {
            std::thread::sleep(LOAN);
            reclaim(Some(id));
        })
    {
        reclaim(Some(id));
        return Err(error.into());
    }
    Ok(())
}

/// Whatever somebody has copied since then stays.
pub fn take_back() {
    reclaim(None);
}

fn reclaim(expected: Option<u64>) {
    let mut lent = loan();
    if let Some(mark) = due(&mut lent, expected) {
        system::clear(mark);
    }
}

fn due(lent: &mut Option<(u64, u64)>, expected: Option<u64>) -> Option<u64> {
    lent.take_if(|(id, _)| expected.is_none_or(|wanted| *id == wanted))
        .map(|(_, mark)| mark)
}

#[test]
fn clipboard_deadline_only_reclaims_its_own_copy_and_lock_reclaims_now() {
    let mut latest = Some((2, 23));
    assert_eq!(due(&mut latest, Some(1)), None);
    assert_eq!(due(&mut latest, Some(2)), Some(23));
    assert_eq!(due(&mut latest, Some(2)), None);
    latest = Some((3, 42));
    assert_eq!(due(&mut latest, None), Some(42));
    assert!(latest.is_none());
}

/// A keyed digest of the cookies that scripts cannot read. Their values are not
/// kept, and the key is gone with the process.
fn digest(mut cookies: Vec<[String; 4]>) -> u64 {
    use zeroize::Zeroize;
    cookies.sort_unstable();
    let mut hasher = SEED.with(|s| s.build_hasher());
    cookies.hash(&mut hasher);
    cookies.iter_mut().flatten().for_each(Zeroize::zeroize);
    hasher.finish()
}

#[cfg(windows)]
mod system {
    use super::*;
    use crate::desktop::{locker::News, Event};
    use webview2_com::{
        take_pwstr, GetCookiesCompletedHandler, Microsoft::Web::WebView2::Win32::*,
        NavigationCompletedEventHandler, WebResourceResponseReceivedEventHandler,
    };
    use windows::core::{Interface, BOOL, HSTRING, PWSTR};
    use wry::WebViewExtWindows;

    pub fn session(view: &WebView, url: &str, tell: impl Fn(u64) + 'static) -> Option<()> {
        unsafe {
            let core = view.webview().cast::<ICoreWebView2_2>().ok()?;
            core.CookieManager()
                .ok()?
                .GetCookies(
                    &HSTRING::from(url),
                    &GetCookiesCompletedHandler::create(Box::new(move |result, list| {
                        result?;
                        let Some(list) = list else { return Ok(()) };
                        let mut count = 0;
                        list.Count(&mut count)?;
                        let mut found = Vec::new();
                        for i in 0..count {
                            let cookie = list.GetValueAtIndex(i)?;
                            let mut hidden = BOOL::default();
                            cookie.IsHttpOnly(&mut hidden)?;
                            if !hidden.as_bool() {
                                continue;
                            }
                            let mut parts = [PWSTR::null(); 4];
                            cookie.Name(&mut parts[0])?;
                            cookie.Domain(&mut parts[1])?;
                            cookie.Path(&mut parts[2])?;
                            cookie.Value(&mut parts[3])?;
                            found.push(parts.map(take_pwstr));
                        }
                        tell(digest(found));
                        Ok(())
                    })),
                )
                .ok()
        }
    }

    /// Listens to the answers for one page for as long as it is kept. Nothing is
    /// heard of any page that has not submitted a password.
    pub struct Answers {
        core: ICoreWebView2_2,
        tokens: [i64; 2],
    }

    impl Answers {
        pub fn new(view: &WebView, proxy: Proxy, tab: TabId, site: String) -> Option<Self> {
            let core = view.webview().cast::<ICoreWebView2_2>().ok()?;
            let mut tokens = [0; 2];
            let other = proxy.clone();
            unsafe {
                core.add_NavigationCompleted(
                    &NavigationCompletedEventHandler::create(Box::new(move |_, args| {
                        let Some(args) = args.and_then(|a| {
                            a.cast::<ICoreWebView2NavigationCompletedEventArgs2>().ok()
                        }) else {
                            return Ok(());
                        };
                        let mut status = 0;
                        args.HttpStatusCode(&mut status)?;
                        let news = News::Answer(tab, status.try_into().unwrap_or(0), true);
                        let _ = proxy.send_event(Event::Locker(news));
                        Ok(())
                    })),
                    &mut tokens[0],
                )
                .ok()?;
                core.add_WebResourceResponseReceived(
                    &WebResourceResponseReceivedEventHandler::create(Box::new(move |_, args| {
                        let Some(args) = args else { return Ok(()) };
                        let request = args.Request()?;
                        let (mut method, mut uri) = (PWSTR::null(), PWSTR::null());
                        request.Method(&mut method)?;
                        request.Uri(&mut uri)?;
                        let (method, uri) = (take_pwstr(method), take_pwstr(uri));
                        let same = url::Url::parse(&uri)
                            .is_ok_and(|u| u.origin().ascii_serialization() == site);
                        if !same || !matches!(method.as_str(), "POST" | "PUT" | "PATCH") {
                            return Ok(());
                        }
                        let mut status = 0;
                        args.Response()?.StatusCode(&mut status)?;
                        let news = News::Answer(tab, status.try_into().unwrap_or(0), false);
                        let _ = other.send_event(Event::Locker(news));
                        Ok(())
                    })),
                    &mut tokens[1],
                )
                .ok()?;
            }
            Some(Self { core, tokens })
        }
    }

    impl Drop for Answers {
        fn drop(&mut self) {
            unsafe {
                let _ = self.core.remove_NavigationCompleted(self.tokens[0]);
                let _ = self.core.remove_WebResourceResponseReceived(self.tokens[1]);
            }
        }
    }

    /// How long the computer has been awake. `Instant` also counts its sleep here.
    pub fn awake() -> Duration {
        use windows_sys::Win32::System::WindowsProgramming::QueryUnbiasedInterruptTime;
        let mut ticks = 0;
        unsafe { QueryUnbiasedInterruptTime(&mut ticks) };
        Duration::from_nanos(ticks.saturating_mul(100))
    }

    /// The clipboard counts its changes, but not when a copy has settled. So the
    /// text itself is compared, by a digest with a key that never leaves floe.
    static KEY: std::sync::LazyLock<RandomState> = std::sync::LazyLock::new(RandomState::new);
    fn digest_of(text: &[u16]) -> u64 {
        KEY.hash_one(text)
    }

    pub fn mark(secret: &str) -> u64 {
        digest_of(&zeroize::Zeroizing::new(
            secret.encode_utf16().collect::<Vec<_>>(),
        ))
    }

    pub fn clear(mark: u64) {
        use windows_sys::Win32::System::{
            DataExchange::{CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard},
            Memory::{GlobalLock, GlobalSize, GlobalUnlock},
        };
        const TEXT: u32 = 13; // CF_UNICODETEXT
        unsafe {
            // Another app can have it open for a moment.
            if !(0..10).any(|i| {
                std::thread::sleep(Duration::from_millis(i * 5));
                OpenClipboard(std::ptr::null_mut()) != 0
            }) {
                return;
            }
            let held = GetClipboardData(TEXT);
            let at = if held.is_null() {
                std::ptr::null()
            } else {
                GlobalLock(held).cast::<u16>().cast_const()
            };
            if !at.is_null() {
                let all = std::slice::from_raw_parts(at, GlobalSize(held) / 2);
                let end = all.iter().position(|&c| c == 0).unwrap_or(all.len());
                let ours = digest_of(&all[..end]) == mark;
                GlobalUnlock(held);
                if ours {
                    EmptyClipboard();
                }
            }
            CloseClipboard();
        }
    }

    /// Whether the lock screen is in front. Its desktop cannot be opened.
    pub fn locked() -> bool {
        use windows_sys::Win32::System::StationsAndDesktops::{
            CloseDesktop, OpenInputDesktop, DESKTOP_READOBJECTS,
        };
        unsafe {
            let desktop = OpenInputDesktop(0, 0, DESKTOP_READOBJECTS);
            if desktop.is_null() {
                return true;
            }
            CloseDesktop(desktop);
        }
        false
    }
}

#[cfg(target_os = "macos")]
mod system {
    use super::*;
    use objc2_foundation::{NSArray, NSHTTPCookie};
    use objc2_web_kit::WKHTTPCookieStore;
    use wry::WebViewExtMacOS;

    pub fn session(view: &WebView, url: &str, tell: impl Fn(u64) + 'static) -> Option<()> {
        let host = url::Url::parse(url).ok()?.host_str()?.to_owned();
        let done = block2::RcBlock::new(move |list: std::ptr::NonNull<NSArray<NSHTTPCookie>>| {
            let list = unsafe { list.as_ref() };
            let mut found = Vec::new();
            for cookie in list {
                let domain = cookie.domain().to_string();
                let base = domain.trim_start_matches('.');
                let ours = host == base
                    || domain.starts_with('.')
                        && host.strip_suffix(base).is_some_and(|h| h.ends_with('.'));
                if ours && cookie.isHTTPOnly() {
                    found.push([
                        cookie.name().to_string(),
                        domain,
                        cookie.path().to_string(),
                        cookie.value().to_string(),
                    ]);
                }
            }
            tell(digest(found));
        });
        unsafe {
            let store = view.webview().configuration().websiteDataStore();
            let jar: objc2::rc::Retained<WKHTTPCookieStore> = store.httpCookieStore();
            jar.getAllCookies(&done);
        }
        Some(())
    }

    /// The navigation delegate of every page reports the answers (downloads.rs),
    /// because WebKit has only one of them. It says nothing about what a page
    /// fetches by itself, so a sign-in that never leaves its page offers nothing.
    pub struct Answers;
    impl Answers {
        pub fn new(_: &WebView, _: Proxy, _: TabId, _: String) -> Option<Self> {
            Some(Self)
        }
    }

    /// How long the computer has been awake. This clock stands still in its sleep.
    pub fn awake() -> Duration {
        thread_local!(static START: std::time::Instant = std::time::Instant::now());
        START.with(std::time::Instant::elapsed)
    }

    /// Reading the clipboard could make macOS ask, so only its changes count.
    pub fn mark(_: &str) -> u64 {
        objc2_app_kit::NSPasteboard::generalPasteboard().changeCount() as u64
    }

    pub fn clear(mark: u64) {
        let board = objc2_app_kit::NSPasteboard::generalPasteboard();
        if board.changeCount() as u64 == mark {
            board.clearContents();
        }
    }

    pub fn locked() -> bool {
        use objc2_core_foundation::{CFBoolean, CFDictionary, CFRetained, CFString, CFType};
        extern "C" {
            fn CGSessionCopyCurrentDictionary() -> Option<std::ptr::NonNull<CFDictionary>>;
        }
        unsafe {
            let Some(raw) = CGSessionCopyCurrentDictionary() else {
                return true;
            };
            let session: CFRetained<CFDictionary<CFString, CFType>> =
                CFRetained::cast_unchecked(CFRetained::from_raw(raw));
            session
                .get(&CFString::from_static_str("CGSSessionScreenIsLocked"))
                .and_then(|v| v.downcast::<CFBoolean>().ok())
                .is_some_and(|v| v.as_bool())
        }
    }
}
pub use system::{awake, locked, session, Answers};

impl Shell {
    #[cfg(windows)]
    pub(super) fn owner(&self) -> isize {
        use tao::platform::windows::WindowExtWindows;
        self.window.hwnd()
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_digest_follows_the_cookies_and_not_their_order() {
        let c = |name: &str, value: &str| [name, ".example.test", "/", value].map(String::from);
        let one = super::digest(vec![c("a", "1"), c("b", "2")]);
        assert_eq!(one, super::digest(vec![c("b", "2"), c("a", "1")]));
        assert_ne!(one, super::digest(vec![c("a", "1"), c("b", "3")]));
        assert_ne!(one, super::digest(vec![c("a", "1")]));
    }
}
