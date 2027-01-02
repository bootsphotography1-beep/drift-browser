//! One event loop owns all native handles. Only the bundled chrome can
//! submit commands. Web content has a separate, tab-scoped observation API.
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
use macos as platform;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows as platform;

mod canvas;
#[cfg(target_os = "macos")]
mod dialogs;
mod downloads;
mod favicon;
mod handoff;
mod history;
#[cfg(target_os = "macos")]
#[path = "macos_icons.rs"]
mod icon_links;
mod icons;
mod import;
mod keyboard;
mod locker;
mod memory;
#[cfg(target_os = "macos")]
#[path = "macos_menu.rs"]
mod menu;
#[cfg(any(target_os = "macos", test))]
mod menubar;
#[cfg(target_os = "macos")]
#[path = "macos_offer.rs"]
mod offer;
#[cfg(target_os = "macos")]
#[path = "macos_safari.rs"]
mod safari;
#[cfg(target_os = "macos")]
#[path = "macos_sheet.rs"]
mod sheet;
#[cfg(target_os = "macos")]
#[path = "macos_return.rs"]
mod trip;
// Run by `tests/mac_pages.rs`, which has the main thread. Unused elsewhere.
#[cfg(all(test, target_os = "macos"))]
#[allow(dead_code)]
pub mod page_test;
mod passwords;
#[cfg_attr(windows, path = "windows_gust.rs")]
#[cfg_attr(target_os = "macos", path = "macos_petals.rs")]
mod petals;
mod plain;
mod popup;
mod search;
mod session;
mod shield;
mod update;

const CLOSE: Duration = Duration::from_millis(380);
const OPEN: Duration = Duration::from_millis(1100);
const FRAME: Duration = Duration::from_micros(8333);

struct Transition {
    gust: petals::Gust,
    start: Instant,
    next: Instant,
    closing: bool,
    duration: Duration,
    frames: usize,
}

impl Transition {
    fn start(window: &Window, closing: bool, reduced: bool) -> Self {
        let start = Instant::now();
        let gust = petals::Gust::new(window, closing, reduced);
        let duration = if reduced {
            Duration::from_millis(130)
        } else if closing {
            CLOSE
        } else {
            OPEN
        };
        Self {
            gust,
            start,
            next: start,
            closing,
            duration,
            frames: 0,
        }
    }

    fn advance(&mut self, now: Instant) -> bool {
        let elapsed = now.saturating_duration_since(self.start);
        if elapsed >= self.duration {
            if std::env::var_os("FLOE_DIAGNOSTICS").is_some() {
                eprintln!(
                    "floe: gust closing={} frames={} elapsed_us={}",
                    self.closing,
                    self.frames,
                    elapsed.as_micros()
                );
            }
            return true;
        }
        if now >= self.next {
            let full = if self.closing { CLOSE } else { OPEN };
            self.gust
                .tick(elapsed.mul_f64(full.as_secs_f64() / self.duration.as_secs_f64()));
            self.frames += 1;
            self.next = (now + FRAME).min(self.start + self.duration);
        }
        false
    }
}
use floe::{
    address, backdrop, daylight,
    idle::Idle,
    layout::{self, Shape},
    model::{Browser, FolderId, TabHome, TabId, MAX_PANES},
    preferences::{self, Font, Preferences, Scene},
    sound::Sound,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    cell::Cell,
    collections::{HashMap, HashSet},
    rc::Rc,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};
use tao::{
    event::{Event as TaoEvent, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy, EventLoopWindowTarget},
    window::{ResizeDirection, Window, WindowBuilder, WindowId},
};
use url::Url;
use wry::{
    dpi::{LogicalPosition, LogicalSize},
    NewWindowResponse, PageLoadEvent, Rect, WebView, WebViewBuilder,
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
type Message = (WindowId, Event);

/// A page's callbacks follow it when its native view changes windows.
#[derive(Clone)]
struct Proxy {
    shield: Rc<shield::Shield>,
    plain: Rc<plain::Plain>,
    sender: EventLoopProxy<Message>,
    target: Rc<Cell<WindowId>>,
}
impl Proxy {
    fn for_window(&self, id: WindowId) -> Self {
        Self {
            shield: self.shield.clone(),
            plain: self.plain.clone(),
            sender: self.sender.clone(),
            target: Rc::new(Cell::new(id)),
        }
    }
    fn send_event(&self, event: Event) -> std::result::Result<(), ()> {
        self.sender
            .send_event((self.target.get(), event))
            .map_err(|_| ())
    }
}
const SETTINGS: &str = "floe:settings";
const BLANK: &str = "about:blank";
/// Runs in a page that is about to be seen for the first time. It gives the page
/// back the place it was scrolled to, waits until there is something to see, and
/// only then lets it come in over its skeleton.
const ARRIVE: &str = include_str!("arrive.js");
/// Space for the shadow beside the container menu.
const MENU_ROOM: i32 = 8;
const TICK: Duration = Duration::from_secs(5);
/// A closed page may glide away for this long. The chrome stops drawing in a
/// covered window, so the host does not wait for it.
const GLIDE: Duration = Duration::from_millis(600);

fn trace(message: &str) {
    if std::env::var_os("FLOE_DIAGNOSTICS").is_some() {
        // The wall clock in ms lets a harness count from the moment it spawned floe.
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default();
        eprintln!("floe: {message}\t{:.1}", now.as_secs_f64() * 1000.0);
    }
}

/// The landscapes behind a new tab: the land of each place in five lights, and
/// what stands close enough to move in the wind. `tools/skies` renders them.
fn picture(name: &str) -> Option<&'static [u8]> {
    macro_rules! pictures {
        ($($name:literal),* $(,)?) => {
            match name {
                $($name => &include_bytes!(concat!("../../assets/sky/", $name, ".webp"))[..],)*
                _ => return None,
            }
        };
    }
    Some(pictures!(
        "sakura/dawn",
        "sakura/day",
        "sakura/golden",
        "sakura/dusk",
        "sakura/night",
        "sakura/left",
        "sakura/right",
        "sakura/small",
        "bamboo/dawn",
        "bamboo/day",
        "bamboo/golden",
        "bamboo/dusk",
        "bamboo/night",
        "bamboo/left",
        "bamboo/right",
        "bamboo/small",
        "alpine/dawn",
        "alpine/day",
        "alpine/golden",
        "alpine/dusk",
        "alpine/night",
        "alpine/left",
        "alpine/right",
        "alpine/small",
        "coast/dawn",
        "coast/day",
        "coast/golden",
        "coast/dusk",
        "coast/night",
        "coast/left",
        "coast/right",
        "coast/small",
    ))
}

/// Where a picture of one's own is kept: beside the preferences.
fn backdrop_folder() -> Option<std::path::PathBuf> {
    Some(preferences::path()?.parent()?.to_owned())
}

fn window_bounds(window: &Window) -> Rect {
    let size = window.inner_size().to_logical::<u32>(window.scale_factor());
    Bounds {
        width: size.width,
        height: size.height,
        ..Default::default()
    }
    .rect()
}

// These messages can contain URLs, authorization codes and passwords.
// Keep event-loop diagnostics and panic reports independent of payloads.
impl std::fmt::Debug for Command {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Command(redacted)")
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum Command {
    /// Offer Safari for the page in front. Says whether it was asked for with
    /// the keyboard, which then goes to the offer. Only that can accept it.
    #[cfg(target_os = "macos")]
    Passkeys(bool),
    Password(passwords::Action),
    Vault(locker::Action),
    DetectBrowsers,
    Import(u64, import::Source),
    CancelSuggestions,
    Zoom(i8),
    Canvas(canvas::Request),
    /// Open the list of downloads, wherever the tabs are.
    Downloads,
    /// Send the list again. Files may have been moved in the meantime.
    DownloadList,
    DownloadMenu(Menu),
    Download(FileAction, u64),
    ClearDownloads,
    Init,
    DarkMode(bool),
    ShowPalette,
    /// Typed before the palette was there, and whether Enter followed.
    Ahead(String, bool),
    Dismiss,
    New,
    Close(TabId),
    /// Close a pin of any kind and take it off the list.
    RemovePin(TabId),
    UndoRemoval(TabId),
    UndoFolder(FolderId),
    CloseActive,
    Select(TabId),
    Pin(TabId),
    CloseAll,
    Split,
    Workspace(u64),
    AddWorkspace(String, Option<String>),
    /// The containers picked in the tour, by name and color. None is opened.
    SeedContainers(Vec<(String, String)>),
    /// Bring the sign-ins of Safari over, from the tour or from Settings.
    #[cfg(target_os = "macos")]
    FromSafari(safari::Ask),
    Go(String),
    Suggest(u64, u64, TabId, bool, String),
    Back,
    Forward,
    Reload,
    Address,
    Palette,
    Sidebar,
    Layout(Vec<Placement>),
    DropTab(TabId),
    Unsplit(TabId),
    /// The tabs in their new order after one was moved, the split it is in or
    /// has left, and the destination section or folder.
    Arrange(Vec<TabId>, TabId, Vec<TabId>, TabHome),
    /// Another order or shape for the panes on screen.
    Tile(Vec<TabId>, Shape),
    /// A new folder, pinned or not, around this tab. It gets its name next.
    AddFolder(bool, Option<TabId>),
    NameFolder(FolderId),
    RenameFolder(FolderId, String),
    PinFolder(FolderId, bool),
    FoldFolder(FolderId, bool),
    DeleteFolder(FolderId),
    Shelve(TabId, TabHome),
    /// Something is dragged across the pages, and nothing in them gets marked.
    Hold(bool),
    Settings,
    /// Settings, at the list of commands and shortcuts.
    #[cfg(any(target_os = "macos", test))]
    Reference,
    /// Open or close the inspector of the page in front. Only the menu bar asks
    /// for it, never a document.
    #[cfg(any(target_os = "macos", test))]
    #[serde(skip_deserializing)]
    Inspect,
    #[cfg(target_os = "macos")]
    BrowserStatus,
    #[cfg(target_os = "macos")]
    SetDefaultBrowser,
    #[cfg(target_os = "macos")]
    BrowserSettings,
    Blocking(bool),
    PauseSite(TabId, String, bool),
    Preferences(Preferences),
    /// Preferences picked by hand, and which pick of that window it is.
    Choose(Preferences, u32),
    Replay,
    Glass(bool),
    /// The color of the paper, for the outermost pixel of the window.
    Edge(u32),
    ContainerMenu(Menu),
    /// The pointer is on something that opens a menu over the pages.
    Warm,
    CreateContainer,
    MoveTab(TabId, u64),
    EditContainer(u64, String, String),
    DeleteContainer(u64),
    /// History, cookies, site data and cache of one container.
    ClearData(u64),
    Move,
    Resize(String),
    Minimize,
    Maximize,
    CloseWindow,
    Quit,
    Motion(bool),
    /// The light at a minute of the local day, in one of the places.
    Daylight(f32, Scene),
    /// One picture of a landscape, by name.
    Sky(String),
    Backdrop(Backdrop),
    Restore,
    Peek(u32),
    /// Where the command view is opaque enough to need glass under it.
    Slab([f64; 6]),
    Font(Font),
    Media(TabId, Media),
    /// A newer floe: get it, restart into it, or put its prompt away.
    Update(update::Action),
}

impl Command {
    /// Whether the chrome may ask for this while the tour covers the window.
    fn in_setup(&self) -> bool {
        #[cfg(target_os = "macos")]
        if matches!(self, Self::FromSafari(_)) {
            return true;
        }
        matches!(
            self,
            Self::Layout(_)
                | Self::DetectBrowsers
                | Self::Import(_, import::Source::Browser { .. })
                | Self::Init
                | Self::DarkMode(_)
                | Self::Address
                | Self::Go(_)
                | Self::Preferences(_)
                | Self::Choose(..)
                | Self::SeedContainers(_)
                | Self::Glass(_)
                | Self::Edge(_)
                | Self::Font(_)
                | Self::Move
                | Self::Resize(_)
                | Self::Minimize
                | Self::Maximize
                | Self::CloseWindow
        )
    }
}

/// A picture of one's own as the background. Pages never send these.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum Backdrop {
    Load,
    /// In base64, already made smaller.
    Save(String),
    Remove,
}
// A picture does not belong in a log.
impl std::fmt::Debug for Backdrop {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Backdrop request")
    }
}

/// The buttons of the mini player.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Media {
    Toggle,
    Next,
    Mute,
}

