//! The questions a page asks with `alert`, `confirm` and `prompt`, on macOS.
//! WebView2 brings its own dialogs.
//!
//! WebKit stops the page's script until it has an answer and raises an exception
//! if it never gets one, so every way out of here answers. A question waits until
//! its tab can be seen, or a page in the background could put its words over
//! another site.
use super::{
    downloads::Origin,
    popup::{caption, Popups},
    Event, Proxy, TabId,
};
use block2::RcBlock;
use objc2::{rc::Retained, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAlert, NSAlertFirstButtonReturn, NSControlStateValueOn, NSModalResponseCancel, NSTextField,
    NSWindow,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, VecDeque},
    rc::Rc,
};

pub enum Kind {
    Alert,
    Confirm,
    /// With the text that is there already.
    Prompt(String),
}

/// Says no when it is dropped without another answer.
struct Reply(Option<Box<dyn FnOnce(Option<String>)>>);
impl Reply {
    fn give(&mut self, answer: Option<String>) {
        if let Some(tell) = self.0.take() {
            tell(answer);
        }
    }
}
impl Drop for Reply {
    fn drop(&mut self) {
        self.give(None);
    }
}

struct Question {
    from: Origin,
    site: String,
    kind: Kind,
    text: String,
    reply: Reply,
}

struct Open {
    from: Origin,
    alert: Retained<NSAlert>,
    window: Retained<NSWindow>,
}

#[derive(Default)]
pub struct Dialogs {
    waiting: RefCell<VecDeque<Question>>,
    open: RefCell<Option<Open>>,
    /// How often each document has asked. `None` once it may not ask again.
    asked: RefCell<HashMap<Origin, Option<u32>>>,
}

impl Dialogs {
    /// `reply` hears the text of a prompt, an empty text for any other yes, and
    /// `None` for a no. Returns whether there is now something to show.
    pub fn ask(
        &self,
        from: Origin,
        site: String,
        kind: Kind,
        text: &str,
        reply: impl FnOnce(Option<String>) + 'static,
    ) -> bool {
        let question = Question {
            from,
            site,
            kind,
            text: clip(text),
            reply: Reply(Some(Box::new(reply))),
        };
        if self.asked.borrow().get(&from) == Some(&None) {
            return false;
        }
        self.waiting.borrow_mut().push_back(question);
        true
    }

    pub fn holds(&self, tab: TabId) -> bool {
        self.waiting.borrow().iter().any(|q| q.from.tab == tab)
            || (self.open.borrow().as_ref()).is_some_and(|open| open.from.tab == tab)
    }

    /// Another document may ask again, whatever was said to the one before.
    pub fn renew(&self, from: Origin) {
        self.asked.borrow_mut().remove(&from);
    }

    /// The page is gone, and its questions with it.
    pub fn forget(&self, from: Origin) {
        self.renew(from);
        let (gone, stay): (VecDeque<_>, _) =
            (self.waiting.take().into_iter()).partition(|q| q.from == from);
        self.waiting.replace(stay);
        drop(gone);
        let open = self.open.borrow().as_ref().and_then(|open| {
            (open.from == from).then(|| (open.window.clone(), open.alert.window()))
        });
        // This answers through the sheet, which closes `open`.
        if let Some((window, sheet)) = open {
            window.endSheet_returnCode(&sheet, NSModalResponseCancel);
        }
    }
}

