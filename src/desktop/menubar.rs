//! What the menu bar of macOS offers, apart from the parts that AppKit draws.
//!
//! Every item runs a command that the window already has, or an action that AppKit
//! has. `macos_menu.rs` turns the table into menus. It stays free of AppKit, so its
//! tests run on both systems and hold it to the shortcuts in `shortcut`.
use super::{update, Command};
use floe::update::Phase;
use std::ffi::CStr;

/// The keys that go with Command.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum With {
    Command,
    Shift,
    Option,
}

#[derive(Clone, Copy)]
pub enum Does {
    Run(fn() -> Command),
    /// Sent to whatever has the keyboard, and to the application after that.
    Native(&'static CStr),
}

#[derive(Clone, Copy)]
pub struct Item {
    pub title: &'static str,
    /// Empty where an item has no shortcut.
    pub key: &'static str,
    pub with: With,
    pub does: Does,
}

const fn run(title: &'static str, key: &'static str, does: fn() -> Command) -> Option<Item> {
    with(title, key, With::Command, Does::Run(does))
}
const fn native(title: &'static str, key: &'static str, action: &'static CStr) -> Option<Item> {
    with(title, key, With::Command, Does::Native(action))
}
const fn with(title: &'static str, key: &'static str, with: With, does: Does) -> Option<Item> {
    Some(Item {
        title,
        key,
        with,
        does,
    })
}

/// The menus from left to right. `None` is a line between two groups.
pub type Menu = (&'static str, &'static [Option<Item>]);

pub const WINDOW: &str = "Window";
pub const HELP: &str = "Help";

pub const BAR: &[Menu] = &[
    (
        "floe",
        &[
            native("About floe", "", c"orderFrontStandardAboutPanel:"),
            run("Check for Updates…", "", || {
                Command::Update(update::Action::Menu)
            }),
            None,
            run("Settings…", ",", || Command::Settings),
            None,
            native("Hide floe", "h", c"hide:"),
            with(
                "Hide Others",
                "h",
                With::Option,
                Does::Native(c"hideOtherApplications:"),
            ),
            native("Show All", "", c"unhideAllApplications:"),
            None,
            native("Quit floe", "q", c"terminate:"),
        ],
    ),
    (
        "File",
        &[
            run("New Tab", "t", || Command::New),
            run("Open Location…", "l", || Command::Address),
            None,
            run("Close Tab", "w", || Command::CloseActive),
            with(
                "Reopen Closed Tab",
                "t",
                With::Shift,
                Does::Run(|| Command::Restore),
            ),
        ],
    ),
    ("Edit", EDIT),
    (
        "View",
        &[
            run("Reload Page", "r", || Command::Reload),
            None,
            run("Actual Size", "0", || Command::Zoom(0)),
            run("Zoom In", "+", || Command::Zoom(1)),
            run("Zoom Out", "-", || Command::Zoom(-1)),
            None,
            run("Toggle Sidebar", "s", || Command::Sidebar),
            run("Toggle Split View", "d", || Command::Split),
            None,
            with(
                "Developer Tools",
                "i",
                With::Option,
                Does::Run(|| Command::Inspect),
            ),
        ],
    ),
    (
        "History",
        &[
            run("Back", "[", || Command::Back),
            run("Forward", "]", || Command::Forward),
            None,
            run("Search Tabs and History…", "k", || Command::Palette),
        ],
    ),
    (
        WINDOW,
        &[
            native("Minimize", "m", c"performMiniaturize:"),
            native("Zoom", "", c"performZoom:"),
            None,
            run("Downloads", "j", || Command::Downloads),
            None,
            native("Bring All to Front", "", c"arrangeInFront:"),
        ],
    ),
    (
        HELP,
        &[
            run("Commands and Shortcuts", "", || Command::Reference),
            run("Replay the Tour", "", || Command::Replay),
        ],
    ),
];

/// AppKit sends each of these to the view that has the keyboard, which is how
/// text fields in WebKit learn of Command-C and the others.
pub const EDIT: &[Option<Item>] = &[
    native("Undo", "z", c"undo:"),
    with("Redo", "z", With::Shift, Does::Native(c"redo:")),
    None,
    native("Cut", "x", c"cut:"),
    native("Copy", "c", c"copy:"),
    native("Paste", "v", c"paste:"),
    native("Delete", "", c"delete:"),
    native("Select All", "a", c"selectAll:"),
];

/// Every item in the order of the bar. An item is known by its place in here.
pub fn items() -> impl Iterator<Item = &'static Item> {
    BAR.iter().flat_map(|(_, items)| *items).flatten()
}