/// Asks the page in `observe.js`, and answers whether something there did it.
fn ask(action: &str) -> String {
    format!("!dispatchEvent(new CustomEvent('floe:media',{{cancelable:true,detail:'{action}'}}))")
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
enum FileAction {
    Cancel,
    Open,
    Show,
}

fn shortcut(c: char) -> Option<Command> {
    Some(match c.to_ascii_uppercase() {
        ',' => Command::Settings,
        'K' => Command::Palette,
        'J' => Command::Downloads,
        '=' | '+' => Command::Zoom(1),
        '-' => Command::Zoom(-1),
        '0' => Command::Zoom(0),
        '[' => Command::Back,
        ']' => Command::Forward,
        'L' => Command::Address,
        'T' => Command::New,
        'W' => Command::CloseActive,
        'R' => Command::Reload,
        'S' => Command::Sidebar,
        'D' => Command::Split,
        'Q' => Command::Quit,
        _ => return None,
    })
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Observation {
    Focus,
    Location,
    /// The page asked for a passkey, which this build may not be able to use.
    #[cfg(target_os = "macos")]
    Passkey,
    /// Whether this document can still answer its opener.
    Interactive(bool),
    /// The page has drawn itself for the first time.
    #[cfg_attr(windows, allow(dead_code))]
    Painted,
    /// It has come in completely, and nothing under it is seen any more.
    Settled,
    Dirty,
    Playing(bool),
    Scroll(u32),
}

/// How far the offer to sign in with Safari has come on a page.
#[cfg(target_os = "macos")]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
enum Passkey {
    #[default]
    None,
    Offered,
    /// Put away by hand. The page cannot bring it back.
    Dismissed,
    /// Safari has the page. The offer is now to bring the sign-in back.
    Sent,
    /// Safari got the front page, because the address held something private.
    SentHome,
    Failed,
}

impl std::fmt::Debug for Event {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Event(redacted)")
    }
}

enum Event {
    #[cfg(target_os = "macos")]
    BrowserChanged(bool),
    /// What became of handing this tab's page to Safari.
    #[cfg(target_os = "macos")]
    Safari(TabId, u64, Passkey),
    /// A window that the page of this tab opened wants a passkey.
    #[cfg(target_os = "macos")]
    PasskeyBehind(TabId),
    /// The page wants one again, after somebody pressed something in it.
    #[cfg(target_os = "macos")]
    PasskeyAgain(TabId),
    /// What was done with the offer over the page of this tab.
    #[cfg(target_os = "macos")]
    Offer(TabId, offer::Choice),
    /// How far the way back from Safari with this number has come.
    #[cfg(target_os = "macos")]
    Trip(u64, trip::Step),
    /// How far the import with this number has come.
    #[cfg(target_os = "macos")]
    FromSafari(u64, safari::Step),
    /// Where the offer over this page may hang.
    #[cfg(target_os = "macos")]
    Anchor(TabId, offer::Hint),
    Browsers(Vec<import::Profile>),
    Login(TabId, Box<passwords::Form>),
    Locker(locker::News),
    Verified(uuid::Uuid, bool),
    Imported(u64, import::Report),
    /// The matches, and the address of each.
    Suggestions(search::Request, String, Vec<String>),
    History(search::Request, String, Vec<String>),
    SaveFailed,
    /// A later launch of floe, with or without a link.
    Link(Option<Url>),
    /// The engine has erased the data of this container, or could not.
    Cleared(u64, bool),
    Canvas(canvas::Reply),
    /// A download began, or it ended.
    Download(downloads::Origin, bool),
    #[cfg(target_os = "macos")]
    Swipe(f64, f64, i8),
    /// The pointer reached the left edge, or left the sidebar behind.
    #[cfg(target_os = "macos")]
    Rim(bool),
    #[cfg(target_os = "macos")]
    SwipeAllowed(u64, TabId, i8),
    Command(Command),
    Blocked,
    ShieldChanged(bool),
    Ready(TabId, bool),
    Page(TabId, Observation),
    Title(TabId, String),
    Loaded(TabId, bool),
    /// WebView2 begins to load, some time after it was asked to.
    #[cfg(windows)]
    Begun(TabId),
    /// A page is no longer on its way anywhere, whether or not it got there.
    /// Names the site that could not be reached, and tells whether the way it
    /// failed means that there is no https.
    Stopped(TabId, Option<String>, bool),
    /// A page wants to go to a site that has not been asked for https yet, in
    /// its own tab or in a new one.
    Plain(TabId, Url, bool),
    /// The site that was asked for an icon, and a PNG of it if it has one.
    Icon(TabId, String, Option<Vec<u8>>),
    #[cfg(windows)]
    Sample(TabId, u32, String),
    /// What the prompt or menu with this token covers, one view at a time.
    #[cfg(windows)]
    Behind(locker::Behind, String),
    #[cfg(target_os = "macos")]
    DeleteFailed,
    /// The engine hears this tab, or no longer does.
    Sound(TabId, bool),
    /// Whether the page did what the mini player asked.
    Did(TabId, &'static str, bool),
    Popup(u32, popup::News),
    /// Pages wait for windows they asked for.
    #[cfg(windows)]
    Asked,
    /// WebKit has made the page of a new tab for another page.
    #[cfg(target_os = "macos")]
    Opened(TabId),
    /// A page asks something, or it was answered.
    #[cfg(target_os = "macos")]
    Dialog,
    /// The page called `window.close()`.
    Shut(TabId),
    /// How far looking for an update, or bringing one, has come.
    Update(update::News),
}

#[derive(Debug, Default, Copy, Clone, Deserialize)]
struct Bounds {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
    #[serde(default)]
    clip: [u32; 4],
    /// Corner radius of a tile on macOS. Windows cuts its own.
    #[serde(default)]
    #[cfg_attr(windows, allow(dead_code))]
    round: f64,
}
impl Bounds {
    fn rect(self) -> Rect {
        Rect {
            position: LogicalPosition::new(self.x, self.y).into(),
            size: LogicalSize::new(self.width.max(1), self.height.max(1)).into(),
        }
    }
}

/// What a menu over the pages is about.
#[derive(Debug, Copy, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum About {
    Pane(TabId),
    Tab(TabId),
    Folder(FolderId),
    List,
    Update,
}

/// A menu that opens over the pages and the rectangle it grows out of: the
/// container label or downloads button in the top bar, or whatever `about` names.
#[derive(Debug, Copy, Clone, Deserialize, Serialize)]
struct Menu {
    x: i32,
    #[serde(default)]
    y: i32,
    width: u32,
    #[serde(default)]
    height: u32,
    /// Opens on the form for a new container.
    #[serde(default)]
    create: bool,
    #[serde(default)]
    about: Option<About>,
    #[serde(default)]
    downloads: bool,
}

/// Where the chrome wants one page. A page that is absent is hidden.
#[derive(Debug, Copy, Clone, Deserialize)]
struct Placement {
    id: TabId,
    #[serde(flatten)]
    bounds: Bounds,
    /// The size the page will have once a running change has landed, and how
    /// much of its old layout is still seen. Given only while something moves,
    /// and only on macOS.
    #[serde(default)]
    goal: Option<[f64; 3]>,
    /// The width and height of the window this was worked out for. Then how far
    /// the left, top, right and bottom edge of the page go along when the window's
    /// right and bottom edge move: 0 stays where it is, 1 goes all the way.
    #[serde(default)]
    span: Option<[f64; 6]>,
}

impl Placement {
    /// The same place in a window of another size. The chrome says the exact
    /// one a moment later, once it has laid itself out again.
    fn follow(mut self, width: f64, height: f64) -> Self {
        let Some([w, h, left, top, right, bottom]) = self.span else {
            return self;
        };
        let (dx, dy) = (width - w, height - h);
        // A window on a screen with a scale like 125% has no whole size, and the
        // chrome rounds it. Then its own numbers are the right ones.
        if dx.abs() < 2. && dy.abs() < 2. {
            return self;
        }
        let b = &mut self.bounds;
        let edge = |at: i32, by: f64| (f64::from(at) + by).round() as i32;
        let x = edge(b.x, dx * left);
        let y = edge(b.y, dy * top);
        let far = edge(b.x.saturating_add_unsigned(b.width), dx * right);
        let low = edge(b.y.saturating_add_unsigned(b.height), dy * bottom);
        let width = far.saturating_sub(x).max(1) as u32;
        // One that is folded up completely stays that way.
        if b.clip[0] >= b.width {
            b.clip[0] = width;
        }
        (b.x, b.y, b.width) = (x, y, width);
        b.height = low.saturating_sub(y).max(1) as u32;
        if let Some([w, h, _]) = &mut self.goal {
            *w = (*w + dx * (right - left)).max(1.);
            *h = (*h + dy * (bottom - top)).max(1.);
        }
        self
    }
}

#[derive(Clone, Copy, Default)]
struct Snapshot {
    scroll: u32,
}

struct Page {
    zoom: i8,
    /// Empty where the engine cannot say what is heard.
    ears: Option<platform::Ears>,
    /// When its tab was closed.
    closed: Option<Instant>,
    frame: platform::Frame,
    /// The tab whose page opened this one and may still talk to it.
    opener: Option<TabId>,
    /// A link can be script-closable even after losing window.opener.
    detached: bool,
    #[cfg(target_os = "macos")]
    _host: objc2::rc::Retained<popup::Host>,
    _downloads: downloads::Watch,
    /// It has shown a page. One that only started a download has not.
    committed: bool,
    #[cfg(windows)]
    last_sample: Option<Instant>,
    view: WebView,
    ready: bool,
    /// The address it was sent to before `Ready` came.
    sent: Option<String>,
    /// There is a document to show.
    drawn: bool,
    /// When the native view was first shown.
    revealed: Option<Instant>,
    /// It has replaced its skeleton.
    settled: bool,
    /// Another page opened this one without an address, to write into it or to
    /// send it somewhere later. What was written cannot be loaded again.
    blank: bool,
    loading: bool,
    /// It was sent somewhere and still shows what was there before. Its tab
    /// keeps the address of that until the next document takes its place.
    going: bool,
    /// Until this has begun, WebView2 only speaks of the load that it replaces.
    #[cfg(windows)]
    asked: bool,
    dirty: bool,
    playing: bool,
    #[cfg(target_os = "macos")]
    passkey: Passkey,
    /// Who asked for that, and whether the offer has been seen here.
    #[cfg(target_os = "macos")]
    wish: offer::Wish,
    #[cfg(target_os = "macos")]
    met: bool,
    scroll: u32,
    restore: Option<Snapshot>,
}

impl Page {
    fn new(
        view: WebView,
        ears: Option<platform::Ears>,
        downloads: downloads::Watch,
        #[cfg(target_os = "macos")] host: objc2::rc::Retained<popup::Host>,
    ) -> Result<Self> {
        Ok(Self {
            zoom: 10,
            ears,
            closed: None,
            frame: platform::Frame::new(&view)?,
            opener: None,
            detached: false,
            #[cfg(target_os = "macos")]
            _host: host,
            _downloads: downloads,
            #[cfg(windows)]
            last_sample: None,
            view,
            ready: false,
            sent: None,
            drawn: false,
            revealed: None,
            settled: false,
            blank: false,
            committed: false,
            loading: true,
            going: false,
            #[cfg(windows)]
            asked: false,
            dirty: false,
            playing: false,
            #[cfg(target_os = "macos")]
            passkey: Passkey::None,
            #[cfg(target_os = "macos")]
            wish: offer::Wish::default(),
            #[cfg(target_os = "macos")]
            met: false,
            scroll: 0,
            restore: None,
        })
    }

    /// There is something to see that came from a page.
    fn occupied(&self) -> bool {
        self.committed || self.drawn
    }

    /// Nothing is on its way to a page without an address. It is shown as it is.
    fn unaddressed(&mut self) {
        self.blank = true;
        self.drawn = true;
        self.loading = false;
    }

    /// The page takes over from its skeleton. A page out of sight waits until
    /// it is looked at, because it draws nothing before that. Returns whether
    /// it begins to come in now. A page `carried` by the opening window comes in
    /// with it and has no fade of its own.
    fn reveal(&mut self, visible: bool, carried: bool) -> Result<bool> {
        self.drawn = true;
        if !visible || self.settled {
            return Ok(false);
        }
        let first = self.revealed.is_none();
        trace("page revealed");
        let y = self.restore.map_or(0, |s| s.scroll);
        self.view
            .evaluate_script(&format!("({ARRIVE})({y},{carried})"))?;
        if first {
            self.frame.show(&self.view, true)?;
            self.revealed = Some(Instant::now());
        }
        Ok(first)
    }

    /// Nothing under the page is needed from now on.
    fn settle(&mut self) -> Result<bool> {
        if self.settled || self.revealed.is_none() {
            return Ok(false);
        }
        self.settled = true;
        self.frame.unveil(&self.view)?;
        Ok(true)
    }
}

/// What every page in a tab may do, and what it reports to the shell.
fn page<'a>(builder: WebViewBuilder<'a>, id: TabId, route: &Proxy) -> WebViewBuilder<'a> {
    let forms = passwords::Host::new();
    let (title, load, page) = (route.clone(), route.clone(), route.clone());
    let plain = route.plain.clone();
    #[cfg(target_os = "macos")]
    let builder = platform::watch_passkeys(builder);
    builder
        .with_visible(false)
        .with_focused(false)
        .with_navigation_handler(move |url| {
            url == BLANK || Url::parse(&url).is_ok_and(|u| plain.may(id, &u))
        })
        .with_document_title_changed_handler(move |s| {
            let _ = title.send_event(Event::Title(id, s.chars().take(180).collect()));
        })
        .with_on_page_load_handler(move |phase, url| {
            // An empty document may be written into before the shell hears of it.
            if Url::parse(&url).is_ok_and(|u| address::viewable(&u)) {
                let _ =
                    load.send_event(Event::Loaded(id, matches!(phase, PageLoadEvent::Finished)));
            }
        })
        .with_initialization_script(include_str!("observe.js"))
        .with_initialization_script(
            forms
                .as_ref()
                .map(passwords::Host::script)
                .unwrap_or_default(),
        )
        .with_ipc_handler(move |mut request| {
            use zeroize::Zeroize;
            let body = request.body();
            if body.len() <= 80 {
                if let Ok(event) = serde_json::from_str::<Observation>(body) {
                    let _ = page.send_event(Event::Page(id, event));
                }
            } else if let Some(form) = forms
                .as_ref()
                .and_then(|host| host.receive(&request.uri().to_string(), body))
            {
                let _ = page.send_event(Event::Login(id, Box::new(form)));
            }
            request.body_mut().zeroize();
        })
}

/// Tell the chrome that a page is coming in, so its skeleton stays as it is.
fn arriving(chrome: &WebView, id: TabId) -> Result<()> {
    Ok(chrome.evaluate_script(&format!("window.arriving({id})"))?)
}

impl Drop for Page {
    /// The view belongs to the engine as well, which may hold on to it. Leave it
    /// with nothing to play.
    fn drop(&mut self) {
        platform::silence(&self.view);
        let _ = self.view.load_url(BLANK);
    }
}

/// The command view and the top container menu share one child webview. It is
/// allocated on first use and kept briefly for repeated commands.
struct Palette {
    view: WebView,
    ready: bool,
    shown: bool,
    hidden_since: Option<Instant>,
}

struct Shell {
    vault: passwords::Vault,
    locker: locker::Locker,
    importer: import::Importer,
    canvas: Option<std::sync::mpsc::Sender<canvas::Request>>,
    // Dropped first: these windows are attached to the main one.
    popups: Rc<popup::Popups>,
    desk: Rc<downloads::Desk>,
    updates: Rc<update::Updates>,
    polled: Instant,
    settings_source: Option<TabId>,
    /// Pages of closed tabs that still have a download running.
    parked: HashMap<TabId, Page>,
    transition: Option<Transition>,
    peek: u32,
    motion: Option<bool>,
    closed: Option<(u64, floe::model::Tab, usize)>,
    /// The folder deleted last, and its container, for as long as Undo can be asked for.
    unfoldered: Option<(u64, floe::model::RemovedFolder)>,
    palette: Option<Palette>,
    pages: HashMap<TabId, Page>,
    /// Tabs whose page is about to be made. The chrome hears of them first.
    coming: Vec<TabId>,
    snapshots: HashMap<TabId, Snapshot>,
    #[cfg(windows)]
    visit_cleanup: platform::VisitCleanup,
    chrome: Rc<WebView>,
    window: Window,
    proxy: Proxy,
    model: Browser,
    search: search::Worker,
    idle: Idle,
    sound: Sound,
    icons: icons::Icons,
    placed: Vec<Placement>,
    /// What the chrome asked for last. `placed` is the same for the window as it
    /// is now.
    asked: Vec<Placement>,
    setup: bool,
    prefs: Preferences,
    backdrop_stamp: Option<u64>,
    chosen: u32,
    menu: Option<Menu>,
    #[cfg(target_os = "macos")]
    offer: Option<offer::Offer>,
    #[cfg(target_os = "macos")]
    trip: Option<trip::Trip>,
    /// Where the last sign-in from Safari went.
    #[cfg(target_os = "macos")]
    brought: Option<trip::Brought>,
    /// The import of everything that Safari is signed in to.
    #[cfg(target_os = "macos")]
    safari: safari::Import,
    /// The paper of floe is a dark one.
    #[cfg(target_os = "macos")]
    dark: bool,
    material: Option<platform::Material>,
    startup_url: Option<String>,
    /// The chrome has loaded and asked for its state.
    heard: bool,
    clearing: Option<Clearing>,
    /// This window is closing, so a later launch must open its own.
    leaving: Arc<AtomicBool>,
    /// Nobody can see the window, so nothing in it is drawn.
    #[cfg(windows)]
    minimized: bool,
}

/// While the data of a container is erased, none of its pages may run.
struct Clearing {
    workspace: u64,
    since: Instant,
    /// What floe itself keeps is gone.
    clean: bool,
    /// The engine needs a view of the profile that it erases.
    _view: Option<WebView>,
}

/// An explicit launch address gets its own tab unless New Tab is already
/// selected. Leave restored tabs, their splits and the active profile intact.
fn startup_tab(model: &mut Browser) -> TabId {
    let active = model.current().active;
    if model.tab(active).is_some_and(|tab| tab.url == BLANK) {
        active
    } else {
        model.new_tab(BLANK.into())
    }
}

impl Shell {
    // History changes need not load a document. Read the native view on
    // selection too, including engines without the Navigation API.
    #[cfg(target_os = "macos")]
    fn passkey(&mut self, id: TabId, now: Passkey) -> Result<()> {
        if let Some(page) = self.pages.get_mut(&id).filter(|p| p.passkey != now) {
            page.passkey = now;
            self.render_page(id)?;
        }
        Ok(())
    }

    /// Only a press on floe's own offer gets here, and only for the tab in front.
    /// Safari gets an address and nothing else: no cookies, no request, no form.
    #[cfg(target_os = "macos")]
    fn open_in_safari(&mut self, id: TabId) -> Result<()> {
        if self.model.current().active != id {
            return Ok(());
        }
        let shown = self.pages.get(&id).and_then(|p| platform::shown(&p.view));
        let shown = shown.and_then(|url| Url::parse(&url).ok());
        let target = shown.as_ref().and_then(address::handoff);
        let (Some(shown), Some(target)) = (shown, target) else {
            return self.passkey(id, Passkey::Failed);
        };
        let sent = if shown == target {
            Passkey::Sent
        } else {
            Passkey::SentHome
        };
        self.set_out(trip::Trip::new(id, &shown, target.clone(), sent))?;
        self.hand_over(id, &target, sent)
    }

    fn refresh_url(&mut self, id: TabId) -> bool {
        let (Some(page), Some(tab)) = (self.pages.get(&id), self.model.tab_mut(id)) else {
            return false;
        };
        if !page.committed || page.loading {
            return false;
        }
        let Some(url) = platform::shown(&page.view) else {
            return false;
        };
        if url == tab.url || !Url::parse(&url).is_ok_and(|u| address::viewable(&u)) {
            return false;
        }
        tab.url = url;
        true
    }

    /// A page can change its address without a word. What gets pinned now keeps
    /// the one that is shown.
    fn refresh_urls(&mut self) {
        for id in self.pages.keys().copied().collect::<Vec<_>>() {
            self.refresh_url(id);
        }
    }

    fn visible(&self) -> &[TabId] {
        self.model.panes()
    }

    /// With an `opener`, the page joins the environment of that tab and WebView2
    /// loads it, so that both can talk to each other.
    fn create(&self, id: TabId, bounds: Bounds, opener: Option<TabId>) -> Result<Page> {
        let route = self.proxy.for_window(self.window.id());
        let profile = self.model.current().profile;
        if profile.is_some() && !platform::containers(&self.chrome) {
            return Err("Isolated profiles unavailable".into());
        }
        #[cfg(windows)]
        let mut context;
        #[cfg(windows)]
        let builder = {
            use wry::{WebViewBuilderExtWindows, WebViewExtWindows};
            // Evergreen supplies a matching desktop Chrome token and Chromium
            // UA-CH metadata. Setting CoreWebView2Settings.UserAgent can clear
            // Sec-CH-UA and navigator.userAgentData, including in containers.
            if let Some(tab) = opener.and_then(|id| self.pages.get(&id)) {
                let builder = WebViewBuilder::new().with_environment(tab.view.environment());
                match profile {
                    Some(key) => builder.with_profile_name(platform::profile_name(key)),
                    None => builder,
                }
            } else if let Some(key) = profile {
                context = platform::container_context(key)?;
                platform::browser(&mut context).with_profile_name(platform::profile_name(key))
            } else {
                WebViewBuilder::new().with_environment(self.chrome.environment())
            }
        };
        #[cfg(target_os = "macos")]
        let builder = {
            use wry::WebViewBuilderExtDarwin;
            let builder = WebViewBuilder::new()
                .with_user_agent(platform::desktop())
                // Only then does wry turn a response into a download. Desk decides.
                .with_download_started_handler(|_, _| false);
            platform::ask_for_passkeys();
            match profile {
                Some(key) => builder.with_data_store_identifier(key),
                None => builder,
            }
        };
        // The skeleton shows through until the page has come in.
        #[cfg(windows)]
        let builder = builder.with_transparent(true);
        let builder = page(builder.with_bounds(bounds.rect()), id, &route);
        let view = builder.build_as_child(&self.window)?;
        platform::verify_store(&view, profile)?;
        #[cfg(target_os = "macos")]
        offer::watch(&view, route.clone(), id)?;
        #[cfg(target_os = "macos")]
        icon_links::watch(&view, route.clone(), id)?;
        let from = downloads::Origin {
            tab: id,
            popup: None,
        };
        #[cfg(target_os = "macos")]
        let host = popup::Host::attach(
            &view,
            Rc::downgrade(&self.popups),
            route.clone(),
            id,
            profile,
            None,
        )?;
        #[cfg(windows)]
        popup::listen(&view, &self.popups, route.clone(), id, move || {
            Event::Shut(id)
        })?;
        let ears = platform::Ears::new(&view, route.clone(), id);
        #[allow(clippy::let_unit_value)]
        let watch = downloads::listen(&view, &self.desk, route.clone(), from)?;
        platform::install(&view, route, id)?;
        let mut page = Page::new(
            view,
            ears,
            watch,
            #[cfg(target_os = "macos")]
            host,
        )?;
        page.opener = opener;
        page.restore = self.snapshots.get(&id).copied();
        Ok(page)
    }

    /// Send the address floe was started with to its page while the chrome still
    /// loads. Only a successful `Ready` after shield installation navigates.
    /// Setup and launches without an address wait for `Init`.
    fn launch(&mut self) -> Result<()> {
        if self.setup {
            return Ok(());
        }
        let Some((url, None)) = self
            .startup_url
            .as_deref()
            .and_then(|text| address::resolve_input(text, self.prefs.search))
            .filter(|(url, _)| address::permitted(url))
        else {
            return Ok(());
        };
        let meant = self.startup_url.take();
        let id = startup_tab(&mut self.model);
        let meant = meant.as_deref().and_then(address::unsecured);
        let url = self.proxy.plain.aim(id, meant.unwrap_or(url));
        if let Some(tab) = self.model.tab_mut(id) {
            tab.title = url.host_str().unwrap_or_default().into();
            tab.url = url.as_str().into();
        }
        #[cfg_attr(windows, allow(unused_mut))]
        let mut page = self.create(id, self.likely(), None)?;
        #[cfg(target_os = "macos")]
        if platform::send_first(&page.view, &self.proxy, id, url.as_str()) {
            page.sent = Some(url.into());
        }
        self.pages.insert(id, page);
        self.persist();
        trace("page view created");
        Ok(())
    }

    /// WebView2 cannot tell that its window was minimized. Until it is told, a
    /// page keeps drawing for nobody. Sound goes on, as it does in a hidden tab.
    #[cfg(windows)]
    fn minimize(&mut self, minimized: bool) {
        if self.minimized == minimized || self.motion.is_none() {
            return;
        }
        self.minimized = minimized;
        platform::draw(&self.chrome, !minimized);
        for page in self.placed.iter().filter_map(|p| self.pages.get(&p.id)) {
            if page.revealed.is_some() {
                platform::draw(&page.view, !minimized);
            }
        }
    }