/// Show the first question whose page is in a window now, one at a time.
pub fn next(
    popups: &Rc<Popups>,
    proxy: &Proxy,
    place: impl Fn(Origin) -> Option<Retained<NSWindow>>,
) {
    let me = &popups.dialogs;
    let Some(main) = MainThreadMarker::new() else {
        return;
    };
    if me.open.borrow().is_some() {
        return;
    }
    let found = (me.waiting.borrow().iter().enumerate())
        .find_map(|(at, q)| place(q.from).map(|window| (at, window)));
    let Some((at, window)) = found else {
        return;
    };
    let Some(question) = me.waiting.borrow_mut().remove(at) else {
        return;
    };
    let Question {
        from,
        site,
        kind,
        text,
        reply,
    } = question;
    let words = NSString::from_str;
    let alert = NSAlert::new(main);
    alert.setMessageText(&words(&format!("{site} says")));
    alert.setInformativeText(&words(&text));
    alert.addButtonWithTitle(&words("OK"));
    if !matches!(kind, Kind::Alert) {
        // AppKit gives a button of this name the Escape key.
        alert.addButtonWithTitle(&words("Cancel"));
    }
    let field = if let Kind::Prompt(text) = &kind {
        let rect = NSRect::new(NSPoint::new(0., 0.), NSSize::new(260., 24.));
        let field = NSTextField::initWithFrame(NSTextField::alloc(main), rect);
        field.setStringValue(&words(text));
        alert.setAccessoryView(Some(&field));
        alert.layout();
        alert.window().setInitialFirstResponder(Some(&field));
        Some(field)
    } else {
        None
    };
    // A page that asks again and again must not hold on to the window.
    let again = {
        let mut asked = me.asked.borrow_mut();
        let count = asked.entry(from).or_insert(Some(0));
        *count = count.map(|n| n.saturating_add(1));
        *count > Some(1)
    };
    let stop = again
        .then(|| {
            alert.setShowsSuppressionButton(true);
            let stop = alert.suppressionButton()?;
            stop.setTitle(&words("Don’t let this page ask again"));
            Some(stop)
        })
        .flatten();
    let (weak, proxy, reply) = (Rc::downgrade(popups), proxy.clone(), Cell::new(Some(reply)));
    let done =
        RcBlock::new(move |choice: isize| {
            let Some(mut reply) = reply.take() else {
                return;
            };
            if let Some(popups) = weak.upgrade() {
                popups.dialogs.open.take();
                if stop
                    .as_ref()
                    .is_some_and(|b| b.state() == NSControlStateValueOn)
                {
                    popups.dialogs.asked.borrow_mut().insert(from, None);
                    // What it asked in the meantime needs no answer either.
                    popups
                        .dialogs
                        .waiting
                        .borrow_mut()
                        .retain(|q| q.from != from);
                }
            }
            reply.give((choice == NSAlertFirstButtonReturn).then(|| {
                (field.as_ref()).map_or_else(String::new, |f| f.stringValue().to_string())
            }));
            let _ = proxy.send_event(Event::Dialog);
        });
    me.open.replace(Some(Open {
        from,
        alert: alert.clone(),
        window: window.clone(),
    }));
    #[cfg(not(test))]
    alert.beginSheetModalForWindow_completionHandler(&window, Some(&done));
    #[cfg(test)]
    canned::show(&alert, &done);
}

/// Who is asking. An origin without a host has no name to show.
pub fn site(scheme: &str, host: &str) -> String {
    let name = caption(&format!("{scheme}://{host}/"), "");
    if host.is_empty() || name == "floe" {
        "This page".into()
    } else {
        name
    }
}

/// A sheet grows with its text, and its buttons must stay on the screen.
fn clip(text: &str) -> String {
    const LINES: usize = 16;
    const CHARS: usize = 1000;
    let mut lines = 1;
    let end = text
        .char_indices()
        .enumerate()
        .find_map(|(count, (at, c))| {
            lines += usize::from(c == '\n');
            (count == CHARS || lines > LINES).then_some(at)
        });
    match end {
        Some(end) => format!("{}…", text[..end].trim_end()),
        None => text.into(),
    }
}

/// Answers for a test, which must not put anything on the screen.
#[cfg(test)]
pub mod canned {
    use super::*;

