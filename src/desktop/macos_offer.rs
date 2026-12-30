//! The offer to finish a passkey sign-in in Safari. It hangs under the field that
//! asked for it, where macOS shows saved passwords.
//!
//! It is made of AppKit views above the page and is no part of it: a page cannot
//! draw it, cover it, read it or press it. The page has two words in this. It
//! says that it wants a passkey (`ceremony.js`), and `anchor.js`, in a script
//! world of its own, says where the field is. Neither carries an address or a
//! text. Where the card may go is decided in `floe::anchor`.
//!
//! While somebody is in Safari, the same card floats over it and offers the way
//! back (`macos_return.rs`).
use super::{platform, Bounds, Event, Page, Passkey, Proxy, Result, Shell, TabId, FRAME};
use block2::RcBlock;
use floe::{
    address,
    anchor::{self, Guard, Pose, Rect, Side},
    jar::Site,
};
use objc2::{
    define_class, msg_send,
    rc::Retained,
    runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject},
    sel, AllocAnyThread, DefinedClass, MainThreadMarker, MainThreadOnly,
};
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityAnnouncementKey,
    NSAccessibilityAnnouncementRequestedNotification, NSAccessibilityPostNotificationWithUserInfo,
    NSAppearance, NSAppearanceCustomization, NSAppearanceNameAqua, NSAppearanceNameDarkAqua,
    NSBackingStoreType, NSButton, NSColor, NSCursor, NSEvent, NSEventMask, NSEventType,
    NSFloatingWindowLevel, NSFont, NSImage, NSImageView, NSLineBreakMode, NSPanel, NSResponder,
    NSScreen, NSTextField, NSTrackingArea, NSTrackingAreaOptions, NSView,
    NSVisualEffectBlendingMode, NSVisualEffectMaterial, NSVisualEffectState, NSVisualEffectView,
    NSWindow, NSWindowCollectionBehavior, NSWindowStyleMask, NSWorkspace,
};
use objc2_core_graphics::{CGColor, CGPath};
use objc2_foundation::{
    NSArray, NSDictionary, NSError, NSNumber, NSPoint, NSRect, NSSize, NSString,
};
use objc2_web_kit::{
    WKContentWorld, WKScriptMessage, WKScriptMessageHandler, WKUserContentController, WKUserScript,
    WKUserScriptInjectionTime,
};
use std::{
    cell::Cell,
    ptr::NonNull,
    rc::Rc,
    time::{Duration, Instant},
};
use url::Url;
use wry::{WebView, WebViewExtMacOS};

/// Who wants the offer.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Wish {
    /// The page itself. The offer hangs under its field.
    #[default]
    Page,
    /// A window in front of the page. No field here is the right one.
    Behind,
    /// Somebody in floe's own interface, with the keyboard or without.
    Person { keys: bool },
}

#[derive(Debug, Clone, Copy)]
pub enum Choice {
    Safari,
    /// Put away for now, with Escape or a click beside it.
    Close,
    /// Bring the sign-in back from Safari.
    Bring,
    /// Its own close button. Nothing is brought back any more.
    Stop,
}

/// Numbers for where the offer hangs: left, top, width and height.
pub enum Hint {
    /// The field when the page was asked for it, from the page's corner.
    Field(Option<[f64; 4]>),
    /// The field has moved.
    Moved([f64; 4]),
    /// The address field of floe, from the corner of the window.
    Bar(Option<[f64; 4]>),
}

const NAME: &str = "floeAnchor";
/// A page that is busy for longer than this gets the offer under the address field.
const PATIENCE: Duration = Duration::from_millis(250);
const CARD: [f64; 2] = [336., 58.];
const PAD: f64 = 6.;
/// The strip at the end of the card that holds the close button.
const END: f64 = 34.;
const ESCAPE: u16 = 53;

fn text(s: &str) -> Retained<NSString> {
    NSString::from_str(s)
}

fn rect(r: Rect) -> NSRect {
    NSRect::new(NSPoint::new(r.x, r.y), NSSize::new(r.w, r.h))
}

fn world(main: MainThreadMarker) -> Retained<WKContentWorld> {
    unsafe { WKContentWorld::worldWithName(&text(NAME), main) }
}

fn numbers(value: &AnyObject) -> Option<[f64; 4]> {
    let list = value.downcast_ref::<NSArray>()?;
    if list.count() != 4 {
        return None;
    }
    let mut all = [0.; 4];
    for (i, n) in all.iter_mut().enumerate() {
        *n = list
            .objectAtIndex(i)
            .downcast_ref::<NSNumber>()?
            .doubleValue();
    }
    Some(all)
}

pub struct EarIvars {
    proxy: Proxy,
    id: TabId,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = EarIvars]
    #[name = "FloeAnchorEar"]
    struct Ear;

    unsafe impl NSObjectProtocol for Ear {}

    unsafe impl WKScriptMessageHandler for Ear {
        #[unsafe(method(userContentController:didReceiveScriptMessage:))]
        fn heard(&self, _: &WKUserContentController, message: &WKScriptMessage) {
            let (body, main) = unsafe { (message.body(), message.frameInfo().isMainFrame()) };
            if let Some(at) = numbers(&body).filter(|_| main) {
                let me = self.ivars();
                let _ = me.proxy.send_event(Event::Anchor(me.id, Hint::Moved(at)));
            }
        }
    }
);