    /// Where the chrome will most likely put a single page, so that it is not
    /// laid out twice. The chrome has the last word before anybody sees it.
    fn likely(&self) -> Bounds {
        let size = (self.window.inner_size()).to_logical::<u32>(self.window.scale_factor());
        // Match area() in layout.js. A single page on macOS has no inset.
        let gap = if cfg!(target_os = "macos") { 0 } else { 8 };
        let (x, y) = match self.prefs.tab_position {
            preferences::TabPosition::Top => (gap, 50 + 44),
            preferences::TabPosition::Side
                if self.prefs.sidebar_mode == preferences::SidebarMode::Push =>
            {
                (256, gap)
            }
            preferences::TabPosition::Side => (gap, gap),
        };
        Bounds {
            x,
            y,
            width: size.width.saturating_sub((x + gap) as u32),
            height: size.height.saturating_sub((y + gap) as u32),
            ..Default::default()
        }
    }

    /// The window itself is not all there yet. On macOS the host fades a page in
    /// natively, which costs no frames.
    fn opening(&self) -> bool {
        cfg!(windows)
            && match &self.transition {
                Some(t) => !t.closing && t.start.elapsed() < petals::FADE,
                None => self.motion.is_none(),
            }
    }

    fn on_screen(&self, id: TabId) -> bool {
        self.placed.iter().any(|p| p.id == id)
    }

    /// Rectangles and visibility change together, so a swap never shows a
    /// gap and a new page never flashes at an old size. The chrome keeps a
    /// closing page in the list until it has glided away.
    fn layout(&mut self, asked: Vec<Placement>) -> Result<()> {
        // The window may have another size by now.
        let next = self.followed(&asked);
        self.asked = asked;
        let scale = self.window.scale_factor();
        let carried = self.opening();
        for Placement {
            id, bounds, goal, ..
        } in &next
        {
            let seen = self.on_screen(*id);
            if let Some(page) = self.pages.get_mut(id) {
                page.frame.place(&page.view, *bounds, scale, *goal)?;
                if seen {
                    continue;
                }
                if page.revealed.is_some() {
                    page.frame.show(&page.view, true)?;
                } else if page.drawn && page.reveal(true, carried)? {
                    arriving(&self.chrome, *id)?;
                }
            }
        }
        let last = std::mem::replace(&mut self.placed, next);
        for Placement { id, .. } in last {
            if self.on_screen(id) {
                continue;
            }
            if let Some(page) = self.pages.get(&id) {
                #[cfg(target_os = "macos")]
                if self.motion != Some(true) && self.elsewhere(id) {
                    // Another container takes the window. Its page is already
                    // there, and this one fades out over it.
                    let next = (self.placed.iter()).find_map(|p| self.pages.get(&p.id));
                    page.frame.leave(&page.view, next.map(|p| &p.frame))?;
                    continue;
                }
                page.frame.show(&page.view, false)?;
            }
            // Hidden half way, it has nothing left to come in over.
            if let Some(page) = self.pages.get_mut(&id) {
                page.settle()?;
            }
            if self.model.tab(id).is_none() {
                self.drop_page(id)?;
            }
        }
        Ok(())
    }

    fn followed(&self, asked: &[Placement]) -> Vec<Placement> {
        let size = (self.window.inner_size()).to_logical::<f64>(self.window.scale_factor());
        (asked.iter())
            .map(|p| p.follow(size.width, size.height))
            .collect()
    }

    /// The window has another size. Its pages go along in the same step, and not
    /// only after the chrome has seen it, laid itself out and sent for them.
    fn resized(&mut self) -> Result<()> {
        self.chrome.set_bounds(window_bounds(&self.window))?;
        // A minimized window has no size, and comes back with the one it had.
        if !self.window.is_minimized() {
            self.placed = self.followed(&self.asked);
            let scale = self.window.scale_factor();
            for Placement {
                id, bounds, goal, ..
            } in &self.placed
            {
                if let Some(page) = self.pages.get(id) {
                    page.frame.place(&page.view, *bounds, scale, *goal)?;
                }
            }
        }
        let script = format!("window.maximized?.({})", self.window.is_maximized());
        Ok(self.chrome.evaluate_script(&script)?)
    }

    /// Closing a pin takes it home. It keeps its identity but drops even a playing
    /// or dirty page. Only a durable URL may be used on the next visit.
    fn unload_pin(&mut self, id: TabId) -> Result<()> {
        if let Some(pin) = self.model.tab_mut(id) {
            session::retire(pin);
            if self.icons.go_home(id) {
                self.save_icons(false);
            }
            self.drop_page(id)?;
            self.snapshots.remove(&id);
            self.popups.retain(|opener| opener != id);
        }
        Ok(())
    }

    /// The page of this tab goes away before it was known whether its site has
    /// https. The tab keeps the address that was meant, for the next page.
    fn let_go(&mut self, id: TabId) {
        if let Some((https, http)) = self.proxy.plain.forget(id) {
            if let Some(tab) = (self.model.tab_mut(id)).filter(|tab| tab.url == https.as_str()) {
                tab.url = http.into();
            }
        }
    }

    /// Let go of a page. One that still downloads stays, out of sight and empty.
    fn drop_page(&mut self, id: TabId) -> Result<()> {
        self.vault.forget(id);
        self.locker.forget(id);
        self.let_go(id);
        let page = self.pages.remove(&id);
        #[cfg(target_os = "macos")]
        self.end_trip(id)?;
        let Some(page) = page else {
            return Ok(());
        };
        #[cfg(target_os = "macos")]
        self.popups.dialogs.forget(downloads::Origin {
            tab: id,
            popup: None,
        });
        if self.desk.holds(id) {
            platform::silence(&page.view);
            page.frame.show(&page.view, false)?;
            page.view.load_url(BLANK)?;
            self.parked.insert(id, page);
        }
        Ok(())
    }

    fn download(&mut self, from: downloads::Origin, began: bool) -> Result<()> {
        self.desk.sweep();
        let tab = from.tab;
        if let Some(id) = from.popup {
            if began && self.popups.unused(id) {
                self.popups.close(id);
            }
        } else if began && self.pages.get(&tab).is_some_and(|p| !p.committed) {
            // The address was a file, so this tab has nothing to show.
            let opener = self.pages[&tab].opener;
            self.drop_page(tab)?;
            let active = self.model.current().active == tab;
            if let Some(opener) = opener {
                self.model.close(tab);
                if active && self.model.tab(opener).is_some() {
                    self.model.select(opener);
                }
            } else if let Some(t) = self.model.tab_mut(tab) {
                t.url = BLANK.into();
                t.title = "New tab".into();
            }
            self.sync()?;
        }
        self.unpark();
        self.show_downloads()
    }

    fn unpark(&mut self) {
        let desk = &self.desk;
        self.parked.retain(|id, _| desk.holds(*id));
        self.popups.unpark();
    }

    fn show_downloads(&self) -> Result<()> {
        let script = format!("window.receiveDownloads({})", self.desk.state());
        self.chrome.evaluate_script(&script)?;
        if let Some(palette) = self.palette.as_ref().filter(|p| p.ready) {
            palette.view.evaluate_script(&script)?;
        }
        Ok(())
    }

    /// An open tab that belongs to another container.
    #[cfg(target_os = "macos")]
    fn elsewhere(&self, id: TabId) -> bool {
        self.model.tab(id).is_some() && self.model.current().tabs.iter().all(|t| t.id != id)
    }

    /// Whether only the import from Safari was there, and nothing else of the tour.
    fn leave_setup(&mut self) -> bool {
        self.setup = false;
        #[cfg(target_os = "macos")]
        {
            let alone = self.import_alone();
            self.leave_import();
            alone
        }
        #[cfg(not(target_os = "macos"))]
        false
    }

    /// A new tab on its way to `url`.
    fn tab_for(&mut self, url: Url) {
        let id = self.model.fresh_tab_id();
        let first = self.proxy.plain.aim(id, url);
        self.model.open_tab(id, first.into());
    }

    /// A page goes to a site that floe has not asked for https yet. The engine
    /// has refused that, and the shell goes there instead: over https first.
    fn upgrade(&mut self, id: TabId, url: Url, fresh: bool) -> Result<()> {
        if fresh {
            let here = self.model.current().tabs.iter().any(|t| t.id == id);
            if !here {
                return Ok(());
            }
            self.tab_for(url);
            return self.sync();
        }
        let plain = self.proxy.plain.clone();
        let Some(page) = self.pages.get_mut(&id).filter(|p| p.ready) else {
            return Ok(());
        };
        let from = platform::shown(&page.view).and_then(|from| Url::parse(&from).ok());
        let url = plain.turn(id, url, from.as_ref(), Instant::now());
        page.restore = None;
        page.going = page.occupied();
        #[cfg(windows)]
        {
            page.asked = true;
        }
        page.view.load_url(url.as_str())?;
        plain.depart(id, Instant::now());
        self.render_page(id)
    }

    /// The site has no https. Load exactly the http address that was meant.
    fn fall_back(&mut self, id: TabId) -> Result<bool> {
        let Some(url) = self.proxy.plain.fall(id) else {
            return Ok(false);
        };
        let Some(page) = self.pages.get_mut(&id) else {
            return Ok(true);
        };
        trace("no https");
        if !page.going {
            if let Some(tab) = self.model.tab_mut(id) {
                tab.url = url.as_str().into();
            }
        }
        #[cfg(windows)]
        {
            page.asked = true;
        }
        page.view.load_url(url.as_str())?;
        Ok(true)
    }

    /// Sites that never answer over https. Tells when to look again.
    fn hurry(&mut self, now: Instant) -> Option<Instant> {
        loop {
            let plain = self.proxy.plain.clone();
            // The page of a closed tab is still there while it glides away.
            let (id, until) =
                plain.next(|id| self.pages.contains_key(&id) && self.model.tab(id).is_some())?;
            if until > now {
                return Some(until);
            }
            if self.fall_back(id).is_err() {
                eprintln!("floe: http address was not loaded");
            }
        }
    }

    /// An address from another application, from a click on a link in one or
    /// from a second launch. Without one the window only comes forward.
    fn open(&mut self, url: Option<Url>) -> Result<()> {
        if let Some(url) = url {
            if !address::viewable(&url) {
                return Ok(());
            }
            // Nobody clicks a link to see a tour. It was not had by that, so it
            // is there again the next time floe starts.
            if self.setup {
                self.leave_setup();
            }
            // A link that started floe goes ahead of the interface, like one on
            // the command line.
            if !self.heard && self.pages.is_empty() {
                self.startup_url = Some(url.into());
                return self.launch();
            }
            self.tab_for(url);
        }
        // Init syncs links delivered by application:openURLs: during launch.
        // Motion and Init can arrive in either order.
        if self.heard {
            self.sync()?;
        }
        if self.motion.is_some() {
            self.window.set_minimized(false);
            self.window.set_focus();
        }
        Ok(())
    }

    /// Forget what was done in a container. Its tabs, pins, saved passwords and
    /// files stay. Its pages go first, or they would write it all back.
    fn clear_data(&mut self, id: u64) -> Result<()> {
        let Some(ws) = self.model.workspaces.iter().find(|w| w.id == id) else {
            return Ok(());
        };
        if self.clearing.is_some() || (ws.profile.is_some() && !platform::containers(&self.chrome))
        {
            return Err("Browsing data cannot be cleared now".into());
        }
        let (profile, tabs) = (ws.profile, ws.tabs.iter().map(|t| t.id).collect::<Vec<_>>());
        let imported = self.forget_imports(id, profile);
        if imported.is_err() {
            eprintln!("floe: imported history was not cleared");
        }
        self.closed.take_if(|(ws, _, _)| *ws == id);
        self.unfoldered.take_if(|(ws, _)| *ws == id);
        self.popups.retain(|tab| !tabs.contains(&tab));
        for tab in tabs {
            self.drop_page(tab)?;
            self.snapshots.remove(&tab);
        }
        let clean =
            self.search.forget(profile) & self.icons.forget(profile).is_ok() && imported.is_ok();
        let (sender, window) = (self.proxy.sender.clone(), self.window.id());
        let view = platform::clear_store(&self.window, &self.chrome, profile, move |done| {
            let _ = sender.send_event((window, Event::Cleared(id, done)));
        });
        let failed = view.is_err();
        self.clearing = Some(Clearing {
            workspace: id,
            since: Instant::now(),
            clean,
            _view: view.unwrap_or_default(),
        });
        if failed {
            return self.cleared(id, false);
        }
        self.sync()
    }

    fn cleared(&mut self, id: u64, erased: bool) -> Result<()> {
        let Some(done) = self.clearing.take_if(|c| c.workspace == id) else {
            return Ok(());
        };
        let script = if erased && done.clean {
            "window.notice('Browsing data cleared.')"
        } else {
            "window.notice('Some browsing data could not be cleared. Try again.',8000)"
        };
        self.chrome.evaluate_script(script)?;
        self.sync()
    }

    /// Give each page that asked for a window a popup, or a tab beside it.
    #[cfg(windows)]
    fn answer(&mut self, target: &EventLoopWindowTarget<Message>) -> Result<()> {
        for ask in self.popups.asked() {
            let here = &self.model.current().tabs;
            if !here.iter().any(|t| t.id == ask.opener) || !self.pages.contains_key(&ask.opener) {
                continue;
            }
            if !ask.is_tab() {
                popup::open(self, &ask, target)?;
                continue;
            }
            let bounds = self.placed.first().map(|p| p.bounds).unwrap_or_default();
            let blank = ask.url.is_empty() || ask.url == BLANK;
            let id = (self.model).new_tab(if blank { BLANK.into() } else { ask.url.clone() });
            let made = self
                .create(id, bounds, Some(ask.opener))
                .and_then(|page| ask.answer(&page.view).map(|()| page));
            match made {
                Ok(mut page) => {
                    if blank {
                        page.unaddressed();
                    }
                    self.pages.insert(id, page);
                }
                Err(error) => {
                    self.model.close(id);
                    self.sync()?;
                    return Err(error);
                }
            }
            self.sync()?;
        }
        Ok(())
    }

    /// Give a page that WebKit has made for another one its tab.
    #[cfg(target_os = "macos")]
    fn opened(&mut self, id: TabId) -> Result<()> {
        self.popups.reserve(|| self.model.fresh_tab_id());
        let Some(made) = self.popups.opened(id) else {
            return Ok(());
        };
        if !(self.model.current().tabs.iter()).any(|t| t.id == made.opener) {
            return Ok(());
        }
        let blank = made.url.is_empty() || made.url == BLANK;
        let ears = platform::Ears::new(&made.view, self.proxy.clone(), id);
        let watch = downloads::listen(
            &made.view,
            &self.desk,
            self.proxy.clone(),
            downloads::Origin {
                tab: id,
                popup: None,
            },
        )?;
        let mut page = Page::new(made.view, ears, watch, made.host)?;
        page.opener = Some(made.opener);
        // The rules came with it, and WebKit loads it.
        page.ready = true;
        if blank {
            page.unaddressed();
        }
        (self.model).open_tab(id, if blank { BLANK.into() } else { made.url });
        self.pages.insert(id, page);
        self.sync()
    }

    fn popup(&mut self, id: u32, news: popup::News) -> Result<()> {
        match news {
            popup::News::Title(title) => self.popups.describe(id, title),
            popup::News::Page => {
                #[cfg(target_os = "macos")]
                if let Some(from) = self.popups.origin(id) {
                    self.popups.dialogs.renew(from);
                }
                self.popups.describe(id, String::new());
            }
            popup::News::Closed => {
                if let Some(tab) = self.popups.close(id) {
                    if let Some(page) = self.pages.get(&tab).filter(|_| self.on_screen(tab)) {
                        page.view.focus()?;
                    }
                }
            }
        }
        Ok(())
    }

    /// Ask what a page wants to know, once its tab or its window can be seen.
    #[cfg(target_os = "macos")]
    fn dialogs(&self) {
        use wry::WebViewExtMacOS;
        dialogs::next(&self.popups, &self.proxy, |from| match from.popup {
            Some(id) => self.popups.window(id),
            None if self.setup || !self.visible().contains(&from.tab) => None,
            None => self.chrome.webview().window(),
        });
    }

    fn sleep_hidden(&mut self) -> bool {
        let mut visible = self.visible().to_vec();
        visible.extend(self.placed.iter().map(|p| p.id));
        let mut awaited = self.popups.answering();
        for page in self.pages.values() {
            if !page.detached {
                if let Some(opener) = page.opener {
                    awaited.insert(opener);
                }
            }
        }
        let live: Vec<_> = self.pages.keys().copied().collect();
        let protected: Vec<_> = self
            .pages
            .iter()
            .filter(|(id, p)| {
                p.playing
                    || p.dirty
                    || p.blank
                    || !p.ready
                    || p.loading
                    || p.going
                    // Dropping either end loses the opener and any pending
                    // state in sessionStorage. Never replay a live callback.
                    || (!p.detached && p.opener.is_some_and(|parent| self.pages.contains_key(&parent)))
                    || self.model.tab(**id).is_some_and(|tab| {
                        tab.pinned || Url::parse(&tab.url).is_ok_and(|url| address::sensitive(&url))
                    })
                    || awaited.contains(*id)
                    || self.popups.asks(**id)
                    || self.sound.needs(**id)
                    || self.desk.holds(**id)
            })
            .map(|(&id, _)| id)
            .collect();
        let stale = self
            .idle
            .reconcile(Instant::now(), &live, &visible, &protected);
        for id in &stale {
            self.vault.forget(*id);
            self.locker.forget(*id);
            if let Some(page) = self.pages.remove(id) {
                self.snapshots.insert(
                    *id,
                    Snapshot {
                        scroll: page.scroll,
                    },
                );
                // Page drops here. The OS can reclaim its renderer.
            }
        }
        let (pages, model) = (&self.pages, &self.model);
        self.sound
            .retain(|id| pages.contains_key(&id) && model.tab(id).is_some());
        !stale.is_empty()
    }

    /// Drop closed pages that the chrome did not let go of in time. Returns when
    /// to look again.
    fn bury(&mut self, now: Instant) -> Option<Instant> {
        self.pages
            .retain(|_, p| p.closed.is_none_or(|at| now < at + GLIDE));
        self.pages
            .values()
            .filter_map(|p| Some(p.closed? + GLIDE))
            .min()
    }

    fn persist(&self) {
        self.search.update(&self.model, None);
    }