/// Which window has the keyboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Front {
    Main,
    /// A window that a page has opened.
    Popup(u32),
    /// The inspector, About, or a dialog. Says whether it has a close button.
    Other(bool),
    /// A dialog that has to be answered first.
    Modal,
}

/// What the main window could do right now.
#[derive(Clone, Copy, Debug, Default)]
pub struct Now {
    /// The tour covers it.
    pub setup: bool,
    /// There is a web page in front.
    pub page: bool,
    pub back: bool,
    pub forward: bool,
    /// A tab of this container was closed a moment ago.
    pub restore: bool,
    /// The tabs are at the side.
    pub sidebar: bool,
    /// How far a newer version has come.
    pub update: Phase,
}

/// The title of an item that says what it would do now.
pub fn title(command: &Command, now: Now) -> Option<&'static str> {
    matches!(command, Command::Update(_)).then_some(match now.update {
        Phase::Idle => "Check for Updates…",
        Phase::Available => "Update floe",
        Phase::Downloading { .. } => "Downloading Update…",
        Phase::Checking => "Checking Update…",
        Phase::Ready => "Restart to Update",
        Phase::Failed(_) => "Retry Update",
    })
}

/// Whether an item can be picked. AppKit asks for its shortcut as well, so none of
/// them reaches past a popup or a dialog to the window behind it.
pub fn allowed(command: &Command, front: Front, now: Now) -> bool {
    match front {
        Front::Modal => false,
        Front::Popup(_) => matches!(command, Command::CloseActive),
        Front::Other(closable) => closable && matches!(command, Command::CloseActive),
        Front::Main if now.setup => command.in_setup(),
        Front::Main => match command {
            Command::Restore => now.restore,
            Command::Sidebar => now.sidebar,
            Command::Back => now.back,
            Command::Forward => now.forward,
            Command::Reload | Command::Zoom(_) | Command::Inspect => now.page,
            Command::Update(_) => {
                !matches!(now.update, Phase::Downloading { .. } | Phase::Checking)
            }
            _ => true,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::desktop::shortcut;
    use std::{collections::HashSet, mem::discriminant};

    const ALL: Now = Now {
        setup: false,
        page: true,
        back: true,
        forward: true,
        restore: true,
        sidebar: true,
        update: Phase::Idle,
    };

    fn same(a: &Command, b: &Command) -> bool {
        match (a, b) {
            (Command::Zoom(a), Command::Zoom(b)) => a == b,
            _ => discriminant(a) == discriminant(b),
        }
    }
    fn commands() -> impl Iterator<Item = (&'static Item, Command)> {
        items().filter_map(|item| match item.does {
            Does::Run(command) => Some((item, command())),
            Does::Native(_) => None,
        })
    }

    #[test]
    fn the_menu_bar_is_the_one_of_a_browser() {
        let menus: Vec<_> = BAR.iter().map(|(title, _)| *title).collect();
        assert_eq!(
            menus,
            ["floe", "File", "Edit", "View", "History", "Window", "Help"]
        );
        for (menu, items) in BAR {
            assert!(items.first().is_some_and(Option::is_some), "{menu}");
            assert!(items.last().is_some_and(Option::is_some), "{menu}");
            assert!(items.windows(2).all(|two| two.iter().any(Option::is_some)));
        }
        for title in [
            "New Tab",
            "Close Tab",
            "Reopen Closed Tab",
            "Reload Page",
            "Zoom In",
            "Zoom Out",
            "Toggle Sidebar",
            "Developer Tools",
        ] {
            assert_eq!(items().filter(|i| i.title == title).count(), 1, "{title}");
        }
    }

    #[test]
    fn no_key_is_in_two_menus() {
        let mut seen = HashSet::new();
        for item in items().filter(|i| !i.key.is_empty()) {
            assert!(seen.insert((item.key, item.with)), "{}", item.title);
            assert_eq!(item.key, item.key.to_lowercase(), "Shift goes in `with`");
        }
    }

    /// The monitor takes a plain Command key before the menu sees it. So both have
    /// to mean the same, or an item would say one thing and its key do another.
    #[test]
    fn a_plain_key_does_what_the_menu_says() {
        for item in items().filter(|i| i.with == With::Command) {
            let bound = item.key.chars().next().and_then(shortcut);
            match (item.does, bound) {
                (Does::Run(command), Some(bound)) => assert!(same(&command(), &bound)),
                (Does::Run(_), None) => assert!(item.key.is_empty(), "{}", item.title),
                (Does::Native(action), Some(bound)) => {
                    assert_eq!(action, c"terminate:", "{}", item.title);
                    assert!(matches!(bound, Command::Quit));
                }
                (Does::Native(_), None) => {}
            }
        }
    }

    #[test]
    fn every_shortcut_is_in_a_menu() {
        for bound in (' '..='~').filter_map(shortcut) {
            assert!(
                matches!(bound, Command::Quit) || commands().any(|(_, c)| same(&c, &bound)),
                "a shortcut is missing from the menu bar"
            );
        }
    }

    #[test]
    fn items_stay_off_where_they_could_do_nothing() {
        for (item, command) in commands() {
            let title = item.title;
            assert!(allowed(&command, Front::Main, ALL), "{title}");
            assert!(!allowed(&command, Front::Modal, ALL), "{title}");
            assert!(!allowed(&command, Front::Other(false), ALL), "{title}");
            let close = title == "Close Tab";
            assert_eq!(allowed(&command, Front::Popup(1), ALL), close, "{title}");
            assert_eq!(allowed(&command, Front::Other(true), ALL), close, "{title}");
            // The tour keeps everything but the address to itself.
            let setup = Now { setup: true, ..ALL };
            let open = title == "Open Location…";
            assert_eq!(allowed(&command, Front::Main, setup), open, "{title}");
            let bare = matches!(
                title,
                "Reopen Closed Tab"
                    | "Reload Page"
                    | "Actual Size"
                    | "Zoom In"
                    | "Zoom Out"
                    | "Toggle Sidebar"
                    | "Developer Tools"
                    | "Back"
                    | "Forward"
            );
            assert_eq!(
                allowed(&command, Front::Main, Now::default()),
                !bare,
                "{title}"
            );
        }
    }

    #[test]
    fn the_item_for_updates_says_what_it_would_do() {
        let update = Command::Update(update::Action::Menu);
        for (phase, says, can) in [
            (Phase::Idle, "Check for Updates…", true),
            (Phase::Available, "Update floe", true),
            (Phase::Downloading { got: 1 }, "Downloading Update…", false),
            (Phase::Checking, "Checking Update…", false),
            (Phase::Ready, "Restart to Update", true),
        ] {
            let now = Now {
                update: phase,
                ..ALL
            };
            assert_eq!(title(&update, now), Some(says));
            assert_eq!(allowed(&update, Front::Main, now), can, "{says}");
            assert_eq!(title(&Command::Reload, now), None);
        }
    }

    #[test]
    fn the_inspector_cannot_be_asked_for_by_a_document() {
        for sent in [r#""inspect""#, r#"{"inspect":null}"#, r#""Inspect""#] {
            assert!(serde_json::from_str::<Command>(sent).is_err(), "{sent}");
        }
    }
}