/// Lets the page of this view say where its field is. Call it before it loads
/// anything. Both the script and the only handler it can reach live in a world
/// that the page has no way into.
pub fn watch(view: &WebView, proxy: Proxy, id: TabId) -> Result<()> {
    let main = MainThreadMarker::new().ok_or("WebKit requires the main thread")?;
    if platform::passkeys() == platform::Access::Authorized {
        return Ok(());
    }
    let world = world(main);
    let ear = Ear::alloc(main).set_ivars(EarIvars { proxy, id });
    let ear: Retained<Ear> = unsafe { msg_send![super(ear), init] };
    unsafe {
        let script = WKUserScript::initWithSource_injectionTime_forMainFrameOnly_inContentWorld(
            WKUserScript::alloc(main),
            &text(include_str!("anchor.js")),
            WKUserScriptInjectionTime::AtDocumentStart,
            true,
            &world,
        );
        let controller = view.webview().configuration().userContentController();
        controller.addScriptMessageHandler_contentWorld_name(
            ProtocolObject::from_ref(&*ear),
            &world,
            &text(NAME),
        );
        controller.addUserScript(&script);
    }
    Ok(())
}

/// Ask `anchor.js` something. A page that has none answers with an error.
pub fn ask(view: &WebView, what: &str, done: impl Fn(Option<&AnyObject>) + 'static) {
    if let Some(main) = MainThreadMarker::new() {
        run(view, &format!("floeAnchor.{what}()"), &world(main), done);
    }
}

fn run(
    view: &WebView,
    script: &str,
    world: &WKContentWorld,
    done: impl Fn(Option<&AnyObject>) + 'static,
) {
    let answered = RcBlock::new(move |answer: *mut AnyObject, _: *mut NSError| {
        // WebKit owns the answer for the duration of the callback.
        done(unsafe { answer.as_ref() });
    });
    unsafe {
        view.webview()
            .evaluateJavaScript_inFrame_inContentWorld_completionHandler(
                &text(script),
                None,
                world,
                Some(&answered),
            );
    }
}

pub struct SheetIvars {
    /// Clicks go through to the page, except where a view lies on it.
    clear: bool,
}

define_class!(
    // SAFETY: NSView has no subclassing requirements that are not met here.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = SheetIvars]
    #[name = "FloeOfferSheet"]
    struct Sheet;

    impl Sheet {
        #[unsafe(method(isFlipped))]
        fn flipped(&self) -> bool {
            true
        }

        #[unsafe(method(hitTest:))]
        fn hit(&self, at: NSPoint) -> *mut NSView {
            let hit: *mut NSView = unsafe { msg_send![super(self), hitTest: at] };
            let me = std::ptr::from_ref::<Self>(self).cast_mut().cast();
            if self.ivars().clear && hit == me {
                return std::ptr::null_mut();
            }
            hit
        }

        // A press between the buttons does nothing, and the page never hears of it.
        #[unsafe(method(mouseDown:))]
        fn down(&self, _: &NSEvent) {}

        // WebKit leaves the pointer alone where a cursor rectangle is.
        #[unsafe(method(resetCursorRects))]
        fn cursors(&self) {
            if !self.ivars().clear {
                self.addCursorRect_cursor(self.visibleRect(), &NSCursor::arrowCursor());
            }
        }
    }
);

impl Sheet {
    fn new(main: MainThreadMarker, clear: bool) -> Retained<Self> {
        let sheet = Self::alloc(main).set_ivars(SheetIvars { clear });
        let sheet: Retained<Self> = unsafe { msg_send![super(sheet), initWithFrame: NSRect::ZERO] };
        sheet.setWantsLayer(true);
        sheet
    }
}

/// The text and the icon of the button that opens Safari.
struct Face {
    title: Retained<NSTextField>,
    line: Retained<NSTextField>,
}

pub struct KeyIvars {
    proxy: Proxy,
    id: TabId,
    guard: Rc<Cell<Option<Guard>>>,
    /// Absent on the button that closes the offer.
    face: Option<Face>,
    means: Choice,
    /// It lies over another application and takes the first click.
    over: bool,
    /// It takes the keyboard only if the offer was opened with it.
    keys: Cell<bool>,
    lit: Cell<bool>,
}

define_class!(
    // SAFETY: NSButton may be subclassed, and every override calls or stands in
    // for a method with the same signature.
    #[unsafe(super(NSButton))]
    #[thread_kind = MainThreadOnly]
    #[ivars = KeyIvars]
    #[name = "FloeOfferButton"]
    struct Key;

    impl Key {
        // The labels and the icon are part of the button.
        #[unsafe(method(hitTest:))]
        fn hit(&self, at: NSPoint) -> *mut NSView {
            let hit: *mut NSView = unsafe { msg_send![super(self), hitTest: at] };
            if hit.is_null() {
                return hit;
            }
            std::ptr::from_ref::<Self>(self).cast_mut().cast()
        }

        // The click that only brings the window back is not an answer.
        #[unsafe(method(acceptsFirstMouse:))]
        fn first(&self, _: Option<&NSEvent>) -> bool {
            self.ivars().over
        }

        #[unsafe(method(acceptsFirstResponder))]
        fn accepts(&self) -> bool {
            self.ivars().keys.get()
        }

        #[unsafe(method(canBecomeKeyView))]
        fn reachable(&self) -> bool {
            self.ivars().keys.get()
        }

        #[unsafe(method(becomeFirstResponder))]
        fn enter(&self) -> bool {
            self.light(true);
            unsafe { msg_send![super(self), becomeFirstResponder] }
        }

        #[unsafe(method(resignFirstResponder))]
        fn leave(&self) -> bool {
            self.light(false);
            unsafe { msg_send![super(self), resignFirstResponder] }
        }

        #[unsafe(method(keyDown:))]
        fn key(&self, e: &NSEvent) {
            // Return, Space and Enter.
            if matches!(e.keyCode(), 36 | 49 | 76) {
                if !e.isARepeat() {
                    unsafe { self.performClick(None) };
                }
                return;
            }
            unsafe { msg_send![super(self), keyDown: e] }
        }

        #[unsafe(method(updateTrackingAreas))]
        fn track(&self) {
            let _: () = unsafe { msg_send![super(self), updateTrackingAreas] };
            for area in self.trackingAreas().iter() {
                self.removeTrackingArea(&area);
            }
            let area = unsafe {
                NSTrackingArea::initWithRect_options_owner_userInfo(
                    NSTrackingArea::alloc(),
                    NSRect::ZERO,
                    NSTrackingAreaOptions::MouseEnteredAndExited
                        | if self.ivars().over {
                            NSTrackingAreaOptions::ActiveAlways
                        } else {
                            NSTrackingAreaOptions::ActiveInKeyWindow
                        }
                        | NSTrackingAreaOptions::InVisibleRect,
                    Some(self),
                    None,
                )
            };
            self.addTrackingArea(&area);
        }

        #[unsafe(method(mouseEntered:))]
        fn over(&self, _: &NSEvent) {
            self.light(true);
        }

        #[unsafe(method(mouseExited:))]
        fn off(&self, _: &NSEvent) {
            self.light(false);
        }

        #[unsafe(method(highlight:))]
        fn press(&self, down: bool) {
            self.setAlphaValue(if down { 0.8 } else { 1. });
        }

        #[unsafe(method(floePress:))]
        fn pressed(&self, _: Option<&AnyObject>) {
            let me = self.ivars();
            let ready = me.guard.get().is_some_and(|g| g.allows(Instant::now()));
            if me.face.is_none() || ready {
                // The second half of a double click comes too early for whatever
                // the button says next. The next turn starts to count again.
                me.guard.set(None);
                let _ = me.proxy.send_event(Event::Offer(me.id, me.means));
            }
        }
    }
);