    fn sync(&mut self) -> Result<()> {
        self.expire_passwords(None);
        self.persist();
        let open: HashSet<TabId> = (self.model.workspaces.iter())
            .flat_map(|w| w.tabs.iter().map(|t| t.id))
            .collect();
        let placed = &self.placed;
        let gone: Vec<TabId> = (self.pages.keys().copied())
            .filter(|id| !open.contains(id) && !placed.iter().any(|p| p.id == *id))
            .collect();
        for id in gone {
            self.drop_page(id)?;
        }
        // The others still glide away, and nobody wants to hear them do it.
        for (id, page) in &mut self.pages {
            if page.closed.is_none() && !open.contains(id) {
                page.closed = Some(Instant::now());
                platform::silence(&page.view);
                self.proxy.plain.forget(*id);
            }
        }
        self.snapshots.retain(|id, _| open.contains(id));
        self.popups.retain(|id| open.contains(&id));
        self.icons.keep(|id| open.contains(&id));
        self.save_icons(false);
        self.sleep_hidden();
        if self.setup {
            return self.render();
        }
        #[cfg(target_os = "macos")]
        self.dialogs();
        let here = self.model.current().id;
        let cleared = (self.clearing.as_ref()).is_none_or(|c| c.workspace != here);
        self.coming = (self.model.panes().iter().copied())
            .filter(|id| cleared && !self.pages.contains_key(id))
            .filter(|id| (self.model.tab(*id)).is_some_and(|t| t.url != BLANK && t.url != SETTINGS))
            .collect();
        let mut made = Ok(());
        if !self.coming.is_empty() {
            // Making a page keeps this thread busy, but not the chrome. It draws the
            // tab that was chosen meanwhile. The page before is still on screen, so
            // no address is shown until the new one is there. Without this the tabs
            // only answer later, which is no reason not to make the page.
            let _ = self.render();
            let coming = std::mem::take(&mut self.coming);
            made = self.make(&coming);
        }
        // The chrome answers with the rectangles for this state.
        self.render()?;
        made
    }

    fn make(&mut self, coming: &[TabId]) -> Result<()> {
        for &id in coming {
            let bounds = self.placed.first().map(|p| p.bounds).unwrap_or_default();
            let page = self.create(id, bounds, None)?;
            self.pages.insert(id, page);
            self.snapshots.remove(&id);
        }
        Ok(())
    }

    /// The other containers, while tabs are on top and there are any.
    fn near(&self) -> impl Iterator<Item = &floe::model::Workspace> {
        let here = self.model.current().id;
        let swipes = self.prefs.tab_position == preferences::TabPosition::Top
            && platform::containers(&self.chrome);
        (self.model.workspaces.iter()).filter(move |w| swipes && w.id != here)
    }

    fn tab_state(&self, t: &floe::model::Tab) -> serde_json::Value {
        let page = self.pages.get(&t.id);
        let coming = self.coming.contains(&t.id);
        // The other pane of a split can be awake, and still come on screen only
        // after the one that is being made.
        let waits = coming || !self.coming.is_empty() && !self.on_screen(t.id);
        let web = t.url != BLANK && t.url != SETTINGS;
        // A page that was opened without an address is no start page.
        let url = match page {
            Some(p) if p.blank && t.url == BLANK => "about:blank#page",
            _ => &t.url,
        };
        #[cfg_attr(windows, allow(unused_mut))]
        let mut tab = json!({
            "id": t.id, "title": t.title, "url": url, "pinned": t.pinned,
            "folder": t.folder, "saved": t.saved,
            "icon": self.icons.key(t.id, &t.url, |id| self.tab_owner(id)),
            "loading": coming || page.is_some_and(|p| p.loading || p.going),
            "coming": waits,
            "going": waits || page.is_some_and(|p| p.going),
            "fresh": coming || page.is_some_and(|p| !p.settled),
            "asleep": page.is_none() && web && !coming
        });
        #[cfg(target_os = "macos")]
        {
            tab["passkey"] = json!(page.map(|p| p.passkey).unwrap_or_default());
        }
        tab
    }

    // The tab list is unchanged during a document load. Send only the
    // trusted view's metadata. Shared player and new icon data still take
    // the normal render path.
    fn render_page(&self, id: TabId) -> Result<()> {
        if !self.heard || self.setup || self.sound.now().is_some() {
            return self.render();
        }
        let ws = self.model.current();
        if let Some(tab) = ws.tabs.iter().find(|t| t.id == id) {
            let data = self.tab_state(tab);
            let shield = self.shield_state();
            self.chrome
                .evaluate_script(&format!("window.pageChanged({},{data},{shield})", ws.id))?;
        }
        Ok(())
    }

    fn state(&self) -> serde_json::Value {
        let ws = self.model.current();
        let supported = platform::containers(&self.chrome);
        let tabs = |ws: &floe::model::Workspace| {
            ws.tabs
                .iter()
                .map(|t| self.tab_state(t))
                .collect::<Vec<_>>()
        };
        let menu = self.menu.map(|menu| Menu {
            x: menu.x - self.menu_left(),
            ..menu
        });
        let splits = |ws: &floe::model::Workspace| -> Vec<Vec<TabId>> {
            ws.splits().iter().map(|s| s.panes.clone()).collect()
        };
        // A swipe in the top bar brings the next container's tabs in with it.
        let near = self
            .near()
            .map(|w| json!([w.id, w.active, tabs(w), w.folders(), splits(w)]));
        // It may play in a container that is not shown.
        let sound = self.sound.now().and_then(|now| {
            let tab = self.model.tab(now.id)?;
            Some(json!({
                "id": now.id, "playing": now.playing, "muted": now.muted,
                "title": tab.title, "url": tab.url,
                "icon": self.icons.key(now.id, &tab.url, |id| self.tab_owner(id)),
            }))
        });
        #[cfg_attr(windows, allow(unused_mut))]
        let mut state = json!({
            "shield": self.shield_state(),
            "sound": sound,
            "canRestore": self.closed.as_ref().is_some_and(|(id,_,_)| *id==ws.id),
            "removed": self.closed.as_ref().filter(|(id,t,_)| *id == ws.id && t.pinned).map(|(_,t,_)| t.id),
            "deletedFolder": self.unfoldered.as_ref().filter(|(id, _)| *id == ws.id).map(|(_, f)| f.folder.id),
            "current": ws.id, "active": ws.active, "panes": self.visible(),
            "shape": ws.shape(), "splits": splits(ws), "folders": ws.folders(),
            "setup": self.setup, "prefs":self.prefs, "chosen": self.chosen,
            "backdrop": self.backdrop_stamp,
            "update": self.updates.state(),
            "material":self.material.is_some(),"containers":supported,
            "menu":menu, "near": near.collect::<Vec<_>>(),
            "mac": cfg!(target_os="macos"),
            "maximized": self.window.is_maximized(),
            "spaces": self.model.workspaces.iter().filter(|s|supported || s.profile.is_none()).map(|s| json!([s.id, s.name, s.color, s.tabs.len()])).collect::<Vec<_>>(),
            "tabs": tabs(ws),
        });
        #[cfg(target_os = "macos")]
        {
            state["passkeys"] = json!(platform::passkeys());
            state["safari"] = self.safari.state();
        }
        state
    }

    fn render(&self) -> Result<()> {
        // A page can be on its way before the chrome is there to hear of it.
        // `Init` draws everything, and icons count as sent only once.
        if !self.heard {
            return Ok(());
        }
        let state = self.state();
        let tabs = (self.near().chain([self.model.current()])).flat_map(|w| &w.tabs);
        let heard = self.sound.now().and_then(|now| self.model.tab(now.id));
        let tabs = tabs.chain(heard);
        let tabs = tabs.map(|t| (t.id, t.url.as_str()));
        let icons = self.icons.deliver(tabs, |id| self.tab_owner(id));
        self.chrome
            .evaluate_script(&format!("{icons}window.render({state})"))?;
        Ok(())
    }

    #[cfg(target_os = "macos")]
    fn tell_menu(&self) {
        let ws = self.model.current();
        menu::tell(
            self.setup,
            self.closed.as_ref().is_some_and(|(id, _, _)| *id == ws.id),
            self.prefs.tab_position == preferences::TabPosition::Side,
            self.updates.phase(),
            self.pages.get(&ws.active).map(|page| &page.view),
        );
    }

    /// The container of a tab, if the tab is still there.
    fn tab_owner(&self, id: TabId) -> Option<icons::Owner> {
        (self.model.workspaces.iter())
            .find(|w| w.tabs.iter().any(|t| t.id == id))
            .map(|w| w.profile)
    }

    /// Write new icons to the disk, but not many times in a row unless floe is
    /// about to close. Returns when to come back for the rest.
    fn save_icons(&mut self, closing: bool) -> Option<Instant> {
        let due = self.icons.due()?;
        if due > Instant::now() && !closing {
            return Some(due);
        }
        if self.icons.save().is_err() {
            eprintln!("floe: icons were not saved");
        }
        None
    }

    /// The system supplies the default typeface. The other three stay out of the
    /// interface document. A window
    /// receives one when it is chosen, or when its sample is about to be shown.
    fn send_font(view: &WebView, font: Font) -> Result<()> {
        use base64::prelude::*;
        let (name, face): (_, &[u8]) = match font {
            Font::Plain => return Ok(()),
            Font::Work => ("work", include_bytes!("../../assets/fonts/work-sans.woff2")),
            Font::Book => ("book", include_bytes!("../../assets/fonts/literata.woff2")),
            Font::Pencil => (
                "pencil",
                include_bytes!("../../assets/fonts/klee-one.woff2"),
            ),
        };
        let data = BASE64_STANDARD.encode(face);
        view.evaluate_script(&format!("window.receiveFont('{name}','{data}')"))?;
        Ok(())
    }

    fn adopt(&mut self, prefs: Preferences) -> Result<()> {
        let font = prefs.font != self.prefs.font;
        self.prefs = prefs;
        if font {
            Self::send_font(&self.chrome, prefs.font)?;
            if let Some(palette) = self.palette.as_ref().filter(|p| p.ready) {
                Self::send_font(&palette.view, prefs.font)?;
            }
        }
        Ok(())
    }

    fn menu_left(&self) -> i32 {
        let width = self
            .window
            .inner_size()
            .to_logical::<i32>(self.window.scale_factor())
            .width;
        self.menu.map_or(0, |menu| {
            // The menu of a pane hangs centered under its dots.
            let left = match menu.about {
                Some(About::Pane(_)) => menu.x + menu.width as i32 / 2 - 140,
                _ => menu.x - MENU_ROOM,
            };
            left.clamp(0, (width - 280).max(0))
        })
    }

    fn palette_bounds(&self) -> Rect {
        let size = self
            .window
            .inner_size()
            .to_logical::<i32>(self.window.scale_factor());
        if let Some(bounds) = (self.locker).bounds(size.width.into(), size.height.into()) {
            return bounds.rect();
        }
        if let Some(height) = self.vault.height() {
            return Bounds {
                x: (size.width - 352).max(0) / 2,
                y: 40,
                width: size.width.clamp(1, 352) as u32,
                height: height.min((size.height - 40).max(1) as u32),
                ..Default::default()
            }
            .rect();
        }
        if let Some(menu) = self.menu {
            // One that hangs lower may also have to open upwards.
            let (y, tall) = if menu.about.is_some() {
                (0, i32::MAX)
            } else {
                (menu.y, 480)
            };
            return Bounds {
                x: self.menu_left(),
                y,
                width: 280,
                height: (size.height - 4 - y).clamp(1, tall) as u32,
                ..Default::default()
            }
            .rect();
        }
        Bounds {
            x: (size.width - 664).max(0) / 2,
            y: (size.height - 276) / 2,
            width: size.width.clamp(1, 664) as u32,
            height: 276,
            ..Default::default()
        }
        .rect()
    }

    fn prepare_palette(&mut self) -> Result<()> {
        // Page views are native siblings. A child of its own can float over
        // all panes without hiding them or changing their scroll positions.
        if self.palette.is_none() {
            let builder = chrome_builder(WebViewBuilder::new(), self.proxy.clone(), Face::Palette)
                .with_bounds(self.palette_bounds())
                .with_visible(false)
                .with_focused(false)
                .with_transparent(true);
            #[cfg(windows)]
            let builder = {
                use wry::{WebViewBuilderExtWindows, WebViewExtWindows};
                builder.with_environment(self.chrome.environment())
            };
            let view = builder.build_as_child(&self.window)?;
            #[cfg(windows)]
            platform::shortcuts(&view, self.proxy.clone())?;
            self.icons.renew(icons::View::Palette);
            self.palette = Some(Palette {
                view,
                ready: false,
                shown: false,
                hidden_since: None,
            });
        }
        Ok(())
    }

    fn open_palette(&mut self) -> Result<()> {
        self.prepare_palette()?;
        let bounds = self.palette_bounds();
        let mut state = self.state();
        let prompt = self.vault.prompt();
        let locker = self.locker.state();
        let focus = prompt.is_none() && locker.is_none();
        if let Some(locker) = locker {
            state["vault"] = locker;
        }
        if let Some(offer) = prompt {
            state["login"] = offer;
        }
        let Some(palette) = &mut self.palette else {
            return Ok(());
        };
        palette.hidden_since = None;
        if palette.shown || !palette.ready {
            // A view that is still loading opens as soon as it reports back.
            palette.shown = true;
            return Ok(());
        }
        palette.shown = true;
        palette.view.set_bounds(bounds)?;
        palette
            .view
            .evaluate_script(&format!("window.render({state})"))?;
        // Pages opened since the last time are above it.
        platform::raise(&palette.view)?;
        palette.view.set_visible(true)?;
        keyboard::palette(self.window.id(), focus);
        if focus {
            palette.view.focus()?;
        }
        #[cfg(windows)]
        self.look_behind(true);
        Ok(())
    }

    /// It was asked for and opens once its document is there.
    #[cfg(target_os = "macos")]
    fn palette_loads(&self) -> bool {
        self.palette.as_ref().is_some_and(|p| p.shown && !p.ready)
    }

    fn hide_palette(&mut self) -> Result<()> {
        self.vault.clear_offer();
        if self.locker.clear_float() {
            self.chrome.evaluate_script("window.vaultKey(null)")?;
        }
        self.menu = None;
        if let Some(palette) = self.palette.as_mut().filter(|p| p.shown) {
            self.search.cancel();
            palette.shown = false;
            keyboard::palette(self.window.id(), false);
            palette.view.set_visible(false)?;
            #[cfg(target_os = "macos")]
            if let Some(material) = &self.material {
                material.slab(&palette.view, false, false, [0.; 6]);
            }
            palette.hidden_since = Some(Instant::now());
        }
        Ok(())
    }

    /// Let a folder be named where it lies in the list.
    fn name_folder(&self, id: FolderId) -> Result<()> {
        self.chrome.focus()?;
        self.chrome
            .evaluate_script(&format!("window.nameFolder({id})"))?;
        Ok(())
    }

    fn request_close(&mut self) -> bool {
        if self.transition.as_ref().is_some_and(|t| t.closing) {
            #[cfg(windows)]
            if self.visit_cleanup.pending(Instant::now()) {
                return false;
            }
            return true;
        }
        self.leaving.store(true, Ordering::Relaxed);
        // The writer drains on drop. Never await a web process
        // here. A stalled renderer must not keep the window alive.
        self.desk.close();
        self.save_icons(true);
        self.popups.retain(|_| false);
        for page in self.pages.values() {
            platform::silence(&page.view);
        }
        self.transition = None;
        self.transition = Some(Transition::start(
            &self.window,
            true,
            self.motion.unwrap_or(false),
        ));
        #[cfg(windows)]
        {
            // Stop writers first. The chrome and hidden controllers do not
            // visit pages and can outlive the last real tab.
            self.pages.clear();
            self.parked.clear();
            if self
                .visit_cleanup
                .start(&self.window, &self.chrome)
                .is_err()
            {
                eprintln!("floe: WebView2 exit cleanup incomplete");
            }
        }
        false
    }

    fn show_start(&mut self) -> Result<()> {
        // A script-created about:blank can have a live document of its own.
        // It cannot serve as the New Tab chosen by the model.
        if self.pages.contains_key(&self.model.current().active) {
            self.model.new_tab(BLANK.into());
        }
        self.chrome.focus()?;
        // The render that creates the new field also focuses it.
        self.sync()?;
        Ok(())
    }

    #[cfg(target_os = "macos")]
    fn browser_status(&self, finished: bool) -> Result<()> {
        let current = platform::handles("http") && platform::handles("https");
        self.chrome
            .evaluate_script(&format!("window.browserStatus({current}, {finished})"))?;
        Ok(())
    }

    fn delete_container(
        &mut self,
        id: u64,
        profile: [u8; 16],
        proof: Option<&passwords::Verified>,
    ) -> Result<()> {
        if !platform::containers(&self.chrome) {
            return Ok(());
        }
        let Some(ws) = self
            .model
            .workspaces
            .iter()
            .find(|w| w.id == id && w.profile == Some(profile))
        else {
            return Ok(());
        };
        self.remove_imports(id, profile, proof)?;
        if locker::exists(Some(profile)) {
            proof.ok_or("Verification required")?;
            locker::erase(Some(profile))?;
        }
        if self.closed.as_ref().is_some_and(|(ws, _, _)| *ws == id) {
            self.closed = None;
        }
        self.unfoldered.take_if(|(ws, _)| *ws == id);
        // Nothing may hold the profile while it is erased.
        (self.popups).retain(|id| ws.tabs.iter().all(|t| t.id != id));
        for tab in &ws.tabs {
            self.desk.cancel_from(tab.id);
            self.pages.remove(&tab.id);
        }
        platform::delete_store(&self.window, &self.chrome, profile, self.proxy.clone())?;
        self.model.remove_workspace(id);
        self.persist();
        self.search.forget(Some(profile));
        if self.icons.forget(Some(profile)).is_err() {
            eprintln!("floe: icons were not saved");
        }
        self.sync()?;

        Ok(())
    }

