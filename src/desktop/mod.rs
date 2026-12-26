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

mod session;
use floe::{
    address,
    filter::Filter,
    idle::Idle,
    layout,
    model::{Browser, TabId, MAX_PANES},
    preferences::{self, Preferences},
};
use serde::Deserialize;
use serde_json::json;
use std::{
    cell::Cell,
    collections::HashMap,
    rc::Rc,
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
    sender: EventLoopProxy<Message>,
    target: Rc<Cell<WindowId>>,
}
impl Proxy {
    fn for_window(&self, id: WindowId) -> Self {
        Self {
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
const TICK: Duration = Duration::from_secs(5);

fn trace(message: &str) {
    if std::env::var_os("FLOE_DIAGNOSTICS").is_some() {
        eprintln!("floe: {message}");
    }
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

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Command {
    Init,
    DarkMode(bool),
    ShowPalette,
    Dismiss,
    New,
    Close(TabId),
    CloseActive,
    Select(TabId),
    Pin(TabId),
    Split,
    Workspace(u64),
    AddWorkspace(String),
    Go(String),
    Back,
    Forward,
    Reload,
    Address,
    Palette,
    Sidebar,
    Layout([Bounds; MAX_PANES]),
    DropTab(TabId),
    DragStart,
    Settings,
    Preferences(Preferences),
    Replay,
    Glass(bool),
    ContainerMenu(i32),
    CreateContainer,
    MoveTab(TabId, u64),
    EditContainer(u64, String, String),
    DeleteContainer(u64),
    Move,
    Resize(String),
    Minimize,
    Maximize,
    CloseWindow,
}

fn shortcut(c: char) -> Option<Command> {
    Some(match c.to_ascii_uppercase() {
        ',' => Command::Settings,
        'K' => Command::Palette,
        'L' => Command::Address,
        'T' => Command::New,
        'W' => Command::CloseActive,
        'R' => Command::Reload,
        'S' => Command::Sidebar,
        _ => return None,
    })
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Observation {
    Focus,
    Interactive,
    Dirty,
    Playing(bool),
    Scroll(u32),
}

#[derive(Debug)]
enum Event {
    Command(Command),
    Ready(TabId, bool),
    Page(TabId, Observation),
    Title(TabId, String),
    Loaded(TabId, bool),
    #[cfg(target_os = "macos")]
    DeleteFailed,
}

#[derive(Debug, Default, Copy, Clone, Deserialize)]
struct Bounds {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
    #[serde(default)]
    clip: [u32; 4],
}
impl Bounds {
    fn rect(self) -> Rect {
        Rect {
            position: LogicalPosition::new(self.x, self.y).into(),
            size: LogicalSize::new(self.width.max(1), self.height.max(1)).into(),
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Snapshot {
    scroll: u32,
}

struct Page {
    frame: platform::Frame,
    #[cfg(target_os = "macos")]
    route: Proxy,
    view: WebView,
    ready: bool,
    revealed: bool,
    dirty: bool,
    playing: bool,
    scroll: u32,
    restore: Option<Snapshot>,
}

impl Page {
    fn reveal(&mut self, visible: bool) -> Result<()> {
        if !self.revealed {
            self.frame.show(&self.view, visible)?;
            self.revealed = true;
        }
        Ok(())
    }
}

struct Shell {
    palette: Option<WebView>,
    pages: HashMap<TabId, Page>,
    snapshots: HashMap<TabId, Snapshot>,
    chrome: WebView,
    window: Window,
    proxy: Proxy,
    model: Browser,
    idle: Idle,
    filter: Rc<Filter>,
    bounds: [Bounds; MAX_PANES],
    setup: bool,
    prefs: Preferences,
    menu_x: Option<i32>,
    material: Option<platform::Material>,
    detached: bool,
    startup_url: Option<String>,
}

impl Shell {
    fn visible(&self) -> &[TabId] {
        self.model.panes()
    }

    fn create(&self, id: TabId, bounds: Bounds) -> Result<Page> {
        let route = self.proxy.for_window(self.window.id());
        let title = route.clone();
        let load = route.clone();
        let page = route.clone();
        let builder = WebViewBuilder::new()
            .with_bounds(bounds.rect())
            .with_visible(false)
            .with_focused(false)
            .with_navigation_handler(|url| {
                url == BLANK || Url::parse(&url).is_ok_and(|u| address::permitted(&u))
            })
            .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
            .with_download_started_handler(|_, _| false)
            .with_document_title_changed_handler(move |s| {
                let _ = title.send_event(Event::Title(id, s.chars().take(180).collect()));
            })
            .with_on_page_load_handler(move |phase, _| {
                let _ =
                    load.send_event(Event::Loaded(id, matches!(phase, PageLoadEvent::Finished)));
            })
            .with_initialization_script(include_str!("observe.js"))
            .with_ipc_handler(move |request| {
                let body = request.body();
                if body.len() <= 80 {
                    if let Ok(event) = serde_json::from_str::<Observation>(body) {
                        let _ = page.send_event(Event::Page(id, event));
                    }
                }
            });
        #[cfg(windows)]
        let builder = {
            use wry::{WebViewBuilderExtWindows, WebViewExtWindows};
            builder.with_environment(self.chrome.environment())
        };
        let builder = if let Some(profile) = self.model.current().profile {
            if !platform::containers(&self.chrome) {
                return Err("Isolated profiles unavailable".into());
            }
            #[cfg(windows)]
            {
                use wry::WebViewBuilderExtWindows;
                builder.with_profile_name(platform::profile_name(profile))
            }
            #[cfg(target_os = "macos")]
            {
                use wry::WebViewBuilderExtDarwin;
                builder.with_data_store_identifier(profile)
            }
        } else {
            builder
        };
        let view = builder.build_as_child(&self.window)?;
        platform::install(&view, self.filter.clone(), route.clone(), id)?;
        Ok(Page {
            frame: platform::Frame::new(&view)?,
            #[cfg(target_os = "macos")]
            route,
            view,
            ready: false,
            revealed: false,
            dirty: false,
            playing: false,
            scroll: 0,
            restore: self.snapshots.get(&id).copied(),
        })
    }

    fn layout(&self) -> Result<()> {
        for (pane, id) in self.visible().iter().enumerate() {
            if let Some(page) = self.pages.get(id) {
                page.frame
                    .place(&page.view, self.bounds[pane], self.window.scale_factor())?;
            }
        }
        Ok(())
    }

    fn sleep_hidden(&mut self) -> bool {
        let visible = self.visible().to_vec();
        let live: Vec<_> = self.pages.keys().copied().collect();
        let protected: Vec<_> = self
            .pages
            .iter()
            .filter(|(_, p)| p.playing || p.dirty || !p.ready)
            .map(|(&id, _)| id)
            .collect();
        let stale = self
            .idle
            .reconcile(Instant::now(), &live, &visible, &protected);
        for id in &stale {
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
        !stale.is_empty()
    }

    fn persist(&self) -> Result<()> {
        if !self.detached {
            if let Err(err) = session::save(&self.model) {
                eprintln!("floe: session save failed: {err}");
                self.chrome
                    .evaluate_script("window.notice('Session changes could not be saved.')")?;
            }
        }
        Ok(())
    }

    fn sync(&mut self) -> Result<()> {
        self.persist()?;
        self.pages.retain(|id, _| self.model.tab(*id).is_some());
        self.snapshots.retain(|id, _| self.model.tab(*id).is_some());
        let visible = self.visible().to_vec();
        for (id, page) in &self.pages {
            page.frame.show(
                &page.view,
                page.revealed && !self.setup && visible.contains(id),
            )?;
        }
        self.sleep_hidden();
        for (pane, id) in visible.into_iter().enumerate() {
            if self.setup {
                break;
            }
            if !self.pages.contains_key(&id)
                && self
                    .model
                    .tab(id)
                    .is_some_and(|t| t.url != BLANK && t.url != SETTINGS)
            {
                let page = self.create(id, self.bounds[pane])?;
                self.pages.insert(id, page);
                self.snapshots.remove(&id);
            }
        }
        self.layout()?;
        self.render()
    }

    fn state(&self) -> serde_json::Value {
        let ws = self.model.current();
        let supported = platform::containers(&self.chrome);
        json!({
            "current": ws.id, "active": ws.active, "panes": self.visible(),
            "slots": layout::slots(self.visible().len()),
            "setup": self.setup, "prefs":self.prefs,
            "material":self.material.is_some(),"containers":supported && !self.detached,
            "detached":self.detached, "menu":self.menu_x.is_some(),
            "mac": cfg!(target_os="macos"),
            "maximized": self.window.is_maximized(),
            "spaces": self.model.workspaces.iter().filter(|s|supported || s.profile.is_none()).map(|s| json!([s.id, s.name, s.color])).collect::<Vec<_>>(),
            "tabs": ws.tabs.iter().map(|t| json!({
                "id": t.id, "title": t.title, "url": t.url, "pinned": t.pinned,
                "asleep": !self.pages.contains_key(&t.id) && t.url!=BLANK && t.url!=SETTINGS
            })).collect::<Vec<_>>(),
        })
    }

    fn render(&self) -> Result<()> {
        let state = self.state();
        self.chrome
            .evaluate_script(&format!("window.render({state})"))?;
        Ok(())
    }

    fn palette_bounds(&self) -> Rect {
        let size = self
            .window
            .inner_size()
            .to_logical::<i32>(self.window.scale_factor());
        if let Some(x) = self.menu_x {
            return Bounds {
                x: x.clamp(0, (size.width - 264).max(0)),
                y: 44,
                width: 264,
                height: (size.height - 48).clamp(1, 436) as u32,
                ..Default::default()
            }
            .rect();
        }
        Bounds {
            x: (size.width - 520).max(0) / 2,
            y: (size.height - 292) / 2,
            width: size.width.clamp(1, 520) as u32,
            clip: [0; 4],
            height: 292,
        }
        .rect()
    }

    fn open_palette(&mut self) -> Result<()> {
        // Page views are native siblings. A temporary child can float over
        // all panes without hiding them or changing their scroll positions.
        if self.palette.is_none() {
            let builder = chrome_builder(WebViewBuilder::new(), self.proxy.clone(), true)
                .with_bounds(self.palette_bounds())
                .with_transparent(true);
            #[cfg(windows)]
            let builder = {
                use wry::{WebViewBuilderExtWindows, WebViewExtWindows};
                builder.with_environment(self.chrome.environment())
            };
            let view = builder.build_as_child(&self.window)?;
            #[cfg(windows)]
            platform::shortcuts(&view, self.proxy.clone())?;
            self.palette = Some(view);
        }
        Ok(())
    }

    fn command(&mut self, command: Command) -> Result<()> {
        if self.setup
            && !matches!(
                command,
                Command::Layout(_)
                    | Command::Init
                    | Command::DarkMode(_)
                    | Command::Go(_)
                    | Command::Preferences(_)
                    | Command::Glass(_)
                    | Command::Move
                    | Command::Resize(_)
                    | Command::Minimize
                    | Command::Maximize
                    | Command::CloseWindow
            )
        {
            return Ok(());
        }
        let active = self.model.current().active;
        if !matches!(
            command,
            Command::Layout(_)
                | Command::ShowPalette
                | Command::Palette
                | Command::DarkMode(_)
                | Command::Glass(_)
        ) {
            self.palette.take();
            self.menu_x = None;
        }
        match command {
            Command::Layout(rects) => {
                self.bounds = rects;
                let result = self.layout();
                self.chrome.evaluate_script("window.placed()")?;
                if let Some(view) = &self.palette {
                    view.set_bounds(self.palette_bounds())?;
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
                self.sync()?;
                if let Some(url) = self.startup_url.take() {
                    if self.model.tab(active).is_some_and(|tab| tab.url != BLANK) {
                        self.model.new_tab(BLANK.into());
                    }
                    self.command(Command::Go(url))?;
                }
            }
            Command::Glass(enabled) => {
                if let Some(material) = &self.material {
                    material.set(enabled);
                }
            }
            Command::Settings => {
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
            Command::Replay => {
                self.setup = true;
                self.sync()?;
            }
            Command::Preferences(prefs) => {
                let path = preferences::path().ok_or("No preferences directory")?;
                preferences::save(&path, prefs)?;
                self.prefs = prefs;
                if self.setup && prefs.onboarded {
                    self.setup = false;
                    if self.model.tab(active).is_some_and(|t| t.url == SETTINGS) {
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
            Command::ContainerMenu(x) => {
                self.menu_x = Some(x);
                self.open_palette()?;
            }
            Command::MoveTab(id, workspace) => {
                if self.model.move_tab(id, workspace) {
                    self.sync()?;
                }
            }
            Command::EditContainer(id, name, color) => {
                let name = name.trim();
                if !self.detached
                    && !name.is_empty()
                    && floe::model::COLORS.contains(&color.as_str())
                {
                    if let Some(ws) = self.model.workspaces.iter_mut().find(|w| w.id == id) {
                        ws.name = name.chars().take(40).collect();
                        ws.color = color;
                        self.sync()?;
                    }
                }
            }
            Command::DeleteContainer(id) => {
                if !self.detached && platform::containers(&self.chrome) {
                    if let Some(ws) = self
                        .model
                        .workspaces
                        .iter()
                        .find(|w| w.id == id && w.profile.is_some())
                    {
                        let profile = ws.profile.unwrap();
                        for tab in &ws.tabs {
                            self.pages.remove(&tab.id);
                        }
                        platform::delete_store(
                            &self.window,
                            &self.chrome,
                            profile,
                            self.proxy.clone(),
                        )?;
                        self.model.remove_workspace(id);
                        self.sync()?;
                    }
                }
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
            Command::CloseWindow => {}
            Command::DragStart =>
            {
                #[cfg(target_os = "macos")]
                if floe::wield::enabled() {
                    self.chrome.evaluate_script("window.previewWindow()")?;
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
            Command::Palette => self.open_palette()?,
            Command::ShowPalette => {
                if let Some(view) = &self.palette {
                    view.focus()?;
                    view.evaluate_script(&format!("window.render({})", self.state()))?;
                }
            }
            Command::Dismiss => {}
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
                        _ => p.view.reload()?,
                    }
                }
            }
            Command::Go(text) => {
                let Some(url) = address::resolve(&text) else {
                    self.chrome.evaluate_script("window.invalidAddress()")?;
                    return Ok(());
                };
                if let Some(tab) = self.model.tab_mut(active) {
                    tab.title = url.host_str().unwrap_or_default().into();
                    tab.url = url.to_string();
                }
                if let Some(p) = self.pages.get_mut(&active) {
                    p.restore = None;
                    if p.ready {
                        p.view.load_url(url.as_str())?;
                    }
                }
                self.sync()?;
            }
            Command::New => {
                self.model.new_tab(BLANK.into());
                self.sync()?;
                self.command(Command::Address)?;
            }
            Command::CloseActive => return self.command(Command::Close(active)),
            Command::Close(id) => {
                self.model.close(id);
                self.sync()?;
            }
            Command::Select(id) => {
                self.model.select(id);
                self.sync()?;
            }
            Command::Pin(id) => {
                self.model.toggle_pin(id);
                self.persist()?;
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
            Command::AddWorkspace(name) => {
                let name = name.trim();
                if !self.detached && platform::containers(&self.chrome) && !name.is_empty() {
                    let id = self.model.add_workspace(name.chars().take(40).collect());
                    self.model.switch(id);
                    self.sync()?;
                }
            }
        }
        Ok(())
    }

    fn handle(&mut self, event: Event) -> Result<()> {
        let id = match event {
            Event::Command(action) => return self.command(action),
            #[cfg(target_os = "macos")]
            Event::DeleteFailed => {
                return Ok(self
                    .chrome
                    .evaluate_script("window.notice('WebKit could not erase all site data.')")?)
            }
            Event::Ready(id, _)
            | Event::Page(id, _)
            | Event::Title(id, _)
            | Event::Loaded(id, _) => id,
        };
        let visible = self.visible().contains(&id);
        let focused = self.model.current().active == id;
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
                page.view.load_url(&tab.url)?;
            }
            Event::Ready(_, false) => {
                trace("content rule compilation failed");
                self.pages.remove(&id);
                self.chrome.evaluate_script(
                    "window.notice('Could not enable content blocking. Page paused.')",
                )?;
            }
            Event::Page(_, Observation::Focus) if visible && !focused => {
                self.model.select(id);
                self.persist()?;
                self.render()?;
            }
            Event::Page(_, Observation::Interactive) if page.ready => {
                page.reveal(visible && !self.setup)?;
            }
            Event::Page(_, Observation::Dirty) => page.dirty = true,
            Event::Page(_, Observation::Playing(playing)) => page.playing = playing,
            Event::Page(_, Observation::Scroll(y)) => page.scroll = y,
            Event::Title(_, title) if page.ready && !title.is_empty() => {
                tab.title = title;
                self.persist()?;
                if visible {
                    self.render()?;
                }
            }
            Event::Loaded(_, finished) if page.ready => {
                let url = page.view.url()?;
                if !Url::parse(&url).is_ok_and(|u| address::permitted(&u)) {
                    return Ok(());
                }
                tab.url = url;
                if finished {
                    trace("page load finished");
                    page.reveal(visible && !self.setup)?;
                    if let Some(snapshot) = page.restore.take() {
                        page.view
                            .evaluate_script(&format!("scrollTo(0,{})", snapshot.scroll))?;
                    }
                } else {
                    page.scroll = 0;
                    page.playing = false;
                    page.dirty = false;
                }
                if finished {
                    self.persist()?;
                }
                if visible {
                    self.render()?;
                }
            }
            _ => {}
        }
        Ok(())
    }
}

fn chrome_builder(
    builder: WebViewBuilder<'_>,
    commands: Proxy,
    palette: bool,
) -> WebViewBuilder<'_> {
    let html = include_str!(concat!(env!("OUT_DIR"), "/chrome.html"))
        .replace(
            "<body>",
            if palette {
                "<body class=palette>"
            } else {
                "<body>"
            },
        )
        .replace(
            "/*STYLE*/",
            concat!(
                include_str!("tokens.css"),
                include_str!("motion.css"),
                include_str!("screens.css"),
                include_str!("chrome.css")
            ),
        )
        .replace(
            "/*SCRIPT*/",
            concat!(
                "const THEMES=",
                include_str!("tokens.json"),
                ";const P=",
                include_str!("../../assets/logo-paths.json"),
                ";const COLORS=",
                include_str!("containers.json"),
                ";\n",
                include_str!("floe-motion.js"),
                "\n",
                include_str!("motion.js"),
                "\n",
                include_str!("screens.js"),
                "\n",
                include_str!("chrome.js"),
                "\n",
                include_str!("layout.js")
            ),
        );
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
        .with_ipc_handler(move |request| {
            if let Ok(action) = serde_json::from_str::<Command>(request.body()) {
                let _ = commands.send_event(Event::Command(action));
            }
        })
}

fn new_shell(
    target: &EventLoopWindowTarget<Message>,
    sender: EventLoopProxy<Message>,
    mut model: Browser,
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

    let proxy = Proxy {
        sender,
        target: Rc::new(Cell::new(window.id())),
    };
    #[cfg(windows)]
    let mut context = wry::WebContext::new(platform::profile_directory());
    #[cfg(windows)]
    let builder = WebViewBuilder::new_with_web_context(&mut context);
    #[cfg(target_os = "macos")]
    let builder = WebViewBuilder::new();
    let chrome = chrome_builder(builder, proxy.clone(), false)
        .with_transparent(true)
        .with_bounds(window_bounds(&window))
        .build_as_child(&window)?;
    #[cfg(windows)]
    platform::shortcuts(&chrome, proxy.clone())?;
    let prefs = preferences::path()
        .map(|path| preferences::load_current(&path))
        .unwrap_or_default();
    // Keep any stores from a newer OS intact, but never open their tabs
    // against the default profile on a host that cannot isolate them.
    if !platform::containers(&chrome) {
        if let Some(personal) = model.workspaces.iter().find(|w| w.profile.is_none()) {
            model.switch(personal.id);
        }
    }
    let material = platform::Material::new(&window, &chrome);
    Ok(Shell {
        palette: None,
        pages: HashMap::new(),
        snapshots: HashMap::new(),
        chrome,
        window,
        proxy,
        model,
        filter: Rc::new(Filter::default()),
        idle: Idle::new(Duration::from_secs(120), 2),
        bounds: [Bounds::default(); MAX_PANES],
        prefs,
        material,
        detached: false,
        menu_x: None,
        setup: !prefs.onboarded,
        startup_url,
    })
}

#[cfg(target_os = "macos")]
fn detach(source: &mut Shell, id: TabId, target: &EventLoopWindowTarget<Message>) -> Result<Shell> {
    let tab = source
        .model
        .current()
        .tabs
        .iter()
        .find(|t| t.id == id)
        .ok_or("Unknown tab")?
        .clone();
    let mut child = new_shell(
        target,
        source.proxy.sender.clone(),
        Browser::from_tab(tab),
        None,
    )?;
    child.detached = true;
    child.setup = false;
    let ws = &mut child.model.workspaces[0];
    ws.profile = source.model.current().profile;
    ws.name = source.model.current().name.clone();
    ws.color = source.model.current().color.clone();
    // Move the live WKWebView itself, including unsaved form state and history.
    if let Some(page) = source.pages.get(&id) {
        page.frame.transfer(&child.chrome)?;
        page.route.target.set(child.window.id());
    }
    if let Some(page) = source.pages.remove(&id) {
        child.pages.insert(id, page);
    }
    if let Some(snapshot) = source.snapshots.remove(&id) {
        child.snapshots.insert(id, snapshot);
    }
    if !source.model.tab(id).is_some_and(|t| t.pinned) {
        source.model.close(id);
    } else if source.model.panes().contains(&id) {
        source.model.new_tab(BLANK.into());
    }
    if let Err(e) = source.sync() {
        eprintln!("Could not refresh source window: {e}");
    }
    trace("transferred tab to native window for Wield");
    Ok(child)
}

pub fn run() -> Result<()> {
    #[cfg(target_os = "macos")]
    platform::migrate_webkit()?;
    let events = EventLoopBuilder::<Message>::with_user_event().build();
    let startup = std::env::args()
        .nth(1)
        .and_then(|s| Url::parse(&s).ok())
        .filter(address::permitted)
        .map(String::from);
    let first = new_shell(&events, events.create_proxy(), session::load()?, startup)?;
    #[cfg(target_os = "macos")]
    let shortcuts = first.proxy.for_window(first.window.id());
    #[cfg(target_os = "macos")]
    platform::shortcuts(&first.chrome, shortcuts.clone())?;
    first.window.set_visible(true);
    first.chrome.focus()?;
    let mut shells = HashMap::from([(first.window.id(), first)]);
    let mut next = Instant::now() + TICK;
    events.run(move |event, _target, flow| {
        if Instant::now() >= next {
            next = Instant::now() + TICK;
            for shell in shells.values_mut() {
                // A long-running document or failed navigation may never signal
                // DOMContentLoaded. Show the runtime's surface on the next tick.
                if !shell.setup {
                    for id in shell.model.panes() {
                        if let Some(page) = shell.pages.get_mut(id) {
                            let _ = page.reveal(true);
                        }
                    }
                }
                if shell.sleep_hidden() {
                    let _ = shell.render();
                }
            }
        }
        *flow = ControlFlow::WaitUntil(next);
        match event {
            TaoEvent::WindowEvent {
                window_id,
                event: WindowEvent::CloseRequested,
                ..
            }
            | TaoEvent::UserEvent((window_id, Event::Command(Command::CloseWindow))) => {
                shells.remove(&window_id);
                if shells.is_empty() {
                    *flow = ControlFlow::Exit;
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
                if let Some(shell) = shells.get(&window_id) {
                    let _ = shell.chrome.set_bounds(window_bounds(&shell.window));
                    let script = format!("window.maximized?.({})", shell.window.is_maximized());
                    let _ = shell.chrome.evaluate_script(&script);
                }
            }
            TaoEvent::UserEvent((window_id, event)) => {
                #[cfg(target_os = "macos")]
                let at_cap = shells.len() >= MAX_PANES;
                if let Event::Command(Command::DeleteContainer(id)) = event {
                    if let Some(owner) = shells.get(&window_id) {
                        let profile = owner
                            .model
                            .workspaces
                            .iter()
                            .find(|w| w.id == id)
                            .and_then(|w| w.profile);
                        if shells
                            .values()
                            .any(|s| s.detached && s.model.current().profile == profile)
                        {
                            let _ = owner.chrome.evaluate_script(
                                "window.notice('Close this container’s other windows first.')",
                            );
                            return;
                        }
                    }
                }
                let Some(shell) = shells.get_mut(&window_id) else {
                    return;
                };
                #[cfg(target_os = "macos")]
                if let Event::Command(Command::DropTab(id)) = event {
                    if !shell.setup && floe::wield::enabled() {
                        if at_cap {
                            let _ = shell.chrome.evaluate_script(
                                "window.notice('Four windows are open. Close one to split again.')",
                            );
                            return;
                        }
                        match detach(shell, id, _target) {
                            Ok(child) => {
                                child.window.set_visible(true);
                                let _ = child.chrome.focus();
                                shells.insert(child.window.id(), child);
                                return;
                            }
                            Err(error) => eprintln!("floe: {error}. Using in-window split."),
                        }
                    }
                }
                let saved = matches!(event, Event::Command(Command::Preferences(_)));
                if let Err(error) = shell.handle(event) {
                    eprintln!("floe: {error}");
                    let _ = shell
                        .chrome
                        .evaluate_script("window.notice('This action could not be completed.')");
                } else if saved {
                    let prefs = shell.prefs;
                    for (id, other) in shells.iter_mut() {
                        if *id != window_id {
                            other.prefs = prefs;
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
    fn web_content_cannot_request_commands() {
        for input in [
            r#""new""#,
            r#"{"go":"https://example.org"}"#,
            r#"{"close":1}"#,
        ] {
            assert!(serde_json::from_str::<Observation>(input).is_err());
            assert!(serde_json::from_str::<Command>(input).is_ok());
        }
    }

    #[test]
    fn primary_shortcuts_ignore_case() {
        assert!(matches!(shortcut('k'), Some(Command::Palette)));
        assert!(matches!(shortcut('L'), Some(Command::Address)));
        assert!(shortcut('V').is_none());
    }
}