impl Key {
    fn new(
        main: MainThreadMarker,
        proxy: Proxy,
        id: TabId,
        guard: Rc<Cell<Option<Guard>>>,
        face: Option<Face>,
        means: Choice,
        over: bool,
    ) -> Retained<Self> {
        let round = if face.is_some() { 8. } else { 11. };
        let key = Self::alloc(main).set_ivars(KeyIvars {
            proxy,
            id,
            guard,
            face,
            means,
            over,
            keys: Cell::new(false),
            lit: Cell::new(false),
        });
        let key: Retained<Self> = unsafe { msg_send![super(key), initWithFrame: NSRect::ZERO] };
        key.setTitle(&text(""));
        key.setBordered(false);
        key.setWantsLayer(true);
        if let Some(layer) = key.layer() {
            layer.setCornerRadius(round);
        }
        unsafe {
            key.setTarget(Some(&key));
            key.setAction(Some(sel!(floePress:)));
        }
        key.paint();
        key
    }

    fn light(&self, on: bool) {
        if self.ivars().lit.replace(on) != on {
            self.paint();
        }
    }

    /// Like a row of a menu: the accent under white words while it is pointed at.
    fn paint(&self) {
        let me = self.ivars();
        let lit = me.lit.get();
        let paper = match (&me.face, lit) {
            (_, false) => None,
            (Some(_), true) => Some(NSColor::controlAccentColor()),
            (None, true) => Some(NSColor::colorWithWhite_alpha(0.5, 0.22)),
        };
        if let Some(layer) = self.layer() {
            let paper: Option<_> = paper.map(|c| c.CGColor());
            layer.setBackgroundColor(paper.as_deref());
        }
        if let Some(face) = &me.face {
            let white = |a| NSColor::colorWithWhite_alpha(1., a);
            let (title, line) = if lit {
                (white(1.), white(0.85))
            } else {
                (NSColor::labelColor(), NSColor::secondaryLabelColor())
            };
            face.title.setTextColor(Some(&title));
            face.line.setTextColor(Some(&line));
        }
    }
}

fn label(main: MainThreadMarker, font: &NSFont, at: Rect) -> Retained<NSTextField> {
    let label = NSTextField::labelWithString(&text(""), main);
    label.setFont(Some(font));
    label.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    label.setFrame(rect(at));
    // The button says it all.
    label.setAccessibilityElement(false);
    label
}

fn symbol(name: &str) -> Option<Retained<NSImage>> {
    NSImage::imageWithSystemSymbolName_accessibilityDescription(&text(name), None)
}

/// The icon says which app this goes to, as the system draws it.
fn safari() -> Option<Retained<NSImage>> {
    let workspace = NSWorkspace::sharedWorkspace();
    workspace
        .URLForApplicationWithBundleIdentifier(&text("com.apple.Safari"))
        .and_then(|url| url.path())
        .map(|path| workspace.iconForFile(&path))
        .or_else(|| symbol("safari"))
}

struct Views {
    /// As large as the page that can be seen. Nothing gets out of it.
    stage: Retained<Sheet>,
    shade: Retained<NSView>,
    body: Retained<NSVisualEffectView>,
    tint: Retained<NSView>,
    content: Retained<Sheet>,
    go: Retained<Key>,
    close: Retained<Key>,
}