    fn command(&mut self, command: Command) -> Result<()> {
        if let Command::Daylight(minute, scene) = command {
            let light = serde_json::to_string(&daylight::at(minute, scene))?;
            self.chrome
                .evaluate_script(&format!("window.receiveDaylight({light})"))?;
            return Ok(());
        }
        if let Command::Sky(name) = command {
            use base64::prelude::*;
            let Some(image) = picture(&name) else {
                return Ok(());
            };
            let encoded = BASE64_STANDARD.encode(image);
            self.chrome
                .evaluate_script(&format!("window.receiveSky('{name}','{encoded}')"))?;
            return Ok(());
        }
        if let Command::Backdrop(request) = command {
            let folder = backdrop_folder().ok_or("No preferences directory")?;
            let script = match request {
                Backdrop::Load => {
                    let data = backdrop::load(&folder);
                    format!("window.receiveBackdrop({})", json!(data))
                }
                Backdrop::Save(data) => {
                    let saved = backdrop::save(&folder, &data);
                    if saved.is_ok() {
                        self.backdrop_stamp = backdrop::stamp(&folder);
                    } else {
                        eprintln!("floe: the background was not saved");
                    }
                    self.render()?;
                    format!("window.backdropSaved({})", saved.is_ok())
                }
                Backdrop::Remove => {
                    backdrop::remove(&folder)?;
                    self.backdrop_stamp = None;
                    return self.render();
                }
            };
            self.chrome.evaluate_script(&script)?;
            return Ok(());
        }
        if let Command::Peek(width) = command {
            #[cfg(target_os = "macos")]
            if let Some(material) = &self.material {
                material.peek(&self.chrome, width, self.prefs.glass)?;
            }
            #[cfg(windows)]
            if width != 0 && self.peek != width && self.prefs.glass {
                for p in self.placed.iter().filter(|p| p.bounds.x < 256) {
                    if let Some(page) = self.pages.get(&p.id).filter(|p| p.settled) {
                        let id = p.id;
                        let _ = platform::sample(&page.view, self.proxy.clone(), move |jpeg| {
                            Event::Sample(id, width, jpeg)
                        });
                    }
                }
            }
            self.peek = width;
            return Ok(());
        }
        if let Command::Slab(_shape) = command {
            #[cfg(target_os = "macos")]
            if let (Some(material), Some(palette)) = (&self.material, &self.palette) {
                let on = self.prefs.glass && palette.shown;
                // The vault is dark glass by day as well.
                material.slab(&palette.view, on, self.locker.state().is_some(), _shape);
            }
            return Ok(());
        }
        if let Command::Motion(reduced) = command {
            if self.motion.replace(reduced).is_none() && self.transition.is_none() {
                let mut opening = Transition::start(&self.window, false, reduced);
                // Establish alpha before the first visible frame. No overlay
                // process or animation completion gates the initial page.
                opening.advance(Instant::now());
                self.transition = Some(opening);
                self.window.set_visible(true);
                self.chrome.focus()?;
                trace("window shown");
            }
            return Ok(());
        }
        if self.setup && !command.in_setup() {
            return Ok(());
        }
        let active = self.model.current().active;
        let open = self.palette.as_ref().is_some_and(|p| p.shown);
        if !matches!(
            command,
            Command::Layout(_)
                | Command::Suggest(..)
                | Command::Password(_)
                | Command::Vault(_)
                | Command::ShowPalette
                | Command::Ahead(..)
                | Command::Palette
                | Command::DarkMode(_)
                | Command::Glass(_)
                | Command::Edge(_)
                | Command::Font(_)
                | Command::Hold(_)
                | Command::Warm
                | Command::DownloadList
                | Command::CancelSuggestions
                | Command::Download(..)
                | Command::ClearDownloads
                | Command::Update(update::Action::Shown)
        ) {
            self.hide_palette()?;
        }
        match command {
            #[cfg(target_os = "macos")]
            Command::Passkeys(keys) => {
                platform::ask_for_passkeys();
                self.wish(active, offer::Wish::Person { keys })?;
            }
            Command::Password(action) => return self.password_action(action),
            Command::Vault(action) => return self.locker_action(action),
            Command::DetectBrowsers => self.detect_browsers()?,
            Command::Import(id, source) => self.start_import(id, source)?,
            Command::CancelSuggestions => self.search.cancel(),
            Command::Zoom(step) => {
                if let Some(page) = self.pages.get_mut(&active) {
                    let zoom = if step == 0 {
                        10
                    } else {
                        (page.zoom + step.signum()).clamp(3, 30)
                    };
                    page.view.zoom(f64::from(zoom) / 10.0)?;
                    page.zoom = zoom;
                }
            }
            // Nothing in the chrome asks for this without the feature. Then the
            // saved token isn't read and no school is contacted.
            Command::Canvas(_) if !cfg!(feature = "widgets") => {}
            Command::Canvas(request) => {
                // Serialize connects, refreshes and disconnects off the UI thread.
                let worker = self.canvas.get_or_insert_with(|| {
                    let (tx, rx) = std::sync::mpsc::channel();
                    let sender = self.proxy.sender.clone();
                    let id = self.window.id();
                    std::thread::spawn(move || {
                        for request in rx {
                            let reply = canvas::respond(request);
                            if sender.send_event((id, Event::Canvas(reply))).is_err() {
                                break;
                            }
                        }
                    });
                    tx
                });
                worker.send(request).map_err(|_| "Canvas unavailable")?;
            }
            Command::Downloads => {
                self.chrome.focus()?;
                self.chrome.evaluate_script("window.openDownloads()")?;
            }
            Command::DownloadList => self.show_downloads()?,
            Command::Update(action) => return self.update_action(action),
            Command::DownloadMenu(menu) => {
                self.menu = Some(Menu {
                    downloads: true,
                    ..menu
                });
                self.open_palette()?;
            }
            Command::Download(action, id) => {
                let found = match action {
                    FileAction::Cancel => {
                        self.desk.cancel(id);
                        self.unpark();
                        true
                    }
                    FileAction::Open => self.desk.open(id)?,
                    FileAction::Show => self.desk.show(id)?,
                };
                // Without a file the list changes: it is not there any more.
                if !found || matches!(action, FileAction::Cancel) {
                    self.show_downloads()?;
                }
            }
            Command::ClearDownloads => {
                self.desk.clear();
                self.show_downloads()?;
            }
            Command::Layout(next) => {
                let result = self.layout(next);
                self.chrome.evaluate_script("window.placed()")?;
                if let Some(palette) = self.palette.as_ref().filter(|p| p.shown) {
                    palette.view.set_bounds(self.palette_bounds())?;
                }
                return result;
            }
            Command::DarkMode(dark) => {
                platform::appearance(&self.window, dark);
                if let Some(material) = &self.material {
                    material.dark(dark);
                }
            }
            Command::Init => {
                trace("chrome ready");
                self.heard = true;
                Self::send_font(&self.chrome, self.prefs.font)?;
                // A link that started floe is what somebody wants to see now. The
                // import waits for the next start.
                #[cfg(target_os = "macos")]
                if self.startup_url.is_none() && self.pages.is_empty() {
                    self.resume_import()?;
                }
                if let Some(url) = self.startup_url.take() {
                    startup_tab(&mut self.model);
                    self.command(Command::Go(url))?;
                } else {
                    self.sync()?;
                }
                self.chrome.evaluate_script(&format!(
                    "window.receiveDownloads({})",
                    self.desk.initial_state()
                ))?;
                #[cfg(target_os = "macos")]
                if std::env::var_os("FLOE_DIAGNOSTICS").is_some() {
                    // Use the tab's computed family in the running WKWebView.
                    // Compare glyph metrics without logging any browsing data.
                    self.chrome.evaluate_script_with_callback(
                        r#"(() => {
                          const tab = document.querySelector('.tab .label');
                          if (!tab) return 'no tab label';
                          const family = getComputedStyle(tab).fontFamily;
                          const probe = document.createElement('span');
                          probe.style.cssText = 'position:fixed;visibility:hidden;white-space:pre;font-size:14px';
                          document.body.append(probe);
                          const widths = face => {
                            probe.style.fontFamily = face;
                            return ['Containers', 'Settings', 'WiM 012345'].map(s => {
                              probe.textContent = s;
                              return probe.getBoundingClientRect().width;
                            });
                          };
                          const result = { family, tab: widths(family), system: widths('-apple-system'), control: widths('monospace') };
                          probe.remove();
                          return result;
                        })()"#,
                        |metrics| trace(&format!("UI font {metrics}")),
                    )?;
                }
            }
            Command::Glass(enabled) => {
                if let Some(material) = &self.material {
                    material.set(enabled);
                }
            }
            Command::Edge(rgb) => {
                #[cfg(target_os = "macos")]
                {
                    self.dark = platform::dark_paper(rgb);
                }
                if let Some(material) = &self.material {
                    material.edge(rgb);
                }
            }
            Command::Font(font) => Self::send_font(&self.chrome, font)?,
            #[cfg(target_os = "macos")]
            Command::BrowserStatus => self.browser_status(false)?,
            #[cfg(target_os = "macos")]
            Command::SetDefaultBrowser => {
                let scheme = if platform::handles("http") {
                    "https"
                } else {
                    "http"
                };
                platform::set_default_browser(&self.proxy, scheme);
            }
            #[cfg(target_os = "macos")]
            Command::BrowserSettings => platform::open_browser_settings(),
            Command::Settings => {
                if self
                    .model
                    .tab(active)
                    .is_some_and(|tab| tab.url != SETTINGS)
                {
                    self.settings_source = Some(active);
                }
                let existing = self
                    .model
                    .current()
                    .tabs
                    .iter()
                    .find(|t| t.url == SETTINGS)
                    .map(|t| t.id);
                if let Some(id) = existing {
                    self.model.select(id);
                } else {
                    let id = self.model.new_tab(SETTINGS.into());
                    self.model.tab_mut(id).unwrap().title = "Settings".into();
                }
                self.chrome.focus()?;
                self.sync()?;
            }
            #[cfg(any(target_os = "macos", test))]
            Command::Reference => {
                self.command(Command::Settings)?;
                self.chrome.evaluate_script("settingsPart('commands')")?;
            }
            #[cfg(target_os = "macos")]
            Command::Inspect => {
                if let Some(page) = self.pages.get(&active) {
                    menu::inspect(&page.view)?;
                }
            }
            #[cfg(all(test, not(target_os = "macos")))]
            Command::Inspect => {}
            Command::Blocking(enabled) => {
                let mut policy = self.proxy.shield.policy.borrow().clone();
                policy.enabled = enabled;
                self.change_shield(policy)?;
            }
            Command::PauseSite(id, host, paused) if Some(id) == self.shield_target() => {
                // A click racing a navigation must never change the next site's rules.
                if let Some(page) = self.pages.get(&id) {
                    let shield = &self.proxy.shield;
                    let mut policy = shield.policy.borrow().clone();
                    if policy.enabled
                        && !shield.filter.exempt(&host)
                        && platform::shown(&page.view)
                            .and_then(|url| floe::filter::site(&url))
                            .as_deref()
                            == Some(&host)
                    {
                        if paused {
                            policy.paused.insert(host);
                        } else {
                            policy.paused.remove(&host);
                        }
                        self.change_shield(policy)?;
                    }
                }
            }
            Command::PauseSite(..) => {}
            Command::Replay => {
                #[cfg(target_os = "macos")]
                self.leave_import();
                self.setup = true;
                self.sync()?;
            }
            Command::Choose(prefs, nth) => {
                self.chosen = nth;
                self.handle(Event::Command(Command::Preferences(prefs)))?;
            }
            Command::Preferences(mut prefs) => {
                let done = prefs.onboarded;
                // A tour that is played again and left halfway was still had.
                prefs.onboarded |= self.prefs.onboarded;
                let path = preferences::path().ok_or("No preferences directory")?;
                if preferences::save(&path, prefs).is_err() {
                    // Never hold anybody in the setup. It asks again next time.
                    if !(self.setup && done) {
                        return Err("Preferences could not be saved".into());
                    }
                    self.chrome.evaluate_script(
                        "window.notice('Your choices could not be saved. floe will ask again next time.',8000)",
                    )?;
                }
                self.adopt(prefs)?;
                if self.setup && done {
                    let alone = self.leave_setup();
                    // Whoever came from Settings for one screen goes back there.
                    if !alone && self.model.tab(active).is_some_and(|t| t.url == SETTINGS) {
                        self.model.new_tab(BLANK.into());
                    }
                    self.sync()?;
                } else {
                    self.render()?;
                }
            }
            Command::CreateContainer => {
                self.chrome.focus()?;
                self.chrome.evaluate_script("window.editContainer()")?;
            }
            Command::ContainerMenu(menu) => {
                self.menu = Some(menu);
                self.open_palette()?;
            }
            Command::Warm => {
                if self.palette.is_none() {
                    self.prepare_palette()?;
                    if let Some(palette) = &mut self.palette {
                        palette.hidden_since = Some(Instant::now());
                    }
                }
            }
            Command::MoveTab(id, workspace) => {
                self.let_go(id);
                if self.model.move_tab(id, workspace) {
                    self.sync()?;
                }
            }
            Command::EditContainer(id, name, color) => {
                let name = name.trim();
                if !name.is_empty() && floe::model::COLORS.contains(&color.as_str()) {
                    if let Some(ws) = self.model.workspaces.iter_mut().find(|w| w.id == id) {
                        ws.name = name.chars().take(40).collect();
                        ws.color = color;
                        self.sync()?;
                    }
                }
            }
            Command::DeleteContainer(id) => {
                if let Some(profile) = self
                    .model
                    .workspaces
                    .iter()
                    .find(|w| w.id == id)
                    .and_then(|w| w.profile)
                {
                    if import::Store::for_profile(Some(profile))?.has_logins()?
                        || locker::exists(Some(profile))
                    {
                        self.verify_container_deletion(id, profile)?;
                    } else {
                        self.delete_container(id, profile, None)?;
                    }
                }
            }
            Command::ClearData(id) => {
                self.proxy.plain.clear();
                self.clear_data(id)?;
            }
            Command::Minimize => self.window.set_minimized(true),
            Command::Maximize => self.window.set_maximized(!self.window.is_maximized()),
            Command::Move => {
                let _ = self.window.drag_window();
            }
            Command::Resize(edge) => {
                use ResizeDirection::*;
                let dir = match edge.as_str() {
                    "n" => North,
                    "ne" => NorthEast,
                    "e" => East,
                    "se" => SouthEast,
                    "s" => South,
                    "sw" => SouthWest,
                    "w" => West,
                    "nw" => NorthWest,
                    _ => return Ok(()),
                };
                let _ = self.window.drag_resize_window(dir);
            }
            Command::CloseWindow
            | Command::Quit
            | Command::Motion(_)
            | Command::Peek(_)
            | Command::Slab(_)
            | Command::Daylight(..)
            | Command::Backdrop(_)
            | Command::Sky(_) => {}
            Command::Unsplit(id) => {
                if self.model.unsplit(id) {
                    self.sync()?;
                }
            }
            Command::Arrange(tabs, id, split, home) => {
                self.refresh_urls();
                self.model.arrange(&tabs, id, &split, home);
                self.sync()?;
            }
            Command::Tile(panes, shape) => {
                self.model.tile(&panes, shape);
                self.sync()?;
            }
            Command::AddFolder(pinned, tab) => {
                self.refresh_urls();
                let id = self.model.add_folder(pinned, tab);
                self.sync()?;
                self.name_folder(id)?;
            }
            Command::NameFolder(id) => self.name_folder(id)?,
            Command::RenameFolder(id, name) => {
                let name = name.trim();
                if let Some(folder) = self.model.folder_mut(id).filter(|_| !name.is_empty()) {
                    folder.name = name.chars().take(40).collect();
                }
                self.sync()?;
            }
            Command::PinFolder(id, pinned) => {
                self.refresh_urls();
                if self.model.pin_folder(id, pinned) {
                    self.sync()?;
                }
            }
            Command::FoldFolder(id, open) => {
                if let Some(folder) = self.model.folder_mut(id) {
                    folder.open = open;
                    self.sync()?;
                }
            }
            Command::DeleteFolder(id) => {
                self.refresh_urls();
                if let Some(mut removed) = self.model.remove_folder(id) {
                    session::retire_folder(&mut removed);
                    self.unfoldered = Some((self.model.current().id, removed));
                    self.sync()?;
                }
            }
            Command::UndoFolder(id) => {
                let ws = self.model.current().id;
                let mine = |(owner, f): &mut (u64, floe::model::RemovedFolder)| {
                    *owner == ws && f.folder.id == id
                };
                if let Some((_, removed)) = self.unfoldered.take_if(mine) {
                    self.model.restore_folder(removed);
                    self.sync()?;
                }
            }
            Command::Shelve(id, home) => {
                self.refresh_urls();
                if self.model.shelve(id, home) {
                    self.sync()?;
                }
            }
            Command::Hold(on) => {
                let script = format!("({})({on})", include_str!("hold.js").trim_end());
                for page in self.placed.iter().filter_map(|p| self.pages.get(&p.id)) {
                    page.view.evaluate_script(&script)?;
                }
            }
            Command::DropTab(id) => {
                if self.model.split_tab(id) {
                    self.sync()?;
                } else {
                    let notice = if self.visible().len() == MAX_PANES {
                        "window.notice('Four panes is the limit. Close one to add another.')"
                    } else {
                        "window.notice('Open another tab to use Split View.')"
                    };
                    self.chrome.evaluate_script(notice)?;
                }
            }
            Command::Palette => {
                if self.vault.has_offer() || self.locker.floating() {
                    self.hide_palette()?;
                }
                self.open_palette()?;
            }
            Command::Ahead(text, enter) => {
                if let Some(palette) = self.palette.as_ref().filter(|p| p.shown && p.ready) {
                    let text = json!(text);
                    (palette.view).evaluate_script(&format!("window.typed({text},{enter})"))?;
                }
            }
            Command::ShowPalette => {
                if let Some(palette) = &mut self.palette {
                    palette.ready = true;
                    Self::send_font(&palette.view, self.prefs.font)?;
                    let list = format!("window.receiveDownloads({})", self.desk.state());
                    palette.view.evaluate_script(&list)?;
                    if std::mem::take(&mut palette.shown) {
                        self.open_palette()?;
                    }
                }
            }
            // The palette fades before it says so. By then another shortcut may
            // have closed it, and what is being typed must not lose its field.
            Command::Dismiss if !open => {}
            // Give the keyboard back to the page.
            Command::Dismiss => match self.pages.get(&active) {
                Some(page) if self.on_screen(active) => page.view.focus()?,
                _ => self.chrome.focus()?,
            },
            Command::Address => {
                self.chrome.focus()?;
                self.chrome.evaluate_script("window.openBar('url')")?;
            }
            Command::Sidebar => self.chrome.evaluate_script("window.cycleSidebar()")?,
            Command::Back | Command::Forward | Command::Reload => {
                if let Some(p) = self.pages.get(&active) {
                    match command {
                        Command::Back => p.view.go_back()?,
                        Command::Forward => p.view.go_forward()?,
                        // There is no document yet that could be loaded again.
                        _ if !p.occupied() && p.ready => {
                            if let Some(tab) = self.model.tab_mut(active) {
                                self.proxy.plain.head(active, &mut tab.url);
                                p.view.load_url(&tab.url)?;
                            }
                        }
                        _ => p.view.reload()?,
                    }
                }
            }
            Command::Suggest(request, workspace, active, floating, query) => {
                let ws = self.model.current();
                if ws.id != workspace || ws.active != active {
                    return Ok(());
                }
                if floating && !self.palette.as_ref().is_some_and(|p| p.shown && p.ready) {
                    return Ok(());
                }
                if query.len() <= import::MAX_URL_BYTES && !query.is_empty() {
                    self.search
                        .suggest(request, workspace, active, floating, query);
                }
            }
            Command::Go(text) => {
                let Some((url, terms)) = address::resolve_input(&text, self.prefs.search) else {
                    self.chrome.evaluate_script("window.invalidAddress()")?;
                    return Ok(());
                };
                if let Some(terms) = terms {
                    self.search.search(self.model.current().profile, terms);
                }
                // Replaying the setup must not take over the page that was open.
                let active = if self.setup && self.model.tab(active).is_some_and(|t| t.url != BLANK)
                {
                    self.model.new_tab(BLANK.into())
                } else {
                    active
                };
                let meant = terms.is_none().then(|| address::unsecured(&text)).flatten();
                let plain = self.proxy.plain.clone();
                let url = plain.aim(active, meant.unwrap_or(url));
                let page = self.pages.get_mut(&active);
                // A page that can be seen keeps its name until the next one is
                // there. It may never come, and the engine need not say so.
                let stays = page.as_ref().is_some_and(|p| p.ready && p.occupied());
                if let Some(tab) = self.model.tab_mut(active).filter(|_| !stays) {
                    tab.title = url.host_str().unwrap_or_default().into();
                    tab.url = url.to_string();
                }
                if let Some(p) = page {
                    p.restore = None;
                    p.going = stays;
                    #[cfg(windows)]
                    {
                        p.asked = p.ready;
                    }
                    if p.ready {
                        p.view.load_url(url.as_str())?;
                        plain.depart(active, Instant::now());
                    }
                }
                self.sync()?;
            }
            Command::New => {
                self.model.new_tab(BLANK.into());
                self.show_start()?;
            }
            Command::CloseActive => return self.command(Command::Close(active)),
            Command::Restore | Command::UndoRemoval(_) => {
                let ws = self.model.current().id;
                if let Some((_, tab, index)) = self.closed.take_if(|(owner, tab, _)| {
                    *owner == ws
                        && match command {
                            Command::UndoRemoval(id) => tab.id == id && tab.pinned,
                            _ => true,
                        }
                }) {
                    self.model.reopen_at(tab, index);
                    self.sync()?;
                }
            }
            Command::RemovePin(id) => {
                self.refresh_url(id);
                self.let_go(id);
                if let Some((index, mut tab)) = self.model.remove_pin(id) {
                    session::retire(&mut tab);
                    self.closed = Some((self.model.current().id, tab, index));
                    self.unfoldered = None;
                    self.sync()?;
                }
            }
            Command::Close(id) => {
                self.refresh_url(id);
                self.let_go(id);
                let Some(mut tab) = self
                    .model
                    .current()
                    .tabs
                    .iter()
                    .find(|t| t.id == id)
                    .cloned()
                else {
                    return Ok(());
                };
                let foreground = active == id || tab.is_grid_pin();
                self.model.close(id);
                if tab.pinned {
                    self.unload_pin(id)?;
                    if foreground {
                        self.show_start()?;
                    } else {
                        self.sync()?;
                    }
                } else {
                    session::retire(&mut tab);
                    self.closed = Some((self.model.current().id, tab, usize::MAX));
                    self.sync()?;
                }
            }
            Command::CloseAll => {
                let ws_id = self.model.current().id;
                if self.model.close_all_unpinned(ws_id) > 0 {
                    if self.closed.as_ref().is_some_and(|(id, _, _)| *id == ws_id) {
                        self.closed = None;
                    }
                    self.unfoldered.take_if(|(id, _)| *id == ws_id);
                    self.sync()?;
                }
            }
            Command::Media(id, action) => {
                let Some(now) = self.sound.now().filter(|now| now.id == id) else {
                    return Ok(());
                };
                let Some(page) = self.pages.get(&id) else {
                    return Ok(());
                };
                let name = match action {
                    Media::Toggle if now.playing => "pause",
                    Media::Toggle => "play",
                    Media::Next => "next",
                    Media::Mute => {
                        if !platform::mute(&page.view, !now.muted) {
                            let name = if now.muted { "unmute" } else { "mute" };
                            page.view.evaluate_script(&ask(name))?;
                        }
                        self.sound.mute(id, !now.muted);
                        return self.render();
                    }
                };
                let sender = self.proxy.for_window(self.window.id());
                platform::press(&page.view, page.ears.as_ref(), name, move |done| {
                    let _ = sender.send_event(Event::Did(id, name, done));
                })?;
            }
            Command::Select(id) => {
                if self.model.tab(id).is_some_and(|tab| tab.url == SETTINGS) && id != active {
                    self.settings_source = Some(active);
                }
                self.refresh_url(id);
                self.model.select(id);
                self.sync()?;
            }
            Command::Pin(id) => {
                self.refresh_url(id);
                self.model.toggle_pin(id);
                self.persist();
                self.render()?;
            }
            Command::Split => {
                if self.model.current().tabs.len() == 1 {
                    self.model.new_tab(BLANK.into());
                }
                self.model.toggle_split();
                self.sync()?;
            }
            Command::Workspace(id) => {
                self.model.switch(id);
                self.sync()?;
            }
            Command::AddWorkspace(name, color) => {
                let name = name.trim();
                if platform::containers(&self.chrome) && !name.is_empty() {
                    let id = self.model.add_workspace(name.chars().take(40).collect());
                    if let Some(ws) = self.model.workspaces.iter_mut().find(|w| w.id == id) {
                        if let Some(color) =
                            color.filter(|c| floe::model::COLORS.contains(&c.as_str()))
                        {
                            ws.color = color;
                        }
                    }
                    self.model.switch(id);
                    self.sync()?;
                }
            }
            Command::SeedContainers(wanted) => {
                if platform::containers(&self.chrome) && self.model.seed(wanted) {
                    self.sync()?;
                }
            }
            #[cfg(target_os = "macos")]
            Command::FromSafari(ask) => return self.import_from_safari(ask),
        }
        Ok(())
    }

    fn handle(&mut self, event: Event) -> Result<()> {
        let id = match event {
            #[cfg(target_os = "macos")]
            Event::BrowserChanged(try_https) => {
                if try_https && !platform::handles("https") {
                    platform::set_default_browser(&self.proxy, "https");
                } else {
                    self.browser_status(true)?;
                }
                return Ok(());
            }
            Event::Browsers(items) => return self.browsers_found(items),
            Event::Login(tab, form) => return self.offer_password(tab, *form),
            Event::Locker(news) => return self.locker_news(news),
            Event::Verified(id, ok) => {
                if self.verified_password(id, ok).is_err() {
                    self.chrome.evaluate_script(
                        "window.notice('Could not access the system credential store.')",
                    )?;
                }
                return Ok(());
            }
            Event::Blocked => {
                let shield = &self.proxy.shield;
                shield.queued.set(false);
                self.chrome
                    .evaluate_script(&format!("window.blocked?.({})", shield.count.get()))?;
                return Ok(());
            }
            Event::ShieldChanged(success) => {
                #[cfg(windows)]
                for page in self.pages.values().filter(|p| p.committed) {
                    let _ = platform::cosmetics(&page.view, &self.proxy);
                }
                self.render()?;
                if !success {
                    self.chrome.evaluate_script(
                        "window.notice('Could not change blocking. Previous settings kept.')",
                    )?;
                }
                return Ok(());
            }
            Event::Imported(id, report) => return self.finish_import(id, report),
            Event::SaveFailed => {
                eprintln!("floe: session save failed");
                self.chrome
                    .evaluate_script("window.notice('Session changes could not be saved.')")?;
                return Ok(());
            }
            Event::Link(url) => return self.open(url),
            Event::Update(news) => return self.update_news(news),
            Event::Cleared(id, clean) => return self.cleared(id, clean),
            Event::History(request, ref data, ref urls)
            | Event::Suggestions(request, ref data, ref urls) => {
                let ws = self.model.current();
                if !self.search.current(request)
                    || ws.id != request.workspace
                    || ws.active != request.active
                {
                    return Ok(());
                }
                let (view, face) = if request.floating {
                    let Some(palette) = self.palette.as_ref().filter(|p| p.shown && p.ready) else {
                        return Ok(());
                    };
                    (&palette.view, icons::View::Palette)
                } else {
                    (&*self.chrome, icons::View::Chrome)
                };
                let callback = if matches!(event, Event::History(..)) {
                    "historyMatches"
                } else {
                    "receiveSuggestions"
                };
                let urls = urls.iter().map(String::as_str);
                let (pictures, keys) = self.icons.offer(face, ws.profile, urls);
                let keys = json!(keys);
                view.evaluate_script(&format!("{pictures}window.{callback}(...{data},{keys})"))?;
                return Ok(());
            }
            Event::Canvas(reply) => {
                let data = serde_json::to_string(&reply)?;
                return Ok(self
                    .chrome
                    .evaluate_script(&format!("window.receiveCanvas({data})"))?);
            }
            Event::Command(action) => return self.command(action),
            Event::Download(from, began) => return self.download(from, began),
            #[cfg(target_os = "macos")]
            Event::Swipe(x, y, step) => return self.swipe(x, y, step),
            #[cfg(target_os = "macos")]
            Event::Rim(on) => {
                return Ok(self.chrome.evaluate_script(&format!("window.rim({on})"))?)
            }
            #[cfg(target_os = "macos")]
            Event::SwipeAllowed(space, tab, step) => {
                if self.model.current().id == space && self.on_screen(tab) {
                    self.chrome
                        .evaluate_script(&format!("window.containerStep({step})"))?;
                }
                return Ok(());
            }
            #[cfg(windows)]
            Event::Sample(id, epoch, jpeg) => {
                if epoch == self.peek && self.visible().contains(&id) && self.prefs.glass {
                    self.chrome
                        .evaluate_script(&format!("window.samplePage({id},{epoch},'{jpeg}')"))?;
                }
                return Ok(());
            }
            #[cfg(windows)]
            Event::Behind(behind, jpeg) => return self.show_behind(&behind, &jpeg),
            #[cfg(target_os = "macos")]
            Event::DeleteFailed => {
                return Ok(self
                    .chrome
                    .evaluate_script("window.notice('WebKit could not erase all site data.')")?)
            }
            Event::Popup(id, news) => return self.popup(id, news),
            Event::Sound(id, on) => {
                if self.pages.contains_key(&id) && self.model.tab(id).is_some() {
                    self.sound.hear(id, on);
                    self.render()?;
                }
                return Ok(());
            }
            Event::Did(id, name, done) => {
                match (name, done) {
                    _ if !self.pages.contains_key(&id) || self.model.tab(id).is_none() => {}
                    ("pause", true) => self.sound.hold(id),
                    ("play", true) => self.sound.resume(id),
                    ("next", false) => self
                        .chrome
                        .evaluate_script("window.notice('This page has no next track.')")?,
                    _ => {}
                }
                return self.render();
            }
            #[cfg(target_os = "macos")]
            Event::Opened(id) => return self.opened(id),
            #[cfg(target_os = "macos")]
            Event::Dialog => {
                self.dialogs();
                return Ok(());
            }
            Event::Shut(id) => {
                // Only a tab that a page opened. Others stay open.
                let opener = self.pages.get(&id).and_then(|p| p.opener);
                if let (Some(opener), Some(_)) = (opener, self.model.tab(id)) {
                    let active = self.model.current().active == id;
                    self.model.close(id);
                    self.unload_pin(id)?;
                    if active && self.model.tab(opener).is_some() {
                        self.model.select(opener);
                    }
                    self.sync()?;
                }
                return Ok(());
            }
            #[cfg(windows)]
            Event::Asked => return Ok(()),
            Event::Icon(id, url, bytes) => {
                // The site, and not the whole address, which may have changed since.
                let here = (self.model.tab(id)).is_some_and(|t| icons::same_site(&t.url, &url));
                let owner = self.tab_owner(id).filter(|_| here);
                let home = self
                    .model
                    .tab(id)
                    .and_then(|t| t.home.as_ref().map(|h| h.url.as_str()));
                if owner.is_some_and(|o| self.icons.set(id, o, &url, bytes.as_deref(), home)) {
                    self.save_icons(false);
                    let heard = self.sound.now().is_some_and(|now| now.id == id);
                    if heard || self.model.current().tabs.iter().any(|t| t.id == id) {
                        self.render()?;
                    }
                }
                return Ok(());
            }
            Event::Ready(id, _)
            | Event::Page(id, _)
            | Event::Title(id, _)
            | Event::Loaded(id, _)
            | Event::Stopped(id, ..) => id,
            Event::Plain(id, url, fresh) => return self.upgrade(id, url, fresh),
            #[cfg(windows)]
            Event::Begun(id) => id,
            #[cfg(target_os = "macos")]
            Event::Safari(id, no, now) => return self.departed(id, no, now),
            #[cfg(target_os = "macos")]
            Event::Trip(no, step) => return self.returned(no, step),
            #[cfg(target_os = "macos")]
            Event::PasskeyBehind(id) => return self.wanted(id, offer::Wish::Behind),
            #[cfg(target_os = "macos")]
            Event::PasskeyAgain(id) => return self.wanted_again(id),
            #[cfg(target_os = "macos")]
            Event::Anchor(id, hint) => return self.anchor(id, hint),
            #[cfg(target_os = "macos")]
            Event::FromSafari(no, step) => return self.import_step(no, step),
            #[cfg(target_os = "macos")]
            Event::Offer(id, choice) => {
                return match choice {
                    offer::Choice::Safari if self.away(id) => self.bring(id),
                    offer::Choice::Safari => self.open_in_safari(id),
                    offer::Choice::Bring => self.bring(id),
                    offer::Choice::Stop => {
                        self.end_trip(id)?;
                        self.passkey(id, Passkey::Dismissed)
                    }
                    offer::Choice::Close => self.passkey(id, Passkey::Dismissed),
                }
            }
        };
        #[cfg(target_os = "macos")]
        if matches!(event, Event::Page(_, Observation::Passkey)) {
            return self.wanted(id, offer::Wish::Page);
        }
        if matches!(
            event,
            Event::Loaded(..) | Event::Page(_, Observation::Location)
        ) {
            self.expire_passwords(matches!(event, Event::Loaded(_, false)).then_some(id));
            if matches!(event, Event::Loaded(_, false)) {
                self.left(id)?;
            }
        }
        #[cfg(target_os = "macos")]
        if matches!(event, Event::Loaded(_, false)) {
            self.popups.dialogs.renew(downloads::Origin {
                tab: id,
                popup: None,
            });
        }
        #[cfg(windows)]
        if matches!(
            event,
            Event::Page(_, Observation::Scroll(_)) | Event::Loaded(_, true)
        ) {
            self.look_behind(false);
        }
        let visible = self.visible().contains(&id);
        let on_screen = self.on_screen(id);
        // Its row in the list shows the title, the icon and whether it loads.
        let playing = self.sound.now().is_some_and(|now| now.id == id);
        let listed = playing || self.model.current().tabs.iter().any(|t| t.id == id);
        let focused = self.model.current().active == id;
        let carried = self.opening();
        let Some(page) = self.pages.get_mut(&id) else {
            return Ok(());
        };
        let Some(tab) = self.model.tab_mut(id) else {
            return Ok(());
        };
        match event {
            Event::Ready(_, true) => {
                trace("content rules installed");
                page.ready = true;
                // The page that opened it has already sent it somewhere.
                if page.opener.is_none() {
                    self.proxy.plain.head(id, &mut tab.url);
                    if page.sent.take().as_ref() != Some(&tab.url)
                        && Url::parse(&tab.url).is_ok_and(|u| address::viewable(&u))
                    {
                        page.view.load_url(&tab.url)?;
                    }
                }
            }
            Event::Ready(_, false) => {
                trace("content rule compilation failed");
                self.pages.remove(&id);
                self.chrome.evaluate_script(
                    "window.notice('Could not enable content blocking. Page paused.')",
                )?;
            }
            Event::Page(_, Observation::Focus) if visible && !focused => {
                self.refresh_url(id);
                self.model.select(id);
                self.expire_passwords(None);
                self.persist();
                self.render()?;
            }
            Event::Page(_, Observation::Location) => {
                // The page can signal a change but cannot supply the address.
                if self.refresh_url(id) {
                    self.persist();
                    if listed {
                        self.render_page(id)?;
                    }
                }
            }
            // A target=_blank link normally has no opener. Avoid keeping
            // both tabs awake indefinitely when the engine severed the link.
            Event::Page(_, Observation::Interactive(connected)) if page.ready => {
                page.detached = !connected;
                if page.reveal(on_screen, carried)? {
                    arriving(&self.chrome, id)?;
                }
            }
            #[cfg(target_os = "macos")]
            Event::Page(_, Observation::Painted) => page.frame.rise(&page.view),
            Event::Page(_, Observation::Settled) => {
                if page.settle()? && listed {
                    self.render_page(id)?;
                }
            }
            Event::Page(_, Observation::Dirty) => page.dirty = true,
            Event::Page(_, Observation::Playing(playing)) => {
                page.playing = playing;
                if page.ears.is_none() {
                    self.sound.hear(id, playing);
                }
                if playing {
                    self.sound.resume(id);
                }
                self.render()?;
            }
            Event::Page(_, Observation::Scroll(y)) => {
                page.scroll = y;
                #[cfg(windows)]
                if self.peek != 0
                    && visible
                    && self.prefs.glass
                    && page
                        .last_sample
                        .is_none_or(|at| at.elapsed() >= Duration::from_millis(125))
                    && self.placed.iter().any(|p| p.id == id && p.bounds.x < 256)
                {
                    page.last_sample = Some(Instant::now());
                    let epoch = self.peek;
                    let _ = platform::sample(&page.view, self.proxy.clone(), move |jpeg| {
                        Event::Sample(id, epoch, jpeg)
                    });
                }
            }
            Event::Title(_, title) if page.ready && !title.is_empty() => {
                if tab.title == title {
                    return Ok(());
                }
                tab.title = title;
                self.search
                    .update(&self.model, (!page.loading).then_some((id, false)));
                if listed {
                    self.render_page(id)?;
                }
            }
            #[cfg(windows)]
            Event::Begun(_) => page.asked = false,
            Event::Stopped(_, unreached, no_https) if page.ready => {
                #[cfg(windows)]
                if page.asked {
                    return Ok(());
                }
                // It left for somewhere else in the meantime.
                if platform::busy(&page.view) {
                    return Ok(());
                }
                if no_https && self.fall_back(id)? {
                    return Ok(());
                }
                // It is an error of another kind, and its page is there to be seen.
                if self.proxy.plain.failed(id) {
                    self.proxy.plain.done(id);
                    self.handle(Event::Loaded(id, false))?;
                    self.handle(Event::Loaded(id, true))?;
                    return self.handle(Event::Stopped(id, unreached, false));
                }
                self.proxy.plain.done(id);
                let Some(page) = self.pages.get_mut(&id) else {
                    return Ok(());
                };
                // Most of the time it has arrived, and that is known already.
                if unreached.is_none() && !page.going && !page.loading {
                    return Ok(());
                }
                page.going = false;
                page.loading = false;
                let empty = !page.occupied();
                self.refresh_url(id);
                self.persist();
                if listed {
                    self.render_page(id)?;
                }
                if let Some(host) = unreached {
                    let host = serde_json::to_string(&host)?;
                    if empty {
                        self.chrome
                            .evaluate_script(&format!("window.unreached({id},{host})"))?;
                    } else if focused {
                        self.chrome.evaluate_script(&format!(
                            "window.notice({host}+' could not be reached.')"
                        ))?;
                    }
                }
            }
            Event::Loaded(..) if self.proxy.plain.failed(id) => {}
            Event::Loaded(_, finished) if page.ready => {
                // WebKit gives a page that was written into the address of the one
                // that wrote it. Only a document of its own has begun to load.
                if page.blank && finished {
                    return Ok(());
                }
                let Some(url) = platform::shown(&page.view)
                    .and_then(|url| Url::parse(&url).ok())
                    .filter(address::viewable)
                else {
                    return Ok(());
                };
                #[cfg(target_os = "macos")]
                if !finished {
                    self.proxy.plain.came(id, &url);
                }
                if finished {
                    // The engine is silent if two pages have the same title.
                    if let Some(title) = platform::title(&page.view) {
                        tab.title = title.chars().take(180).collect();
                    }
                } else if std::mem::take(&mut page.going) {
                    tab.title = url.host_str().unwrap_or_default().into();
                }
                tab.url = url.into();
                if finished {
                    tab.arrived();
                }
                page.blank = false;
                page.committed = true;
                page.loading = !finished;
                if finished {
                    trace("page load finished");
                    #[cfg(windows)]
                    let _ = platform::cosmetics(&page.view, &self.proxy);
                    #[cfg(windows)]
                    platform::icon(&page.view, &self.proxy, id)?;
                    #[cfg(target_os = "macos")]
                    icon_links::loaded(&page.view, &self.proxy, id);
                    if page.reveal(on_screen, carried)? {
                        arriving(&self.chrome, id)?;
                    }
                    // Only for a page that was too short for it until now.
                    if let Some(snapshot) = page.restore.take().filter(|_| page.scroll == 0) {
                        page.view.evaluate_script(&format!(
                            "scrollY||scrollTo({{top:{},behavior:'instant'}})",
                            snapshot.scroll
                        ))?;
                    }
                } else {
                    page.scroll = 0;
                    page.playing = false;
                    page.dirty = false;
                    self.sound.release(id);
                    if page.ears.is_none() {
                        self.sound.hear(id, false);
                    }
                    #[cfg(target_os = "macos")]
                    self.leave_offer(id);
                }
                if finished {
                    self.search.update(&self.model, Some((id, true)));
                }
                if playing {
                    self.render()?;
                } else if listed {
                    self.render_page(id)?;
                }
            }
            _ => {}
        }
        Ok(())
    }
}

