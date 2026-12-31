//! Who has the keyboard while a field is on its way.
//!
//! A shortcut that opens a field is only posted to the event loop, and the field
//! can take a moment to exist. The keys pressed until then would go to the page
//! that was there before. So the interface takes the keyboard before the next
//! key is routed, and keeps what is typed for the field (`ahead` in chrome.js).
//! For the palette on a Mac the keys wait in the host (`hold` in macos.rs).
use super::Command;
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Weak,
    time::{Duration, Instant},
};
use tao::window::WindowId;
use wry::WebView;

struct Front {
    chrome: Weak<WebView>,
    /// The palette is open and has the keyboard. It asks for nothing new.
    palette: bool,
}

thread_local! {
    static FRONTS: RefCell<HashMap<WindowId, Front>> = RefCell::default();
    /// The last press of the down arrow in a page.
    static DOWN: Cell<Option<(WindowId, Instant)>> = const { Cell::new(None) };
}

pub fn register(window: WindowId, chrome: Weak<WebView>) {
    FRONTS.with_borrow_mut(|fronts| {
        fronts.retain(|_, front| front.chrome.strong_count() > 0);
        let palette = false;
        fronts.insert(window, Front { chrome, palette });
    });
}

pub fn palette(window: WindowId, open: bool) {
    FRONTS.with_borrow_mut(|fronts| {
        if let Some(front) = fronts.get_mut(&window) {
            front.palette = open;
        }
    });
}

/// Whether the palette has the keyboard in this window, and Escape with it.
#[cfg(target_os = "macos")]
pub fn in_palette(window: WindowId) -> bool {
    FRONTS.with_borrow(|fronts| fronts.get(&window).is_some_and(|front| front.palette))
}

#[cfg(target_os = "macos")]
pub fn chrome(window: WindowId) -> Option<std::rc::Rc<WebView>> {
    FRONTS.with_borrow(|fronts| fronts.get(&window)?.chrome.upgrade())
}

/// The engine is about to give the down arrow to a page.
pub fn down(window: WindowId) {
    DOWN.set(Some((window, Instant::now())));
}

/// Whether that has just happened, once for each press. A page can say anything.
pub fn went_down(window: WindowId) -> bool {
    DOWN.take()
        .is_some_and(|(of, at)| of == window && at.elapsed() < Duration::from_secs(1))
}

/// The name of the field that a shortcut opens, as `expect` in chrome.js knows it.
fn field(command: &Command, palette: bool) -> Option<&'static str> {
    match command {
        Command::New => Some("start"),
        Command::Address => Some("url"),
        Command::Palette if !palette => Some("commands"),
        _ => None,
    }
}

/// Called from within the native key event, before the command itself runs.
pub fn claim(window: WindowId, command: &Command) {
    let found = FRONTS.with_borrow(|fronts| {
        let front = fronts.get(&window)?;
        Some((front.chrome.upgrade()?, field(command, front.palette)?))
    });
    // Nothing is borrowed here: moving the keyboard can call back into floe.
    if let Some((chrome, field)) = found {
        #[cfg(target_os = "macos")]
        if field == "commands" {
            return super::platform::hold();
        }
        if chrome.focus().is_ok() {
            let _ = chrome.evaluate_script(&format!("window.expect?.('{field}')"));
        }
    }
}

#[test]
fn a_page_cannot_make_up_a_key() {
    let window = unsafe { WindowId::dummy() };
    assert!(!went_down(window));
    down(window);
    assert!(went_down(window));
    assert!(!went_down(window));
}

#[test]
fn only_shortcuts_that_open_a_field_take_the_keyboard() {
    assert_eq!(field(&Command::New, false), Some("start"));
    assert_eq!(field(&Command::Address, true), Some("url"));
    assert_eq!(field(&Command::Palette, false), Some("commands"));
    // Pressed again, what is typed stays in the palette.
    assert_eq!(field(&Command::Palette, true), None);
    for other in [Command::Reload, Command::CloseActive, Command::Zoom(1)] {
        assert_eq!(field(&other, false), None);
    }
}