impl Views {
    fn new(
        main: MainThreadMarker,
        proxy: &Proxy,
        id: TabId,
        guard: &Rc<Cell<Option<Guard>>>,
        means: Choice,
        over: bool,
    ) -> Self {
        let plain = || {
            let view = NSView::initWithFrame(NSView::alloc(main), NSRect::ZERO);
            view.setWantsLayer(true);
            view
        };
        let stage = Sheet::new(main, true);
        if objc2::available!(macos = 14.0) {
            stage.setClipsToBounds(true);
        }
        let shade = plain();
        let body = NSVisualEffectView::initWithFrame(NSVisualEffectView::alloc(main), NSRect::ZERO);
        body.setMaterial(NSVisualEffectMaterial::Popover);
        body.setBlendingMode(if over {
            NSVisualEffectBlendingMode::BehindWindow
        } else {
            NSVisualEffectBlendingMode::WithinWindow
        });
        body.setState(NSVisualEffectState::Active);
        body.setWantsLayer(true);
        let tint = plain();
        let content = Sheet::new(main, false);

        // The row has 46 points: an icon of 32 and two lines beside it.
        let wide = CARD[0] - PAD - END;
        let words = wide - 49. - 6.;
        let face = Face {
            title: label(
                main,
                // NSFontWeightSemibold.
                &NSFont::systemFontOfSize_weight(13., 0.3),
                Rect::new(49., 6., words, 17.),
            ),
            line: label(
                main,
                &NSFont::systemFontOfSize(11.),
                Rect::new(49., 24., words, 15.),
            ),
        };
        let (title, line) = (face.title.clone(), face.line.clone());
        let go = Key::new(
            main,
            proxy.clone(),
            id,
            guard.clone(),
            Some(face),
            means,
            over,
        );
        go.setFrame(rect(Rect::new(PAD, PAD, wide, CARD[1] - 2. * PAD)));
        let icon =
            NSImageView::initWithFrame(NSImageView::alloc(main), rect(Rect::new(8., 7., 32., 32.)));
        icon.setImage(safari().as_deref());
        icon.setAccessibilityElement(false);
        go.addSubview(&icon);
        go.addSubview(&title);
        go.addSubview(&line);

        let close = Key::new(
            main,
            proxy.clone(),
            id,
            guard.clone(),
            None,
            Choice::Stop,
            over,
        );
        close.setFrame(rect(Rect::new(
            CARD[0] - END + 4.,
            (CARD[1] - 22.) / 2.,
            22.,
            22.,
        )));
        let cross =
            NSImageView::initWithFrame(NSImageView::alloc(main), rect(Rect::new(6., 6., 10., 10.)));
        cross.setImage(symbol("xmark").as_deref());
        cross.setContentTintColor(Some(&NSColor::secondaryLabelColor()));
        cross.setAccessibilityElement(false);
        close.addSubview(&cross);
        close.setAccessibilityLabel(Some(&text("Close")));
        close.setToolTip(Some(&text("Close")));
        unsafe {
            go.setNextKeyView(Some(&close));
            close.setNextKeyView(Some(&go));
        }

        content.addSubview(&go);
        content.addSubview(&close);
        body.addSubview(&tint);
        body.addSubview(&content);
        stage.addSubview(&shade);
        stage.addSubview(&body);
        Self {
            stage,
            shade,
            body,
            tint,
            content,
            go,
            close,
        }
    }

    fn say(&self, title: &str, line: &str) {
        if let Some(face) = &self.go.ivars().face {
            face.title.setStringValue(&text(title));
            face.line.setStringValue(&text(line));
        }
        self.go.setAccessibilityLabel(Some(&text(title)));
        self.go.setAccessibilityHelp(Some(&text(line)));
    }

    /// The page behind it never makes the words hard to read, so the glass is
    /// nearly solid.
    fn dress(&self, dark: bool) {
        let name = unsafe {
            if dark {
                NSAppearanceNameDarkAqua
            } else {
                NSAppearanceNameAqua
            }
        };
        self.stage
            .setAppearance(NSAppearance::appearanceNamed(name).as_deref());
        let (paper, rim, shade) = if dark {
            (
                CGColor::new_generic_rgb(0.17, 0.17, 0.18, 0.86),
                CGColor::new_generic_rgb(1., 1., 1., 0.16),
                0.5,
            )
        } else {
            (
                CGColor::new_generic_rgb(0.985, 0.985, 0.985, 0.86),
                CGColor::new_generic_rgb(0., 0., 0., 0.13),
                0.24,
            )
        };
        if let Some(layer) = self.tint.layer() {
            layer.setBackgroundColor(Some(&paper));
        }
        if let Some(layer) = self.body.layer() {
            layer.setBorderColor(Some(&rim));
            layer.setBorderWidth(0.5);
            layer.setMasksToBounds(true);
        }
        if let Some(layer) = self.shade.layer() {
            layer.setShadowColor(Some(&CGColor::new_generic_rgb(0., 0., 0., 1.)));
            layer.setShadowOpacity(shade);
            layer.setShadowRadius(14.);
        }
        self.go.paint();
        self.close.paint();
    }

    fn draw(&self, pose: &Pose, card: Rect) {
        let now = pose.card;
        self.shade.setFrame(rect(now));
        self.body.setFrame(rect(now));
        self.shade.setAlphaValue(pose.alpha);
        self.body.setAlphaValue(pose.alpha);
        let own = NSRect::new(NSPoint::ZERO, NSSize::new(now.w, now.h));
        self.tint.setFrame(own);
        // The words lie still while the card opens around them. The body counts
        // from its bottom edge.
        self.content.setFrame(rect(Rect {
            x: card.x - now.x,
            y: now.h - (card.y - now.y) - CARD[1],
            w: CARD[0],
            h: CARD[1],
        }));
        self.content.setAlphaValue(pose.words);
        let round = pose.round.min(now.h / 2.).min(now.w / 2.);
        if let Some(layer) = self.body.layer() {
            layer.setCornerRadius(round);
        }
        if let Some(layer) = self.shade.layer() {
            let path = unsafe { CGPath::with_rounded_rect(own, round, round, std::ptr::null()) };
            layer.setShadowPath(Some(&path));
            layer.setShadowOffset(NSSize::new(
                0.,
                if self.shade.isFlipped() { 5. } else { -5. },
            ));
        }
    }
}

/// The card in a small window of its own. It floats over Safari and leaves the
/// keyboard there.
pub struct Pill {
    window: Retained<NSPanel>,
    /// The window shows them. Only a test presses them itself.
    #[cfg_attr(not(test), expect(dead_code))]
    views: Views,
}

impl Drop for Pill {
    fn drop(&mut self) {
        self.window.orderOut(None);
        self.window.close();
    }
}