/// The places that panes can take, for the chrome. It draws them while they are
/// dragged, before the model hears of it.
fn tiles() -> String {
    let table: serde_json::Map<_, _> = (Shape::ALL.into_iter())
        .map(|shape| {
            let name = json!(shape).as_str().unwrap().to_owned();
            let slots: Vec<_> = (0..=MAX_PANES).map(|n| layout::slots(shape, n)).collect();
            (
                name,
                json!({"slots": slots, "order": layout::order(shape), "pair": shape.of(2)}),
            )
        })
        .collect();
    format!("window.TILES={}", serde_json::Value::Object(table))
}

/// What a view of the bundled document is for.
#[derive(Clone, Copy, PartialEq)]
enum Face {
    Window,
    /// A window that opens with a page on its way, which is drawn first.
    Early,
    Palette,
}

// NavigateToString and loadHTMLString have opaque origins. In addition to
// checking the engine's source, bind commands to the exact bundled document
// of this view. Never install the capability as a navigation-wide user script.
fn chrome_document(face: Face) -> (String, String) {
    let channel = uuid::Uuid::new_v4().simple().to_string();
    let nonce = uuid::Uuid::new_v4().simple().to_string();
    let template = include_str!(concat!(env!("OUT_DIR"), "/chrome.html"));
    let mut patch = match face {
        Face::Window => None,
        Face::Early => Some(("<html ", "<html data-early inert ")),
        Face::Palette => Some(("<body>", "<body class=palette>")),
    };
    let mut html = String::with_capacity(template.len() + 96);
    let mut push = |html: &mut String, segment: &str| {
        if let Some((needle, with)) = patch {
            if let Some((a, b)) = segment.split_once(needle) {
                html.push_str(a);
                html.push_str(with);
                html.push_str(b);
                patch = None;
                return;
            }
        }
        html.push_str(segment);
    };
    let mut rest = template;
    while let Some(pos) = rest.find("__FLOE_") {
        push(&mut html, &rest[..pos]);
        let tail = &rest[pos..];
        if let Some(after) = tail.strip_prefix("__FLOE_NONCE__") {
            html.push_str(&nonce);
            rest = after;
        } else if let Some(after) = tail.strip_prefix("__FLOE_CHANNEL__") {
            html.push_str(&channel);
            rest = after;
        } else {
            html.push_str("__FLOE_");
            rest = &tail["__FLOE_".len()..];
        }
    }
    push(&mut html, rest);
    (html, channel)
}