    #[derive(Debug, PartialEq)]
    pub struct Seen {
        pub title: String,
        pub text: String,
        pub buttons: Vec<String>,
        pub stop: bool,
    }
    pub enum Answer {
        Yes,
        No,
        Write(&'static str),
        /// Yes, and no more of these.
        Stop,
        /// Leave it open.
        Leave,
    }
    type Done = RcBlock<dyn Fn(isize)>;
    thread_local! {
        pub static ANSWERS: RefCell<VecDeque<Answer>> = RefCell::default();
        pub static SEEN: RefCell<Vec<Seen>> = RefCell::default();
        static LEFT: RefCell<Vec<Done>> = RefCell::default();
    }

    pub fn drop_left() {
        LEFT.take();
    }

    pub fn show(alert: &NSAlert, done: &Done) {
        let buttons = alert.buttons();
        SEEN.with_borrow_mut(|seen| {
            seen.push(Seen {
                title: alert.messageText().to_string(),
                text: alert.informativeText().to_string(),
                buttons: buttons.iter().map(|b| b.title().to_string()).collect(),
                stop: alert.showsSuppressionButton(),
            })
        });
        let answer = ANSWERS.with_borrow_mut(|a| a.pop_front());
        let yes = NSAlertFirstButtonReturn;
        done.call((match answer.expect("an unexpected dialog") {
            Answer::Yes => yes,
            Answer::No => yes + 1,
            Answer::Write(text) => {
                let field = alert.accessoryView().unwrap();
                let field = field.downcast_ref::<NSTextField>().unwrap();
                field.setStringValue(&NSString::from_str(text));
                yes
            }
            Answer::Stop => {
                (alert.suppressionButton().unwrap()).setState(NSControlStateValueOn);
                yes
            }
            Answer::Leave => return LEFT.with_borrow_mut(|l| l.push(done.clone())),
        },));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TAB: Origin = Origin {
        tab: 1,
        popup: None,
    };

    #[test]
    fn a_dialog_names_who_asks() {
        assert_eq!(site("https", "example.org"), "example.org");
        assert_eq!(site("http", "localhost"), "http://localhost");
        // Never a name that a page could borrow from the browser.
        for (scheme, host) in [("", ""), ("null", ""), ("file", ""), ("https", "")] {
            assert_eq!(site(scheme, host), "This page");
        }
        let long = format!("accounts.google.com.{}.evil.example", "a".repeat(50));
        assert!(site("https", &long).ends_with(".evil.example"));
        assert!(!site("https", &long).contains("google.com"));
    }

    #[test]
    fn a_long_text_cannot_push_the_buttons_away() {
        assert_eq!(clip("Delete it?\nReally?"), "Delete it?\nReally?");
        assert_eq!(clip(&"é".repeat(5000)).chars().count(), 1001);
        assert_eq!(clip(&"a\n".repeat(500)).lines().count(), 16);
    }

    #[test]
    fn every_question_is_answered_once() {
        let heard = Rc::new(RefCell::new(Vec::new()));
        let dialogs = Dialogs::default();
        let ask = |from: Origin, name: &'static str| {
            let heard = heard.clone();
            let tell = move |answer| heard.borrow_mut().push((name, answer));
            dialogs.ask(from, "example.org".into(), Kind::Confirm, "?", tell)
        };
        let popup = Origin {
            popup: Some(3),
            ..TAB
        };
        assert!(ask(TAB, "tab") && ask(popup, "popup"));
        assert!(heard.borrow().is_empty());
        dialogs.forget(TAB);
        assert_eq!(*heard.borrow(), [("tab", None)]);
        // One that may not ask any more hears a no at once.
        dialogs.asked.borrow_mut().insert(TAB, None);
        assert!(!ask(TAB, "muted"));
        assert_eq!(heard.borrow().last(), Some(&("muted", None)));
        dialogs.renew(TAB);
        assert!(ask(TAB, "renewed"));
        drop(dialogs);
        assert_eq!(heard.borrow().len(), 4);
    }
}