impl Pill {
    /// Around the card, for its shadow.
    const RIM: f64 = 24.;

    pub fn new(proxy: &Proxy, id: TabId, site: &str, dark: bool) -> Option<Self> {
        let main = MainThreadMarker::new()?;
        let card = Rect::new(Self::RIM, Self::RIM, CARD[0], CARD[1]);
        let size = NSSize::new(card.w + 2. * Self::RIM, card.h + 2. * Self::RIM);
        let screen = NSScreen::mainScreen(main)?.visibleFrame();
        let at = NSPoint::new(
            screen.origin.x + (screen.size.width - size.width) / 2.,
            screen.origin.y + Self::RIM,
        );
        let window = NSPanel::initWithContentRect_styleMask_backing_defer(
            NSPanel::alloc(main),
            NSRect::new(at, size),
            NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel,
            NSBackingStoreType::Buffered,
            true,
        );
        // It belongs to this struct, not to AppKit's list of windows.
        unsafe { window.setReleasedWhenClosed(false) };
        window.setFloatingPanel(true);
        window.setLevel(NSFloatingWindowLevel);
        window.setHidesOnDeactivate(false);
        window.setOpaque(false);
        window.setHasShadow(false);
        window.setBackgroundColor(Some(&NSColor::clearColor()));
        window.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::FullScreenAuxiliary,
        );
        let guard = Rc::new(Cell::new(Some(Guard::new(Instant::now(), card))));
        let views = Views::new(main, proxy, id, &guard, Choice::Bring, true);
        views.stage.setFrame(NSRect::new(NSPoint::ZERO, size));
        window.contentView()?.addSubview(&views.stage);
        views.dress(dark);
        views.say(BACK, &format!("When you’re signed in to {site}."));
        views.draw(&anchor::pose(1., card, card, true), card);
        // A test shows nothing.
        #[cfg(not(test))]
        window.orderFrontRegardless();
        Some(Self { window, views })
    }

    #[cfg(test)]
    pub fn press(&self, go: bool) {
        unsafe {
            if go {
                &self.views.go
            } else {
                &self.views.close
            }
            .performClick(None)
        };
    }
}

/// Where the numbers of the field are counted from.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Spot {
    Page([f64; 4]),
    Window([f64; 4]),
    /// Not even the address field could be found. The corner of the page.
    Corner,
}

#[derive(Clone, Copy, PartialEq)]
enum Asked {
    Page(Instant),
    Bar(Instant),
    Answered,
}

pub struct Offer {
    tab: TabId,
    wish: Wish,
    views: Views,
    guard: Rc<Cell<Option<Guard>>>,
    monitor: Option<Retained<AnyObject>>,
    asked: Asked,
    spot: Option<Spot>,
    side: Option<Side>,
    /// What it says is about this.
    kind: Option<Passkey>,
    dark: Option<bool>,
    open: bool,
    /// How far it has come, from 0 to 1, and when that was.
    at: f64,
    last: Instant,
    drawn: Option<(Pose, Rect)>,
}

impl Drop for Offer {
    fn drop(&mut self) {
        self.deaf();
        self.views.stage.removeFromSuperview();
    }
}

impl Offer {
    fn new(tab: TabId, wish: Wish, proxy: &Proxy, now: Instant) -> Result<Self> {
        let main = MainThreadMarker::new().ok_or("Expected main thread")?;
        let guard = Rc::default();
        Ok(Self {
            tab,
            wish,
            views: Views::new(main, proxy, tab, &guard, Choice::Safari, false),
            guard,
            monitor: None,
            asked: Asked::Answered,
            spot: None,
            side: None,
            kind: None,
            dark: None,
            open: true,
            at: 0.,
            last: now,
            drawn: None,
        })
    }

    /// Escape, or a click anywhere else in this window, puts the offer away. The
    /// click still does what it was meant for.
    fn listen(&mut self, proxy: Proxy) {
        if self.monitor.is_some() {
            return;
        }
        let (body, id) = (self.views.body.clone(), self.tab);
        let handler = RcBlock::new(move |event: NonNull<NSEvent>| {
            // AppKit provides a valid event for the duration of the callback.
            let e = unsafe { event.as_ref() };
            let away = || proxy.send_event(Event::Offer(id, Choice::Close));
            let own = MainThreadMarker::new().and_then(|main| e.window(main));
            let Some(window) = own.filter(|w| body.window().as_ref() == Some(w)) else {
                return event.as_ptr();
            };
            if e.r#type() == NSEventType::KeyDown {
                if e.keyCode() == ESCAPE && !super::keyboard::in_palette(proxy.target.get()) {
                    let _ = away();
                    return std::ptr::null_mut();
                }
            } else if window.isKeyWindow() && !covers(&body, e.locationInWindow()) {
                let _ = away();
            }
            event.as_ptr()
        });
        self.monitor = unsafe {
            NSEvent::addLocalMonitorForEventsMatchingMask_handler(
                NSEventMask::KeyDown
                    | NSEventMask::LeftMouseDown
                    | NSEventMask::RightMouseDown
                    | NSEventMask::OtherMouseDown,
                &handler,
            )
        };
    }

    fn deaf(&mut self) {
        if let Some(monitor) = self.monitor.take() {
            unsafe { NSEvent::removeMonitor(&monitor) };
        }
    }

    fn window(&self) -> Option<Retained<NSWindow>> {
        self.views.stage.window()
    }

    /// Ask the page where its field is, and to say from now on where it goes.
    fn hold(&mut self, view: &WebView, proxy: Proxy, now: Instant) {
        let id = self.tab;
        self.asked = Asked::Page(now);
        ask(view, "hold", move |answer| {
            let at = answer.and_then(numbers);
            let _ = proxy.send_event(Event::Anchor(id, Hint::Field(at)));
        });
    }

    /// One of its buttons has the keyboard.
    fn has_keys(&self) -> bool {
        let first = self.window().and_then(|w| w.firstResponder());
        first.is_some_and(|first| {
            [&self.views.go, &self.views.close].into_iter().any(|key| {
                let key: &NSResponder = key;
                std::ptr::eq(&*first, key)
            })
        })
    }

    /// The keyboard stays where it is, so VoiceOver has to be told.
    fn announce(&self, title: &str, line: &str) {
        let Some(window) = self.window() else { return };
        unsafe {
            let words = text(&format!("{title}. {line}"));
            let info = NSDictionary::from_slices(
                &[NSAccessibilityAnnouncementKey],
                &[AsRef::<AnyObject>::as_ref(&*words)],
            );
            NSAccessibilityPostNotificationWithUserInfo(
                &window,
                NSAccessibilityAnnouncementRequestedNotification,
                Some(&info),
            );
        }
    }
}

