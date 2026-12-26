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

use drift_browser::{
    address,
    filter::Filter,
    idle::Idle,
    model::{Browser, TabId},
};
use serde::Deserialize;
use serde_json::json;
use std::{
    collections::HashMap,
    rc::Rc,
    time::{Duration, Instant},
};
use tao::{
    event::{Event as TaoEvent, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy},
    window::{Window, WindowBuilder},
};
use url::Url;
use wry::{
    dpi::{LogicalPosition, LogicalSize},
    NewWindowResponse, PageLoadEvent, Rect, WebView, WebViewBuilder,
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
type Proxy = EventLoopProxy<Event>;
const BLANK: &str = "about:blank";
const TICK: Duration = Duration::from_secs(5);

fn trace(message: &str) {
    if std::env::var_os("DRIFT_DIAGNOSTICS").is_some() {
        eprintln!("Drift: {message}");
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
    Layout([Bounds; 2]),
}

fn shortcut(c: char) -> Option<Command> {
    Some(match c.to_ascii_uppercase() {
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
}

#[derive(Debug, Default, Copy, Clone, Deserialize)]
struct Bounds {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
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
    view: WebView,
    ready: bool,
    dirty: bool,
    playing: bool,
    scroll: u32,
    restore: Option<Snapshot>,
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
    bounds: [Bounds; 2],
}

impl Shell {
    fn visible(&self) -> [Option<TabId>; 2] {
        let (left, right) = self.model.panes();
        [Some(left), right]
    }

    fn create(&self, id: TabId, bounds: Bounds) -> Result<Page> {
        let title = self.proxy.clone();
        let load = self.proxy.clone();
        let page = self.proxy.clone();
        let builder = WebViewBuilder::new()
            .with_bounds(bounds.rect())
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
        let view = builder.build_as_child(&self.window)?;
        platform::install(&view, self.filter.clone(), self.proxy.clone(), id)?;
        Ok(Page {
            view,
            ready: false,
            dirty: false,
            playing: false,
            scroll: 0,
            restore: self.snapshots.get(&id).copied(),
        })
    }

    fn layout(&self) -> Result<()> {
        for (pane, id) in self.visible().iter().enumerate() {
            if let Some(page) = id.and_then(|id| self.pages.get(&id)) {
                page.view.set_bounds(self.bounds[pane].rect())?;
            }
        }
        Ok(())
    }

    fn sleep_hidden(&mut self) -> bool {
        let visible: Vec<_> = self.visible().into_iter().flatten().collect();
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

    fn sync(&mut self) -> Result<()> {
        self.pages.retain(|id, _| self.model.tab(*id).is_some());
        self.snapshots.retain(|id, _| self.model.tab(*id).is_some());
        let visible = self.visible();
        for (id, page) in &self.pages {
            page.view.set_visible(visible.contains(&Some(*id)))?;
        }
        self.sleep_hidden();
        for (pane, id) in visible.into_iter().enumerate() {
            let Some(id) = id else { continue };
            if !self.pages.contains_key(&id) && self.model.tab(id).is_some_and(|t| t.url != BLANK) {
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
        json!({
            "current": ws.id, "active": ws.active, "panes": self.visible(),
            "spaces": self.model.workspaces.iter().map(|s| json!([s.id, s.name])).collect::<Vec<_>>(),
            "tabs": ws.tabs.iter().map(|t| json!({
                "id": t.id, "title": t.title, "url": t.url, "pinned": t.pinned,
                "asleep": self.snapshots.contains_key(&t.id)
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
        Bounds {
            x: (size.width - 520) / 2,
            y: (size.height - 292) / 2,
            width: 520,
            height: 292,
        }
        .rect()
    }

    fn open_palette(&mut self) -> Result<()> {
        // Page views are native siblings. A temporary child can float over
        // both panes without hiding them or changing their scroll positions.
        if self.palette.is_none() {
            let builder = chrome_builder(self.proxy.clone(), true)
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
        let active = self.model.current().active;
        if !matches!(
            command,
            Command::Layout(_) | Command::ShowPalette | Command::Palette
        ) {
            self.palette.take();
        }
        match command {
            Command::Layout(rects) => {
                self.bounds = rects;
                if let Some(view) = &self.palette {
                    view.set_bounds(self.palette_bounds())?;
                }
                return self.layout();
            }
            Command::Init => {
                trace("chrome ready");
                self.sync()?;
                if let Some(url) = std::env::args()
                    .nth(1)
                    .and_then(|s| Url::parse(&s).ok())
                    .filter(address::permitted)
                {
                    self.command(Command::Go(url.to_string()))?;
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
                if !name.is_empty() {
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
            Event::Ready(id, _)
            | Event::Page(id, _)
            | Event::Title(id, _)
            | Event::Loaded(id, _) => id,
        };
        let visible = self.visible().contains(&Some(id));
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
                self.render()?;
            }
            Event::Page(_, Observation::Dirty) => page.dirty = true,
            Event::Page(_, Observation::Playing(playing)) => page.playing = playing,
            Event::Page(_, Observation::Scroll(y)) => page.scroll = y,
            Event::Title(_, title) if page.ready && !title.is_empty() => {
                tab.title = title;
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
                    if let Some(snapshot) = page.restore.take() {
                        page.view
                            .evaluate_script(&format!("scrollTo(0,{})", snapshot.scroll))?;
                    }
                } else {
                    page.scroll = 0;
                    page.playing = false;
                    page.dirty = false;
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

fn chrome_builder(commands: Proxy, palette: bool) -> WebViewBuilder<'static> {
    let html = include_str!("chrome.html")
        .replace(
            "<body>",
            if palette {
                "<body class=palette>"
            } else {
                "<body>"
            },
        )
        .replace("/*STYLE*/", include_str!("chrome.css"))
        .replace("/*SCRIPT*/", include_str!("chrome.js"));
    // WebView2 reports NavigateToString as a data URL during startup.
    // Permit only the initial local document, then seal this command surface.
    let first_document = std::cell::Cell::new(true);
    WebViewBuilder::new()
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

pub fn run() -> Result<()> {
    let events = EventLoopBuilder::<Event>::with_user_event().build();
    let proxy = events.create_proxy();
    let window = WindowBuilder::new()
        .with_title("Drift")
        .with_inner_size(tao::dpi::LogicalSize::new(1220, 800))
        .with_min_inner_size(tao::dpi::LogicalSize::new(760, 480))
        .build(&events)?;
    // Keep the Tao content view intact on macOS. All layers are siblings.
    let chrome = chrome_builder(proxy.clone(), false)
        .with_bounds(window_bounds(&window))
        .build_as_child(&window)?;
    chrome.focus()?;
    platform::shortcuts(&chrome, proxy.clone())?;
    let mut app = Shell {
        palette: None,
        pages: HashMap::new(),
        snapshots: HashMap::new(),
        chrome,
        window,
        proxy,
        model: Browser::default(),
        filter: Rc::new(Filter::default()),
        idle: Idle::new(Duration::from_secs(120), 2),
        bounds: [Bounds::default(); 2],
    };
    let mut next = Instant::now() + TICK;
    events.run(move |event, _, flow| {
        if Instant::now() >= next {
            next = Instant::now() + TICK;
            if app.sleep_hidden() {
                let _ = app.render();
            }
        }
        *flow = ControlFlow::WaitUntil(next);
        match event {
            TaoEvent::WindowEvent {
                event: WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. },
                ..
            } => {
                let _ = app.chrome.set_bounds(window_bounds(&app.window));
            }
            TaoEvent::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => *flow = ControlFlow::Exit,
            TaoEvent::UserEvent(event) => {
                if let Err(error) = app.handle(event) {
                    eprintln!("Drift: {error}");
                    let _ = app
                        .chrome
                        .evaluate_script("window.notice('This action could not be completed.')");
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