fn chrome_command(source: &str, body: &str, channel: &str) -> Option<Command> {
    if source != BLANK || body.len() > 24 * 1024 * 1024 {
        return None;
    }
    let payload = body.strip_prefix(channel)?.strip_prefix(':')?;
    serde_json::from_str(payload).ok()
}

fn chrome_builder(builder: WebViewBuilder<'_>, commands: Proxy, face: Face) -> WebViewBuilder<'_> {
    let (html, channel) = chrome_document(face);
    // WebView2 reports NavigateToString as a data URL during startup.
    // Permit only the initial local document, then seal this command surface.
    let first_document = std::cell::Cell::new(true);
    builder
        .with_html(html)
        .with_hotkeys_zoom(false)
        .with_devtools(false)
        .with_navigation_handler(move |url| {
            first_document.replace(false) && (url == BLANK || url.starts_with("data:text/html;"))
        })
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .with_initialization_script(tiles())
        .with_ipc_handler(move |mut request| {
            use zeroize::Zeroize;
            let action = chrome_command(&request.uri().to_string(), request.body(), &channel);
            request.body_mut().zeroize();
            if let Some(action) = action {
                let _ = commands.send_event(Event::Command(action));
            }
        })
}

fn new_shell(
    target: &EventLoopWindowTarget<Message>,
    sender: EventLoopProxy<Message>,
    shield: Rc<shield::Shield>,
    mut model: Browser,
    prefs: Preferences,
    startup_url: Option<String>,
) -> Result<Shell> {
    let builder = WindowBuilder::new()
        .with_visible(false)
        .with_title("floe")
        .with_transparent(true)
        .with_inner_size(tao::dpi::LogicalSize::new(1220, 800))
        .with_min_inner_size(tao::dpi::LogicalSize::new(420, 320));
    #[cfg(windows)]
    let builder = builder.with_decorations(false);
    #[cfg(target_os = "macos")]
    let builder = {
        use tao::platform::macos::WindowBuilderExtMacOS;
        builder
            .with_min_inner_size(tao::dpi::LogicalSize::new(360, 320))
            .with_title_hidden(true)
            .with_titlebar_transparent(true)
            .with_fullsize_content_view(true)
            .with_traffic_light_inset(tao::dpi::LogicalPosition::new(14., 18.))
    };
    let window = builder.build(target)?;
    trace("window built");

    let proxy = Proxy {
        shield,
        plain: Rc::default(),
        sender,
        target: Rc::new(Cell::new(window.id())),
    };
    #[cfg(target_os = "macos")]
    platform::listen_to_rules(&proxy);
    #[cfg(windows)]
    let mut context = wry::WebContext::new(platform::profile_directory());
    #[cfg(windows)]
    let builder = platform::browser(&mut context);
    #[cfg(target_os = "macos")]
    let builder = WebViewBuilder::new();
    let face = if startup_url.is_some() {
        Face::Early
    } else {
        Face::Window
    };
    let chrome = chrome_builder(builder, proxy.clone(), face)
        .with_transparent(true)
        .with_bounds(window_bounds(&window))
        .build_as_child(&window)?;
    trace("chrome view created");
    let chrome = Rc::new(chrome);
    #[cfg(windows)]
    let visit_cleanup = {
        // Retry after a crash and remove visits kept by older builds.
        let mut cleanup = platform::VisitCleanup::default();
        cleanup.start(&window, &chrome)?;
        cleanup
    };
    keyboard::register(window.id(), Rc::downgrade(&chrome));
    #[cfg(windows)]
    platform::shortcuts(&chrome, proxy.clone())?;
    // Keep any stores from a newer OS intact, but never open their tabs
    // against the default profile on a host that cannot isolate them.
    if !platform::containers(&chrome) {
        if let Some(personal) = model.workspaces.iter().find(|w| w.profile.is_none()) {
            model.switch(personal.id);
        }
    }
    let material = platform::Material::new(&window, &chrome);
    let desk = Rc::new(downloads::Desk::load());
    let popups = Rc::new(popup::Popups::new(desk.clone()));
    #[cfg(target_os = "macos")]
    popups.reserve(|| model.fresh_tab_id());
    Ok(Shell {
        vault: passwords::Vault::default(),
        locker: locker::Locker::default(),
        importer: import::Importer::default(),
        canvas: None,
        popups,
        desk,
        updates: Rc::new(update::Updates::load()),
        polled: Instant::now(),
        settings_source: None,
        parked: HashMap::new(),
        transition: None,
        peek: 0,
        motion: None,
        closed: None,
        unfoldered: None,
        palette: None,
        pages: HashMap::new(),
        coming: Vec::new(),
        snapshots: HashMap::new(),
        #[cfg(windows)]
        visit_cleanup,
        chrome,
        window,
        search: search::Worker::start(&model, &proxy)?,
        proxy,
        model,
        icons: icons::Icons::load(),
        sound: Sound::default(),
        idle: Idle::new(Duration::from_secs(300), memory::hidden_limit()),
        placed: Vec::new(),
        asked: Vec::new(),
        prefs,
        backdrop_stamp: backdrop_folder().and_then(|folder| backdrop::stamp(&folder)),
        chosen: 0,
        material,
        #[cfg(target_os = "macos")]
        offer: None,
        #[cfg(target_os = "macos")]
        trip: None,
        #[cfg(target_os = "macos")]
        brought: None,
        #[cfg(target_os = "macos")]
        safari: safari::Import::load(),
        #[cfg(target_os = "macos")]
        dark: false,
        menu: None,
        // A link comes before the tour, which is there again the next time.
        setup: !prefs.onboarded && startup_url.is_none(),
        startup_url,
        heard: false,
        clearing: None,
        leaving: Arc::default(),
        #[cfg(windows)]
        minimized: false,
    })
}

#[cfg(not(test))]
use floe::profile::active as local_profile;

#[cfg(test)]
fn local_profile() -> std::io::Result<std::sync::Arc<floe::profile::Profile>> {
    use std::sync::{Arc, OnceLock};
    static PROFILE: OnceLock<Arc<floe::profile::Profile>> = OnceLock::new();
    Ok(PROFILE
        .get_or_init(|| Arc::new(floe::profile::Profile::ephemeral().unwrap()))
        .clone())
}

mod profile_recovery;

pub fn run() -> Result<()> {
    trace("main");
    // Not a browser this time, and it opens no profile.
    #[cfg(windows)]
    if update::finish_from_outside() {
        return Ok(());
    }
    let root = backdrop_folder().ok_or("No application storage")?;
    let link = std::env::args()
        .nth(1)
        .and_then(|s| Url::parse(&s).ok())
        .filter(address::viewable);
    let opened = profile_recovery::open(&root, link.as_ref())
        .inspect_err(|e| trace(&format!("profile not opened: {:?}", e.kind())))?;
    let Some((opened, preflight)) = opened else {
        trace("handed over");
        return Ok(());
    };
    let mut profile = Some(opened);
    let unreadable = |e: &std::io::Error| {
        trace(&format!("profile not read: {:?}", e.kind()));
        rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Error)
            .set_title("floe couldn't read your saved tabs")
            .set_description(concat!(
                "Another app may be using the file, or floe may not have access to its folder. ",
                "Nothing was changed. Check the floe profile folder, then try again."
            ))
            .show();
    };
    let (model, prefs) = profile_recovery::load_startup(
        &root,
        profile.as_deref().expect("profile just opened"),
        preflight,
    )
    .inspect_err(|e| {
        if e.kind() != std::io::ErrorKind::Interrupted {
            unreadable(e);
        }
    })?;
    trace("session loaded");
    #[cfg(target_os = "macos")]
    {
        platform::migrate_webkit().inspect_err(|e| unreadable(e))?;
        platform::plain_pictures();
    }
    let shield = Rc::new(shield::Shield::load());
    #[cfg(target_os = "macos")]
    if platform::prepare_rules(&shield).is_err() {
        // The first page tries again, and stays paused if it cannot.
        eprintln!("floe: content rules were not prepared");
    }
    let events = EventLoopBuilder::<Message>::with_user_event().build();
    let startup = link.map(String::from);
    let mut first = new_shell(
        &events,
        events.create_proxy(),
        shield,
        model,
        prefs,
        startup,
    )?;
    if let Some(p) = &profile {
        p.clear_preflight();
    }
    trace("shell prepared");
    let (sender, window) = (events.create_proxy(), first.window.id());
    let leaving = first.leaving.clone();
    let listening = handoff::listen(&root, move |url| {
        !leaving.load(Ordering::Relaxed) && sender.send_event((window, Event::Link(url))).is_ok()
    });
    if listening.is_err() {
        eprintln!("floe: later launches cannot be heard");
    }
    first.launch()?;
    #[cfg(target_os = "macos")]
    let shortcuts = first.proxy.for_window(first.window.id());
    #[cfg(target_os = "macos")]
    platform::shortcuts(&first.chrome, shortcuts.clone())?;
    let updates = first.updates.clone();
    let mut shells = HashMap::from([(first.window.id(), first)]);
    let mut next = Instant::now() + TICK;
    #[cfg_attr(target_os = "macos", allow(unused_variables))]
    events.run(move |event, target, flow| {
        if matches!(event, TaoEvent::LoopDestroyed) {
            locker::end_session();
            shells.clear();
            profile.take();
            updates.leave();
            return;
        }
        if Instant::now() >= next {
            next = Instant::now() + TICK;
            let limit = memory::hidden_limit();
            for shell in shells.values_mut() {
                shell.idle.set_limit(limit);
                shell.expire_passwords(None);
                shell.look_for_update();
                if shell
                    .palette
                    .as_ref()
                    .and_then(|p| p.hidden_since)
                    .is_some_and(|since| since.elapsed() >= Duration::from_secs(30))
                {
                    shell.palette = None;
                }
                // Keep the window reachable even if local chrome fails to initialize.
                if shell.motion.is_none() && shell.transition.is_none() {
                    shell.window.set_visible(true);
                }
                // A long-running document or failed navigation may never signal
                // DOMContentLoaded. Show the runtime's surface on the next tick,
                // once there is a document. Before that the skeleton says more.
                let mut settled = false;
                for Placement { id, .. } in &shell.placed {
                    if let Some(page) = shell.pages.get_mut(id) {
                        match page.revealed {
                            None if page.committed => {
                                if page.reveal(true, false).unwrap_or(false) {
                                    let _ = arriving(&shell.chrome, *id);
                                }
                            }
                            None => {}
                            // Its scripts never ran, so it cannot say so itself.
                            Some(since) if since.elapsed() >= Duration::from_secs(3) => {
                                settled |= page.settle().unwrap_or(false);
                            }
                            Some(_) => {}
                        }
                    }
                }
                // An engine that never answers must not keep the pages away.
                if let Some(late) = (shell.clearing.as_ref())
                    .filter(|c| c.since.elapsed() >= Duration::from_secs(20))
                    .map(|c| c.workspace)
                {
                    let _ = shell.cleared(late, false);
                }
                if shell.sleep_hidden() || settled {
                    let _ = shell.render();
                }
            }
        }
        let now = Instant::now();
        let mut wake = next;
        shells.retain(|_, shell| {
            #[cfg(windows)]
            let cleaning = shell.visit_cleanup.pending(now);
            #[cfg(windows)]
            if cleaning {
                wake = wake.min(now + Duration::from_millis(16));
            }
            if let Some(next) = shell.bury(now) {
                wake = wake.min(next);
            }
            if let Some(next) = shell.hurry(now) {
                wake = wake.min(next);
            }
            if let Some(next) = shell.save_icons(false) {
                wake = wake.min(next);
            }
            if let Some(next) = shell.watch_locker(now) {
                wake = wake.min(next);
            }
            #[cfg(target_os = "macos")]
            if let Some(next) = shell.show_offer(now) {
                wake = wake.min(next);
            }
            if let Some(t) = &mut shell.transition {
                #[cfg(windows)]
                if t.closing && cleaning && now.saturating_duration_since(t.start) >= t.duration {
                    return true;
                }
                if t.advance(now) {
                    if t.closing {
                        return false;
                    }
                    shell.transition = None;
                } else {
                    wake = wake.min(t.next);
                }
            }
            if shell.desk.busy() {
                if now >= shell.polled + downloads::PACE {
                    shell.polled = now;
                    if shell.desk.poll() {
                        let _ = shell.show_downloads();
                    }
                }
                wake = wake.min(shell.polled + downloads::PACE);
            }
            true
        });
        if shells.is_empty() {
            *flow = ControlFlow::Exit;
            return;
        }
        *flow = ControlFlow::WaitUntil(wake);
        #[cfg(windows)]
        if let TaoEvent::WindowEvent {
            window_id, event, ..
        } = &event
        {
            if (shells.values()).any(|s| s.popups.window_event(*window_id, event)) {
                return;
            }
        }
        match event {
            TaoEvent::WindowEvent {
                window_id,
                event: WindowEvent::CloseRequested,
                ..
            }
            | TaoEvent::UserEvent((window_id, Event::Command(Command::CloseWindow))) => {
                // Whoever closes the window calls the import off. macOS quits floe in
                // another way when the switch is turned on, and that import goes on.
                #[cfg(target_os = "macos")]
                if let Some(shell) = shells.get_mut(&window_id) {
                    shell.leave_import();
                }
                if shells.get_mut(&window_id).is_some_and(Shell::request_close) {
                    shells.remove(&window_id);
                }
                *flow = if shells.is_empty() {
                    ControlFlow::Exit
                } else {
                    ControlFlow::Poll
                };
            }
            TaoEvent::UserEvent((_, Event::Command(Command::Quit))) => {
                shells.retain(|_, s| !s.request_close());
                *flow = if shells.is_empty() {
                    ControlFlow::Exit
                } else {
                    ControlFlow::Poll
                };
            }
            // floe can be the default browser. A link from elsewhere goes
            // straight to its page, in the window that was used last.
            #[cfg(target_os = "macos")]
            TaoEvent::Opened { urls } => {
                let last = shortcuts.target.get();
                let id = if shells.contains_key(&last) {
                    Some(last)
                } else {
                    shells.keys().next().copied()
                };
                if let Some(shell) = id.and_then(|id| shells.get_mut(&id)) {
                    for url in urls {
                        if shell.open(Some(url)).is_err() {
                            eprintln!("floe: action failed");
                        }
                    }
                }
            }
            #[cfg(target_os = "macos")]
            TaoEvent::WindowEvent {
                window_id,
                event: WindowEvent::Focused(true),
                ..
            } => shortcuts.target.set(window_id),
            TaoEvent::WindowEvent {
                window_id,
                event: WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. },
                ..
            } => {
                if let Some(shell) = shells.get_mut(&window_id) {
                    #[cfg(windows)]
                    shell.minimize(shell.window.is_minimized());
                    let _ = shell.resized();
                }
            }
            TaoEvent::UserEvent((window_id, event)) => {
                let Some(shell) = shells.get_mut(&window_id) else {
                    return;
                };
                #[cfg(windows)]
                if shell.leaving.load(Ordering::Relaxed) {
                    return;
                }
                if matches!(event, Event::Command(Command::Motion(_))) {
                    *flow = ControlFlow::Poll;
                }
                let saved = matches!(
                    event,
                    Event::Command(Command::Preferences(_) | Command::Choose(..))
                );
                #[cfg(windows)]
                let result = match event {
                    Event::Asked => shell.answer(target),
                    event => shell.handle(event),
                };
                #[cfg(target_os = "macos")]
                let result = {
                    let asked = matches!(event, Event::Command(Command::Palette));
                    let waited = asked || shell.palette_loads();
                    let result = shell.handle(event);
                    // Open, refused or called off: the keys wait for nothing more.
                    if waited && !shell.palette_loads() {
                        platform::release();
                    }
                    shell.tell_menu();
                    result
                };
                if result.is_err() {
                    eprintln!("floe: action failed");
                    let _ = shell
                        .chrome
                        .evaluate_script("window.notice('This action could not be completed.')");
                } else if saved {
                    let prefs = shell.prefs;
                    for (id, other) in shells.iter_mut() {
                        if *id != window_id {
                            let _ = other.adopt(prefs);
                            let _ = other.render();
                        }
                    }
                }
            }
            _ => {}
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clearing_names_one_container_and_nothing_more() {
        assert!(matches!(
            serde_json::from_str::<Command>(r#"{"clearData":3}"#),
            Ok(Command::ClearData(3))
        ));
        for input in [
            r#""clearData""#,
            r#"{"clearData":"all"}"#,
            r#"{"clearData":[1,2]}"#,
        ] {
            assert!(serde_json::from_str::<Command>(input).is_err());
        }
    }

    #[test]
    fn launch_reuses_new_tab_but_preserves_a_restored_split_and_profile() {
        let mut model = Browser::first_run();
        let active = model.current().active;
        assert_eq!(startup_tab(&mut model), active);
        let work = model.add_workspace("Work".into());
        model.switch(work);
        let profile = model.current().profile.unwrap();
        let first = model.new_tab("https://one.example/".into());
        let second = model.new_tab("https://two.example/".into());
        assert!(model.split_tab(first));
        let split = model.panes().to_vec();
        let launch = startup_tab(&mut model);
        assert_eq!(model.panes(), &[launch]);
        assert_eq!(model.current().profile, Some(profile));
        assert_eq!(model.tab(launch).unwrap().url, BLANK);
        assert_eq!(model.tab(first).unwrap().url, "https://one.example/");
        assert_eq!(model.tab(second).unwrap().url, "https://two.example/");
        model.select(second);
        assert_eq!(model.panes(), split);
    }

    #[test]
    fn diagnostic_formatting_omits_url_tokens_and_login_fields() {
        let marker = "private-fixture";
        let link = Url::parse(&format!("https://example.org/?code={marker}")).unwrap();
        for event in [
            Event::Link(Some(link.clone())),
            Event::Command(Command::Go(link.to_string())),
            Event::Title(1, marker.into()),
            Event::Command(Command::Password(passwords::Action::Save(
                marker.into(),
                marker.into(),
            ))),
        ] {
            assert!(!format!("{event:?}").contains(marker));
        }
        assert!(!format!("{:?}", Command::Go(link.to_string())).contains(marker));
    }

    #[test]
    fn widget_code_is_only_in_the_document_with_its_feature() {
        let on = cfg!(feature = "widgets");
        let (html, _) = chrome_document(Face::Window);
        assert!(html.contains(&format!("const WIDGETS={on};")));
        assert!(!html.contains("/*WIDGETS"));
        // One mark from each of widgets.js, canvas.js and widgets.css.
        for code in [
            "const widgets = ",
            "window.receiveCanvas",
            ".widget-option {",
        ] {
            assert_eq!(html.contains(code), on, "{code}");
        }
    }

    #[test]
    fn privileged_commands_require_local_source_and_per_view_channel() {
        let (html, key) = chrome_document(Face::Window);
        let (palette, other) = chrome_document(Face::Palette);
        assert_ne!(key, other);
        assert!(html.contains(&format!(r#"postMessage("{key}:""#)));
        assert!(palette.contains("<body class=palette>"));
        // Only a window that has a page coming holds its own first frame back.
        let (early, early_key) = chrome_document(Face::Early);
        assert_ne!(early_key, key);
        assert_ne!(early_key, other);
        assert!(early.contains(r#"<html data-early inert lang="en""#));
        assert!(early.contains(&format!(r#"postMessage("{early_key}:""#)));
        assert!(!html.contains("<html data-early") && !palette.contains("<html data-early"));
        for html in [&html, &early, &palette] {
            assert!(!html.contains("__FLOE_"));
            let nonce = html
                .split_once("script-src 'nonce-")
                .unwrap()
                .1
                .split_once('\'')
                .unwrap()
                .0;
            assert!(html.contains(&format!(r#"<script nonce="{nonce}">"#)));
            assert!(!html.contains("script-src 'unsafe-inline'"));
            assert!(html.contains(r#"name="referrer" content="no-referrer""#));
        }
        let source = BLANK.parse::<wry::http::Uri>().unwrap().to_string();
        for cmd in [
            r#""settings""#,
            r#"{"canvas":"refresh"}"#,
            r#"{"import":[1,"passwords"]}"#,
            r#"{"vault":"unlock"}"#,
            r#"{"vault":{"fill":["nonce",0]}}"#,
            r#"{"vault":{"editLogin":["nonce",0,"alice"]}}"#,
            r#""downloadList""#,
            r#"{"update":"press"}"#,
            r#"{"suggest":[1,1,1,true,"test"]}"#,
        ] {
            let body = format!("{key}:{cmd}");
            assert!(chrome_command(&source, &body, &key).is_some());
            assert!(chrome_command(&source, &body, &other).is_none());
            assert!(chrome_command(&source, &body, &early_key).is_none());
            assert!(chrome_command(&source, cmd, &key).is_none());
            for untrusted in [
                "https://example.org/",
                "about:blank#x",
                "data:text/html,hello",
                "file:///a",
                "",
            ] {
                assert!(chrome_command(untrusted, &body, &key).is_none());
            }
            assert!(serde_json::from_str::<Observation>(cmd).is_err());
        }
    }

    #[test]
    fn location_observations_cannot_supply_an_address() {
        assert!(matches!(
            serde_json::from_str(r#""location""#),
            Ok(Observation::Location)
        ));
        assert!(
            serde_json::from_str::<Observation>(r#"{"location":"https://example.org"}"#).is_err()
        );
    }

    #[test]
    fn the_tour_may_send_what_it_needs_and_no_more() {
        let read = |sent: &str| serde_json::from_str::<Command>(sent).unwrap();
        for sent in [
            r#""init""#,
            r#""detectBrowsers""#,
            r#"{"seedContainers":[["Work","rust"]]}"#,
            #[cfg(target_os = "macos")]
            r#"{"fromSafari":"import"}"#,
        ] {
            assert!(read(sent).in_setup(), "{sent}");
        }
        for sent in [r#""new""#, r#"{"close":1}"#, r#"{"workspace":1}"#] {
            assert!(!read(sent).in_setup(), "{sent}");
        }
    }

    #[test]
    fn web_content_cannot_request_commands() {
        for input in [
            r#""new""#,
            r#"{"go":"https://example.org"}"#,
            r#"{"close":1}"#,
            r#"{"addFolder":[true,1]}"#,
            r#"{"tile":[[1,2],"top"]}"#,
            r#"{"arrange":[[1,2],1,[],"saved"]}"#,
            r#"{"shelve":[1,{"folder":3}]}"#,
            r#"{"removePin":1}"#,
            r#"{"undoRemoval":1}"#,
            r#"{"deleteFolder":1}"#,
            r#"{"undoFolder":1}"#,
            r#"{"seedContainers":[["Work","rust"]]}"#,
            r#"{"containerMenu":{"x":4,"y":9,"width":44,"height":18,"about":{"pane":1}}}"#,
            r#"{"media":[1,"toggle"]}"#,
        ] {
            assert!(serde_json::from_str::<Observation>(input).is_err());
            assert!(serde_json::from_str::<Command>(input).is_ok());
        }
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn the_safari_handoff_is_chrome_only_and_accepts_no_destination() {
        for (sent, known) in [
            (r#"{"passkeys":true}"#, true),
            (r#"{"passkeys":false}"#, true),
            // The import has no say in the file, the sites or the container.
            (r#"{"fromSafari":"import"}"#, true),
            (r#"{"fromSafari":"allow"}"#, true),
            (r#"{"fromSafari":"stop"}"#, true),
            (r#"{"fromSafari":{"import":"/tmp"}}"#, false),
            (r#"{"fromSafari":{"import":4}}"#, false),
            (r#"{"fromSafari":["import","example.org"]}"#, false),
            (r#""fromSafari""#, false),
            // Nothing in a web view can accept or close the offer.
            (r#"{"safari":4}"#, false),
            (r#"{"dismissPasskeys":4}"#, false),
            (r#"{"passkeys":"https://example.org/"}"#, false),
            (r#"{"safari":"https://example.org/"}"#, false),
            (r#"{"safari":[4,"https://example.org/"]}"#, false),
            (r#"{"safari":{"id":4,"url":"file:///etc/hosts"}}"#, false),
        ] {
            let body = format!("channel:{sent}");
            assert_eq!(
                chrome_command(BLANK, &body, "channel").is_some(),
                known,
                "{sent}"
            );
            // Not from a page, and not without the key of this window.
            assert!(chrome_command("https://auth.openai.com/", &body, "channel").is_none());
            assert!(chrome_command(BLANK, &body, "other").is_none());
            assert!(serde_json::from_str::<Observation>(sent).is_err(), "{sent}");
        }
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn a_page_that_wants_a_passkey_can_say_nothing_else() {
        assert!(matches!(
            serde_json::from_str(r#""passkey""#),
            Ok(Observation::Passkey)
        ));
        for more in [
            r#"{"passkey":"https://example.org/"}"#,
            r#"{"passkey":{"challenge":[1,2]}}"#,
            r#"{"passkey":true}"#,
        ] {
            assert!(serde_json::from_str::<Observation>(more).is_err(), "{more}");
        }
    }

    #[test]
    fn only_the_chrome_can_touch_files() {
        for input in [
            r#"{"vault":"unlock"}"#,
            r#"{"vault":{"reveal":["list",0]}}"#,
            r#"{"vault":{"copy":["list",0,"password"]}}"#,
            r#"{"vault":{"delete":["list",0]}}"#,
            r#"{"vault":{"editLogin":["list",0,"alice"]}}"#,
            r#"{"vault":{"fill":["offer",0]}}"#,
            r#""detectBrowsers""#,
            r#"{"import":[1,{"browser":{"index":0,"bookmarks":true,"history":false}}]}"#,
            r#"{"import":[1,"passwords"]}"#,
            r#"{"suggest":[1,1,1,true,"example"]}"#,
            r#"{"download":["open",3]}"#,
            r#"{"download":["show",3]}"#,
            r#"{"download":["cancel",3]}"#,
            r#""clearDownloads""#,
            r#""downloadList""#,
            r#"{"downloadMenu":{"x":4,"y":50,"width":32}}"#,
        ] {
            assert!(serde_json::from_str::<Observation>(input).is_err());
            assert!(serde_json::from_str::<Command>(input).is_ok(), "{input}");
        }
        // An id, never a path.
        assert!(serde_json::from_str::<Command>(r#"{"download":["open","C:/a"]}"#).is_err());
    }

    #[test]
    fn placements_name_their_tab() {
        let Ok(Command::Layout(next)) = serde_json::from_str(
            r#"{"layout":[{"id":7,"x":54,"y":-3,"width":900,"height":600,"clip":[184,0,0,8]}]}"#,
        ) else {
            panic!("layout did not parse");
        };
        assert_eq!((next[0].id, next[0].bounds.y), (7, -3));
        assert_eq!(next[0].bounds.clip, [184, 0, 0, 8]);
        assert!(matches!(
            serde_json::from_str(r#"{"layout":[]}"#),
            Ok(Command::Layout(none)) if none.is_empty()
        ));
    }

    #[test]
    fn a_moving_page_names_its_final_size() {
        let Ok(Command::Layout(next)) = serde_json::from_str(
            r#"{"layout":[{"id":3,"x":0,"y":0,"width":1220,"height":800,"goal":[964,800,0.5]},{"id":4,"x":0,"y":0,"width":9,"height":9}]}"#,
        ) else {
            panic!("layout did not parse");
        };
        assert_eq!(next[0].goal, Some([964., 800., 0.5]));
        assert_eq!(next[1].goal, None);
        assert!(matches!(
            serde_json::from_str(r#"{"slab":[8,8,648,260,16,1]}"#),
            Ok(Command::Slab([8., _, _, _, 16., 1.]))
        ));
    }

    #[test]
    fn a_page_goes_along_when_the_window_changes_its_size() {
        // A split at 32%, 256 px beside a sidebar and 8 px from the other edges.
        let Ok(Command::Layout(next)) = serde_json::from_str(
            r#"{"layout":[
                {"id":1,"x":256,"y":8,"width":264,"height":784,"span":[1100,800,0,0,0.32,1]},
                {"id":2,"x":528,"y":8,"width":564,"height":784,"span":[1100,800,0.32,0,1,1],"goal":[564,784,0.5]},
                {"id":3,"x":256,"y":8,"width":836,"height":784,"clip":[836,0,0,784],"span":[1100,800,0,0,1,1]},
                {"id":4,"x":256,"y":8,"width":836,"height":784}]}"#,
        ) else {
            panic!("layout did not parse");
        };
        let at = |p: Placement| {
            let b = p.bounds;
            (b.x, b.y, b.width, b.height)
        };
        let [left, right, shut, plain] = next[..] else {
            panic!("four pages")
        };
        for (w, h) in [(900., 700.), (1400., 1000.)] {
            let (a, b) = (left.follow(w, h), right.follow(w, h));
            // The outer edges keep their distance, and so do the two in the middle.
            assert_eq!((a.bounds.x, a.bounds.y), (256, 8));
            assert_eq!(b.bounds.x + b.bounds.width as i32, w as i32 - 8);
            assert_eq!(b.bounds.y + b.bounds.height as i32, h as i32 - 8);
            assert_eq!(b.bounds.x - (a.bounds.x + a.bounds.width as i32), 8);
            let goal = b.goal.unwrap();
            assert!((goal[0] - f64::from(b.bounds.width)).abs() <= 1.);
            assert_eq!(goal[2], 0.5);
            let gone = shut.follow(w, h).bounds;
            assert_eq!(gone.clip[0], gone.width);
            assert_eq!(at(plain.follow(w, h)), at(plain));
        }
        // What the chrome worked out for this very window is taken as it is.
        assert_eq!(at(right.follow(1100., 800.)), at(right));
        assert_eq!(at(right.follow(1100.8, 799.2)), at(right));
        // Always from what was asked for, so nothing adds up along the way.
        let (mut w, mut last) = (1100., right);
        while w > 700. {
            w -= 7.;
            last = right.follow(w, 800.);
        }
        assert_eq!(last.bounds.x + last.bounds.width as i32, w as i32 - 8);
        // Smaller than the space around it, a page still has a size.
        assert_eq!(left.follow(10., 3.).bounds.height, 1);
    }

    #[test]
    fn the_chrome_knows_every_place_a_pane_can_take() {
        let table = tiles();
        let table: serde_json::Value =
            serde_json::from_str(table.strip_prefix("window.TILES=").unwrap()).unwrap();
        for shape in Shape::ALL {
            let own = &table[json!(shape).as_str().unwrap()];
            for count in 1..=MAX_PANES {
                assert_eq!(own["slots"][count], json!(layout::slots(shape, count)));
            }
        }
        assert_eq!(table["bottom"]["pair"], "top");
        assert_eq!(table["right"]["order"], json!([0, 2, 3, 1]));
    }

    #[test]
    fn a_page_reports_its_arrival_and_nothing_more() {
        for message in [r#"{"interactive":true}"#, r#""painted""#, r#""settled""#] {
            assert!(serde_json::from_str::<Observation>(message).is_ok());
            assert!(serde_json::from_str::<Command>(message).is_err());
        }
        // It is a function in brackets, called with the offset to restore.
        assert!(ARRIVE.starts_with("((y, carried) =>") && ARRIVE.trim_end().ends_with("})"));
    }

    #[test]
    fn the_mini_player_names_its_tab_and_its_button() {
        for (text, action) in [
            ("toggle", Media::Toggle),
            ("next", Media::Next),
            ("mute", Media::Mute),
        ] {
            assert!(matches!(
                serde_json::from_str(&format!(r#"{{"media":[7,"{text}"]}}"#)),
                Ok(Command::Media(7, got)) if got == action
            ));
        }
        assert!(serde_json::from_str::<Command>(r#"{"media":[7,"alert(1)"]}"#).is_err());
    }

    #[test]
    fn primary_shortcuts_ignore_case() {
        assert!(matches!(shortcut('w'), Some(Command::CloseActive)));
        assert!(matches!(shortcut('W'), Some(Command::CloseActive)));
        assert!(matches!(shortcut('k'), Some(Command::Palette)));
        assert!(matches!(shortcut('L'), Some(Command::Address)));
        assert!(matches!(shortcut('q'), Some(Command::Quit)));
        assert!(matches!(shortcut('d'), Some(Command::Split)));
        assert!(matches!(shortcut('j'), Some(Command::Downloads)));
        assert!(matches!(shortcut('['), Some(Command::Back)));
        assert!(matches!(shortcut(']'), Some(Command::Forward)));
        assert!(matches!(shortcut('+'), Some(Command::Zoom(1))));
        assert!(matches!(shortcut('='), Some(Command::Zoom(1))));
        assert!(matches!(shortcut('-'), Some(Command::Zoom(-1))));
        assert!(matches!(shortcut('0'), Some(Command::Zoom(0))));
        assert!(shortcut('V').is_none());
    }
}