impl Spot {
    /// Counted from the corner of what can be seen of the page.
    fn within(self, bounds: &Bounds, zoom: f64) -> Option<Rect> {
        let [left, top, ..] = bounds.clip.map(f64::from);
        Some(match self {
            Self::Page(at) => anchor::field(at, zoom)?.moved(-left, -top),
            Self::Window(at) => {
                let (x, y) = (f64::from(bounds.x) + left, f64::from(bounds.y) + top);
                anchor::field(at, 1.)?.moved(-x, -y)
            }
            Self::Corner => Rect::new(0., 0., 1., 1.),
        })
    }
}

fn covers(body: &NSView, at: NSPoint) -> bool {
    let at = body.convertPoint_fromView(at, None);
    let b = body.bounds();
    at.x >= b.origin.x
        && at.y >= b.origin.y
        && at.x < b.origin.x + b.size.width
        && at.y < b.origin.y + b.size.height
}

/// What can be seen of a page, by its width and height.
fn room(b: &Bounds) -> [f64; 2] {
    let [left, top, right, bottom] = b.clip;
    [
        f64::from(b.width.saturating_sub(left + right)),
        f64::from(b.height.saturating_sub(top + bottom)),
    ]
}

fn offered(now: Passkey) -> bool {
    !matches!(now, Passkey::None | Passkey::Dismissed)
}

/// A page asks once. After the offer was put away it can ask again only if
/// somebody has pressed something in the page since then.
#[derive(Debug, PartialEq)]
enum Turn {
    Show,
    /// Only the page's own view knows whether it was pressed.
    IfPressed,
    Ignore,
}

fn turn(now: Passkey, wish: Wish) -> Turn {
    match (now, wish) {
        (Passkey::None, _) => Turn::Show,
        (Passkey::Dismissed, Wish::Page) => Turn::IfPressed,
        _ => Turn::Ignore,
    }
}

const BACK: &str = "Bring sign-in back to floe";

/// The title and the one line under it.
fn words(
    now: Passkey,
    access: platform::Access,
    url: Option<&Url>,
    stayed: bool,
) -> (&'static str, String) {
    const TITLE: &str = "Sign in with Safari";
    let whole = url.is_some_and(|url| address::handoff(url).as_ref() == Some(url));
    let (title, line) = match (now, access) {
        (Passkey::Sent | Passkey::SentHome, _) => {
            let site = url.and_then(Site::of);
            let name = site.as_ref().map_or("this site", Site::name);
            return (BACK, format!("Copies only your {name} sign-in."));
        }
        (Passkey::Failed, _) => (
            "Safari didn’t open",
            "Try again, or sign in another way here.",
        ),
        (_, platform::Access::Authorized) => (TITLE, "Or choose the passkey option on this page."),
        _ if stayed => (TITLE, "It stayed in Safari. Use a password or code."),
        // The address holds a code or a token, which stays here.
        _ if !whole => (TITLE, "Starts on the site’s front page in Safari."),
        _ => (TITLE, "Then you bring the sign-in back to floe."),
    };
    (title, line.into())
}

impl Shell {
    /// A page, or a window in front of it, wants a passkey.
    pub(super) fn wanted(&mut self, id: TabId, wish: Wish) -> Result<()> {
        let Some(page) = self.pages.get(&id) else {
            return Ok(());
        };
        if !platform::passkeys().blocked() {
            return Ok(());
        }
        match turn(page.passkey, wish) {
            Turn::Show => self.wish(id, wish),
            Turn::IfPressed => {
                let proxy = self.proxy.for_window(self.window.id());
                ask(&page.view, "again", move |answer| {
                    let yes = answer.and_then(|a| a.downcast_ref::<NSNumber>());
                    if yes.is_some_and(|n| n.boolValue()) {
                        let _ = proxy.send_event(Event::PasskeyAgain(id));
                    }
                });
                Ok(())
            }
            Turn::Ignore => Ok(()),
        }
    }

    pub(super) fn wanted_again(&mut self, id: TabId) -> Result<()> {
        if (self.pages.get(&id)).is_some_and(|p| p.passkey == Passkey::Dismissed) {
            self.wish(id, Wish::Page)?;
        }
        Ok(())
    }

    pub(super) fn wish(&mut self, id: TabId, wish: Wish) -> Result<()> {
        if let Some(page) = self.pages.get_mut(&id).filter(|p| !offered(p.passkey)) {
            page.wish = wish;
            page.met = false;
        }
        // Safari has it already. What is left to offer is the way back.
        let sent = self.trip.as_ref().and_then(|t| t.offers(id));
        self.passkey(id, sent.unwrap_or(Passkey::Offered))
    }

    pub(super) fn anchor(&mut self, id: TabId, hint: Hint) -> Result<()> {
        let zoom = self.pages.get(&id).map_or(1., |p| f64::from(p.zoom) / 10.);
        let Some(offer) = self.offer.as_mut().filter(|o| o.tab == id) else {
            return Ok(());
        };
        match (hint, offer.asked) {
            (Hint::Field(at), Asked::Page(_)) => {
                match at.filter(|at| anchor::field(*at, zoom).is_some()) {
                    Some(at) => {
                        offer.spot = Some(Spot::Page(at));
                        offer.asked = Asked::Answered;
                    }
                    None => self.ask_bar(id)?,
                }
            }
            (Hint::Bar(at), Asked::Bar(_)) => {
                let at = at.filter(|at| anchor::field(*at, 1.).is_some());
                offer.spot = Some(at.map_or(Spot::Corner, Spot::Window));
                offer.asked = Asked::Answered;
            }
            (Hint::Moved(at), _) if anchor::field(at, zoom).is_some() => {
                if let Some(Spot::Page(was)) = &mut offer.spot {
                    *was = at;
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn ask_bar(&mut self, id: TabId) -> Result<()> {
        if let Some(offer) = &mut self.offer {
            offer.asked = Asked::Bar(Instant::now());
        }
        let proxy = self.proxy.for_window(self.window.id());
        let main = MainThreadMarker::new().ok_or("Expected main thread")?;
        let own = unsafe { WKContentWorld::pageWorld(main) };
        run(&self.chrome, "passkeySpot()", &own, move |answer| {
            let at = answer.and_then(numbers);
            let _ = proxy.send_event(Event::Anchor(id, Hint::Bar(at)));
        });
        Ok(())
    }

    /// Bring what can be seen in step with `Page::passkey`. Runs on every turn of
    /// the event loop and says when it wants to run again.
    pub(super) fn show_offer(&mut self, now: Instant) -> Option<Instant> {
        self.expire_trip(now);
        self.expire_import(now);
        let id = self.model.current().active;
        let stayed = self.stayed(id, now);
        let bounds = (self.placed.iter())
            .find(|p| p.id == id && !self.setup && self.pages.contains_key(&id))
            .map(|p| p.bounds);
        // It belongs to its page and goes with it.
        if (self.offer.as_ref()).is_some_and(|o| o.tab != id || bounds.is_none()) {
            self.drop_offer();
        }
        let bounds = bounds?;
        if !offered(self.pages[&id].passkey) && self.offer.is_none() {
            return None;
        }
        if self.offer.is_none() && self.begin_offer(id, now).is_err() {
            return None;
        }
        let still = self.motion == Some(true);
        let (page, offer) = (self.pages.get_mut(&id)?, self.offer.as_mut()?);
        let open = offered(page.passkey);
        if open != offer.open {
            // While it was going away it was asked for again, or the other way round.
            offer.open = open;
            if open {
                offer.listen(self.proxy.for_window(self.window.id()));
                offer.wish = page.wish;
                if page.wish == Wish::Page || matches!(offer.spot, Some(Spot::Page(_))) {
                    offer.hold(&page.view, self.proxy.for_window(self.window.id()), now);
                }
            } else {
                offer.deaf();
                ask(&page.view, "drop", |_| {});
                if offer.has_keys() {
                    let _ = match offer.wish {
                        Wish::Person { .. } => self.chrome.focus(),
                        _ => page.view.focus(),
                    };
                }
            }
        }
        if let Asked::Page(since) | Asked::Bar(since) = offer.asked {
            offer.last = now;
            if now < since + PATIENCE {
                return Some(since + PATIENCE);
            }
            if matches!(offer.asked, Asked::Page(_)) {
                self.ask_bar(id).ok()?;
                return Some(now + PATIENCE);
            }
            (offer.spot, offer.asked) = (Some(Spot::Corner), Asked::Answered);
        }

        let first = offer.drawn.is_none();
        if first {
            offer.last = now;
            page.frame.cover(&offer.views.stage);
            offer.listen(self.proxy.for_window(self.window.id()));
            // A tab that comes back has its offer already.
            if page.met {
                offer.at = 1.;
            }
        }
        let goal = if open { 1. } else { 0. };
        let whole = match (still, open) {
            (true, _) => anchor::FADE,
            (_, true) => anchor::OPEN,
            (_, false) => anchor::SHUT,
        };
        let step = now.saturating_duration_since(offer.last).as_secs_f64() / whole.as_secs_f64();
        offer.last = now;
        offer.at = if open {
            (offer.at + step).min(goal)
        } else {
            (offer.at - step).max(goal)
        };
        if !open && offer.at <= 0. {
            page.met = false;
            self.drop_offer();
            return None;
        }

        if open && offer.kind != Some(page.passkey) {
            let url = platform::shown(&page.view).and_then(|url| Url::parse(&url).ok());
            let (title, line) = words(page.passkey, platform::passkeys(), url.as_ref(), stayed);
            offer.views.say(title, &line);
            if !page.met || offer.kind.is_some() {
                offer.announce(title, &line);
            }
            // It means something else now. A second click on it does nothing.
            if offer.kind.is_some() {
                offer.guard.set(None);
            }
            offer.kind = Some(page.passkey);
        }
        page.met |= open;
        if offer.dark.replace(self.dark) != Some(self.dark) {
            offer.views.dress(self.dark);
        }
        page.frame.cover(&offer.views.stage);
        let field = offer.spot?.within(&bounds, f64::from(page.zoom) / 10.)?;
        let (card, side) = anchor::place(field, room(&bounds), CARD, offer.side);
        offer.side = Some(side);
        let mut guard = (offer.guard.get()).unwrap_or_else(|| Guard::new(now, card));
        guard.moved(now, card);
        offer.guard.set(Some(guard));
        let pose = anchor::pose(offer.at, field, card, still);
        if offer.drawn != Some((pose, card)) {
            offer.views.draw(&pose, card);
            offer.drawn = Some((pose, card));
        }
        if first && matches!(offer.wish, Wish::Person { keys: true }) {
            for key in [&offer.views.go, &offer.views.close] {
                key.ivars().keys.set(true);
            }
            if let Some(window) = offer.window() {
                window.makeFirstResponder(Some(&offer.views.go));
            }
        }
        (offer.at != goal).then(|| now + FRAME)
    }

    fn begin_offer(&mut self, id: TabId, now: Instant) -> Result<()> {
        let page: &Page = self.pages.get(&id).ok_or("No page")?;
        let proxy = self.proxy.for_window(self.window.id());
        self.offer = Some(Offer::new(id, page.wish, &proxy, now)?);
        if page.wish != Wish::Page {
            return self.ask_bar(id);
        }
        if let Some(offer) = &mut self.offer {
            offer.hold(&page.view, proxy, now);
        }
        Ok(())
    }

    /// Another page takes the place of this one. What was offered to the old one
    /// never lies over the new one.
    pub(super) fn leave_offer(&mut self, id: TabId) {
        let _ = self.leave_trip(id);
        if let Some(page) = self.pages.get_mut(&id) {
            page.passkey = Passkey::None;
            page.met = false;
        }
        if self.offer.as_ref().is_some_and(|o| o.tab == id) {
            self.drop_offer();
        }
    }

    /// At once, without a movement.
    fn drop_offer(&mut self) {
        let Some(offer) = self.offer.take() else {
            return;
        };
        if offer.has_keys() {
            let _ = self.chrome.focus();
        }
        if let Some(page) = self.pages.get(&offer.tab) {
            ask(&page.view, "drop", |_| {});
        }
    }
}

#[cfg(test)]
pub mod test {
    use super::*;

    /// The card, what can be seen of the page, and how far the card has come.
    pub fn seen(shell: &Shell) -> Option<(Rect, [f64; 2], f64)> {
        let offer = shell.offer.as_ref()?;
        let (_, card) = offer.drawn?;
        let size = offer.views.stage.frame().size;
        Some((card, [size.width, size.height], offer.at))
    }

    pub fn says(shell: &Shell) -> [String; 2] {
        let face = shell.offer.as_ref().and_then(|o| {
            let face = o.views.go.ivars().face.as_ref()?;
            Some([&face.title, &face.line].map(|t| t.stringValue().to_string()))
        });
        face.unwrap_or_default()
    }

    /// What a press on the button does, from AppKit's side.
    pub fn press(shell: &Shell, safari: bool) {
        if let Some(offer) = &shell.offer {
            let views = &offer.views;
            unsafe { if safari { &views.go } else { &views.close }.performClick(None) };
        }
    }

    /// Clicks beside the card belong to the page, and those on it never do.
    pub fn owns(shell: &Shell, x: f64, y: f64) -> bool {
        let stage = &shell.offer.as_ref().unwrap().views.stage;
        let at =
            stage.convertPoint_toView(NSPoint::new(x, y), unsafe { stage.superview() }.as_deref());
        stage.hitTest(at).is_some()
    }
}

#[test]
fn only_a_press_brings_back_an_offer_that_was_put_away() {
    for wish in [Wish::Page, Wish::Behind] {
        assert_eq!(turn(Passkey::None, wish), Turn::Show);
        for now in [
            Passkey::Offered,
            Passkey::Sent,
            Passkey::SentHome,
            Passkey::Failed,
        ] {
            assert_eq!(turn(now, wish), Turn::Ignore);
        }
    }
    assert_eq!(turn(Passkey::Dismissed, Wish::Page), Turn::IfPressed);
    assert_eq!(turn(Passkey::Dismissed, Wish::Behind), Turn::Ignore);
}

#[test]
fn the_offer_says_where_the_sign_in_goes() {
    use platform::Access::{Authorized, Unsupported};
    let url = |s| Url::parse(s).unwrap();
    let line = |now, access, s| words(now, access, Some(&url(s)), false).1;
    let plain = "https://github.com/login";
    let private = "https://github.com/login?code=private";
    assert!(line(Passkey::Offered, Unsupported, plain).contains("back to floe"));
    for now in [Passkey::Sent, Passkey::SentHome] {
        assert!(line(now, Unsupported, private).contains("only your github.com sign-in"));
    }
    let stayed = words(Passkey::Offered, Unsupported, Some(&url(plain)), true);
    assert!(stayed.1.contains("stayed in Safari"));
    assert!(line(Passkey::Offered, Unsupported, private).contains("front page"));
    assert!(line(Passkey::Offered, Authorized, plain).contains("on this page"));
    assert_eq!(
        words(Passkey::Failed, Unsupported, None, false).0,
        "Safari didn’t open"
    );
}

#[test]
fn the_field_is_counted_from_what_can_be_seen() {
    let bounds = Bounds {
        x: 0,
        y: 94,
        width: 1200,
        height: 700,
        clip: [256, 0, 0, 0],
        round: 0.,
    };
    assert_eq!(room(&bounds), [944., 700.]);
    let at = |spot: Spot, zoom| spot.within(&bounds, zoom).unwrap();
    // A sidebar lies over the left side of the page.
    let field = Spot::Page([400., 100., 200., 30.]);
    assert_eq!(at(field, 1.), Rect::new(144., 100., 200., 30.));
    assert_eq!(at(field, 2.), Rect::new(544., 200., 400., 60.));
    // The address field is above the page, so the card comes out from under it.
    let bar = at(Spot::Window([700., 55., 28., 28.]), 2.);
    assert_eq!(bar, Rect::new(444., -39., 28., 28.));
    let (card, side) = anchor::place(bar, room(&bounds), CARD, None);
    assert_eq!((card.x, card.y, side), (444., 8., Side::Below));
    assert_eq!(Spot::Page([0., 0., 0., 0.]).within(&bounds, 1.), None);
}
