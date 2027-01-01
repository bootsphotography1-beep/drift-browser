//! The host of the vault: between `floe::vault`, which does everything secret on a
//! worker, and the sealed chrome, which only ever learns what it has to show. A
//! page can bring a prompt or a menu up. It can never press anything in one, and is
//! never told what was in it. See docs/security/vault-ui.md.
mod native;
mod prompt;
#[cfg(test)]
mod tests;
mod watch;

use super::{
    import::Store,
    keyboard,
    passwords::{self, About as Place, Form, Kind},
    Bounds, Event, Result, Shell, TabId, Url, SETTINGS,
};
use floe::vault::{
    self, Brand, Cancellation, Entry, Error, Fields, Fill, FillCompletion, FillPermit, Frame,
    Gesture, Offer, Origin, Preparation, Prompt, Review, Scope, Selection, Summary, Target, Vault,
    DISPLAY_WINDOW,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant, SystemTime},
};
use uuid::Uuid;
use watch::{Shown, Watch};
use zeroize::Zeroizing;

type Secret = Zeroizing<String>;
type Checked<T> = vault::Result<T>;

/// A menu that nobody touches, as long as the older one.
const MENU: Duration = Duration::from_secs(60);
/// The list of the screen: without use, and at the very most.
const IDLE: Duration = Duration::from_secs(30);
const MOST: Duration = Duration::from_secs(300);
/// After somebody has closed a menu, its page cannot bring up the next one at once.
const QUIET: Duration = Duration::from_secs(2);
const AFTER: &str = include_str!("after.js");
/// The view of the prompt, with 8 px around the slab. The question about the
/// camera hangs from the address field with the same measures.
const WIDE: f64 = 344.;

thread_local! {
    /// One vault per container for all windows, which share this thread.
    static VAULTS: RefCell<HashMap<Scope, Arc<Vault>>> = RefCell::default();
    static COUNT: Cell<u64> = const { Cell::new(0) };
}

fn count() -> u64 {
    COUNT.set(COUNT.get() + 1);
    COUNT.get()
}

pub(super) fn end_session() {
    VAULTS.with_borrow(|all| all.values().for_each(|vault| vault.lock()));
    native::take_back();
}

fn vault_of(scope: Scope) -> Checked<Arc<Vault>> {
    VAULTS.with_borrow_mut(|all| {
        if let Some(vault) = all.get(&scope) {
            return Ok(vault.clone());
        }
        let vault = Vault::for_container(scope)?;
        all.insert(scope, vault.clone());
        Ok(vault)
    })
}

/// Where the core keeps this container. It has no question for "is there one".
fn file(scope: Scope) -> Option<PathBuf> {
    let name = scope.map_or("personal".into(), |id| Uuid::from_bytes(id).to_string());
    Some(floe::preferences::path()?.with_file_name(format!("vault-{name}.bin")))
}

pub(super) fn exists(scope: Scope) -> bool {
    file(scope).is_some_and(|f| f.exists())
}

/// A deleted container takes its vault along. The key that is left in the system's
/// store opens nothing.
pub(super) fn erase(scope: Scope) -> std::io::Result<()> {
    if let Some(vault) = VAULTS.with_borrow_mut(|all| all.remove(&scope)) {
        vault.lock();
    }
    match file(scope).map(std::fs::remove_file) {
        Some(Err(e)) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

fn code(error: &Error) -> &'static str {
    match error {
        Error::Denied => "denied",
        Error::Unavailable => "unavailable",
        Error::Invalid => "invalid",
        Error::UnsafeSite => "unsafe",
        Error::Stale => "stale",
        Error::Conflict => "conflict",
        Error::Corrupt => "corrupt",
        Error::Full => "full",
        Error::Storage => "storage",
    }
}

fn brand(brand: Brand) -> &'static str {
    match brand {
        Brand::Visa => "visa",
        Brand::Mastercard => "mastercard",
        Brand::Amex => "amex",
        Brand::Discover => "discover",
        Brand::Other => "other",
    }
}

fn secret<'de, D: serde::Deserializer<'de>>(input: D) -> std::result::Result<Secret, D::Error> {
    String::deserialize(input).map(Secret::new)
}

#[derive(Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(super) enum Field {
    User,
    Password,
    Number,
    Holder,
}

/// Only the sealed chrome can send these, after a press it has seen itself.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Action {
    Review(String),
    Accept(String),
    Later(String),
    Never(String),
    Cancel(String),
    Suggest(String),
    Fill(String, usize),
    FillCard(String, usize, #[serde(deserialize_with = "secret")] Secret),
    Height(String, u32),
    /// The keyboard goes from the address field into the prompt.
    Focus(String),
    /// Where the address field is, and the middle of the key in it.
    Spot(String, [f64; 5]),
    Open,
    Create,
    Unlock,
    Lock,
    Stop,
    Stay(String),
    Reveal(String, usize),
    Copy(String, usize, Field),
    Delete(String, usize),
    Passphrase,
    Backup,
    Restore,
    Migrate,
    AddLogin(String, String, String),
    AddCard(
        String,
        String,
        String,
        #[serde(deserialize_with = "secret")] Secret,
        u8,
        u16,
    ),
    EditLogin(String, usize, String),
    EditCard(
        String,
        usize,
        String,
        #[serde(deserialize_with = "secret")] Secret,
        u8,
        u16,
    ),
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Sort {
    Login(String),
    Card(Brand, String),
}

/// What the chrome may show without another check.
#[derive(Clone)]
pub(super) struct Row {
    selection: Selection,
    site: String,
    eligible: bool,
    sort: Sort,
}

impl Row {
    fn of(row: vault::Row<'_>) -> Self {
        Self {
            selection: row.selection,
            site: row.origin.as_str().into(),
            eligible: row.origin.eligible(),
            sort: match row.summary {
                Summary::Login(user) => Sort::Login(user.into()),
                Summary::Card(mask) => Sort::Card(
                    mask.brand,
                    String::from_utf8_lossy(&mask.last_four).into_owned(),
                ),
            },
        }
    }

    fn json(&self, index: usize) -> Value {
        let mut row = match &self.sort {
            Sort::Login(user) => json!({ "user": user }),
            Sort::Card(kind, last) => json!({ "brand": brand(*kind), "last4": last }),
        };
        row["index"] = json!(index);
        row["site"] = json!(self.site);
        row["name"] = json!(Url::parse(&self.site)
            .ok()
            .and_then(|u| Some(u.host_str()?.to_owned())));
        row["eligible"] = json!(self.eligible);
        row
    }
}

/// Only for a row that was typed in here a moment ago. The core works it out for
/// every other one.
fn sort_of_card(number: &str) -> Sort {
    let kind = match number.as_bytes() {
        [b'4', ..] => Brand::Visa,
        [b'3', b'4' | b'7', ..] => Brand::Amex,
        [b'5', b'1'..=b'5', ..] => Brand::Mastercard,
        [b'2', ..]
            if number
                .get(..4)
                .is_some_and(|n| ("2221"..="2720").contains(&n)) =>
        {
            Brand::Mastercard
        }
        [b'6', b'5', ..] | [b'6', b'0', b'1', b'1', ..] | [b'6', b'4', b'4'..=b'9', ..] => {
            Brand::Discover
        }
        _ => Brand::Other,
    };
    let last = number.len().saturating_sub(4);
    Sort::Card(kind, number.get(last..).unwrap_or_default().into())
}

/// What came of a job. Whatever is secret in it wipes itself, also when nobody is
/// there any more to take it.
pub(super) enum Outcome {
    Created,
    Rows(Vec<Row>, bool),
    Reviewed(Box<Review>),
    Accepted(bool),
    Permit(Box<Preparation>),
    Reveal(Secret),
    Managed(String),
    Copy(Secret),
    Put(Option<usize>, Box<Row>),
    Gone(usize),
}

pub(super) enum News {
    Done(Uuid, Checked<Outcome>),
    /// What the engine says about the form right before it is filled.
    Ready(Uuid, String),
    Filled(Uuid, String),
    /// A status, and whether a new document came with it.
    Answer(TabId, u16, bool),
    Session(TabId, u64, u64),
    Shown(TabId, u64, String),
}

/// Which surface asked, by its token.
#[derive(Clone, PartialEq, Debug)]
enum Asker {
    First,
    Float(String),
    Screen,
}

struct Job {
    id: Uuid,
    asker: Asker,
    /// Where somebody was when they asked. The answer is for nowhere else.
    place: (Scope, TabId, u64),
    cancel: Cancellation,
}

/// A fill on its way into the page.
struct Going {
    name_only: bool,
    recipient: passwords::wire::Recipient,
    id: Uuid,
    tab: TabId,
    key: String,
    permit: Option<FillPermit>,
    completion: Option<FillCompletion>,
    /// The form as it was when the values went in.
    place: Option<Place>,
    since: Instant,
}

enum What {
    Prompt {
        watch: Box<Option<Watch>>,
        offer: Option<Offer>,
        site: String,
    },
    Menu {
        name_only: bool,
        recipient: passwords::wire::Recipient,
        target: Box<Target>,
        key: String,
        rows: Vec<Selection>,
    },
}

/// The one surface that floats over the page.
struct Float {
    tab: TabId,
    space: u64,
    token: String,
    since: Instant,
    life: Duration,
    /// What the chrome was told, without any secret.
    data: Value,
    /// The field it hangs from, and the part of the window it has to stay in.
    spot: [f64; 4],
    within: [f64; 4],
    height: f64,
    what: What,
    /// When what is behind it was last asked for, and if that has changed since.
    #[cfg(windows)]
    behind: (Option<Instant>, bool),
}

/// One of the views that floe's own covers: of which question, which one of how many,
/// and where it lies, seen from there.
#[cfg(windows)]
#[derive(Debug)]
pub(super) struct Behind {
    token: String,
    index: usize,
    of: usize,
    at: [i32; 4],
}

struct List {
    tab: TabId,
    space: u64,
    token: String,
    opened: Instant,
    used: Instant,
    rows: Vec<Row>,
}

pub(super) struct Locker {
    window: u64,
    float: Option<Float>,
    list: Option<List>,
    job: Option<Job>,
    going: Option<Going>,
    watches: HashMap<TabId, (Watch, Option<native::Answers>)>,
    /// The tab in which a menu was closed last.
    closed: Option<(TabId, Instant)>,
    /// By both clocks. Only the one on the wall goes on while the computer sleeps.
    seen: (Duration, SystemTime),
}

impl Default for Locker {
    fn default() -> Self {
        Self {
            window: count(),
            float: None,
            list: None,
            job: None,
            going: None,
            watches: HashMap::new(),
            closed: None,
            seen: (native::awake(), SystemTime::now()),
        }
    }
}

impl Locker {
    /// Two windows can have a tab of the same number, and the core has one place
    /// for each.
    fn slot(&self, tab: TabId) -> u64 {
        self.window << 40 | tab & ((1 << 40) - 1)
    }

    pub fn floating(&self) -> bool {
        self.float.is_some()
    }

    pub fn state(&self) -> Option<Value> {
        self.float.as_ref().map(|f| f.data.clone())
    }

    pub fn bounds(&self, width: f64, height: f64) -> Option<Bounds> {
        let f = self.float.as_ref()?;
        Some(match f.what {
            What::Prompt { .. } => prompt_bounds(f.spot, f.height, width, height),
            What::Menu { .. } => menu_bounds(f.spot, f.within, f.height, width, height).0,
        })
    }

    /// Its answer comes to nobody.
    fn stop(&mut self, of: impl Fn(&Asker) -> bool) {
        if let Some(job) = self.job.take_if(|j| of(&j.asker)) {
            job.cancel.cancel();
        }
    }

    pub fn clear_float(&mut self) -> bool {
        self.stop(|a| matches!(a, Asker::Float(_)));
        self.hold();
        self.float.take().is_some()
    }

    /// Nothing goes into a page any more that has not gone yet.
    fn hold(&mut self) {
        self.going.take_if(|g| g.permit.is_some());
    }

    /// The page of this tab is gone.
    pub fn forget(&mut self, tab: TabId) {
        self.watches.remove(&tab);
        self.going.take_if(|g| g.tab == tab);
        let slot = self.slot(tab);
        VAULTS.with_borrow(|all| all.values().for_each(|v| v.dismiss_tab(slot)));
    }

    fn row(&self, token: &str, index: usize) -> Option<&Row> {
        (self.list.as_ref())
            .filter(|l| l.token == token)?
            .rows
            .get(index)
    }
}

fn sane(n: f64) -> f64 {
    if n.is_finite() {
        n.clamp(0., 1e5)
    } else {
        0.
    }
}

/// If floe's own view lies over another one, now or once it has grown to its longest.
#[cfg(any(windows, test))]
fn covers([x, y, w, h]: [i32; 4], up: bool, [left, top, wide, high]: [i32; 4]) -> bool {
    let from = if up { y + h - 480 } else { y };
    left < x + w && left + wide > x && top < from + 480 && top + high > from
}

/// Where another view lies, seen from floe's own. A view that opens upwards grows at
/// its top, so there it is the lower edge that stays and that places count from.
#[cfg(any(windows, test))]
fn seen_from([x, y, _, h]: [i32; 4], up: bool, [left, top, wide, high]: [i32; 4]) -> [i32; 4] {
    [left - x, top - if up { y + h } else { y }, wide, high]
}

/// Under the address field, below the key in it. The sidebar has a narrow field,
/// and there the view starts where the field does.
fn prompt_bounds([x, y, w, h]: [f64; 4], tall: f64, width: f64, height: f64) -> Bounds {
    let left = if w > WIDE { x + w + 8. - WIDE } else { x - 8. };
    let top = (y + h - 2.).min((height - 120.).max(0.)).max(0.);
    Bounds {
        x: left.clamp(0., (width - WIDE).max(0.)) as i32,
        y: top as i32,
        width: WIDE.min(width).max(1.) as u32,
        height: tall.min(height - top).max(1.) as u32,
        ..Default::default()
    }
}

/// Under the field in the page, or over it where there is more room. Never outside
/// of the page, which could otherwise cover floe's own controls with it.
fn menu_bounds(
    [x, y, w, h]: [f64; 4],
    [left, top, wide, high]: [f64; 4],
    tall: f64,
    width: f64,
    height: f64,
) -> (Bounds, bool) {
    let (right, bottom) = ((left + wide).min(width), (top + high).min(height));
    let across = w.clamp(220., 480.).min((right - left).max(1.)) + 16.;
    let (under, over) = (bottom - (y + h), y - top);
    let up = under < tall && over > under;
    // 8 px of the view are room for the shade, and 4 px part it from the field.
    let start = if up { y - tall + 4. } else { y + h - 4. };
    let from = start.max(top).min((bottom - 40.).max(top));
    let bounds = Bounds {
        x: (x - 8.).min(right - across).max(left) as i32,
        y: from as i32,
        width: across.min(width) as u32,
        height: tall.min(bottom - from).max(1.) as u32,
        ..Default::default()
    };
    (bounds, up)
}

/// The number of a document, from the key that only its own script and the host know.
fn document(key: &str) -> Option<u64> {
    let id = Uuid::parse_str(key.strip_prefix("_floe_")?).ok()?;
    Some(id.as_u64_pair().0 ^ id.as_u64_pair().1)
}

/// Guarded once more inside the page: the document, its origin and the very form.
/// `name` is one of the things that detect.js has put on that key, or nothing.
fn call(site: &str, key: &str, name: &str, args: &str) -> Secret {
    Secret::new(format!(
        "window===top && location.origin==={} ? (window[{}]?.{name}({args}) ?? null) : null",
        json!(site),
        json!(key),
    ))
}

/// Read or change one thing on a worker, and turn it into what the chrome gets.
fn revealed(gesture: Gesture, row: Row) -> Checked<Outcome> {
    let mut value = None;
    gesture.reveal(row.selection, |entry| {
        value = Some(Secret::new(match entry {
            Entry::Login { password, .. } => password.to_owned(),
            Entry::Card {
                number,
                name,
                month,
                year,
            } => format!("{name}  {number}  {month:02}/{year}"),
        }));
    })?;
    value.map(Outcome::Reveal).ok_or(Error::Stale)
}

// Bind this to the originally selected step, never the page's last reply.
// The renderer of a username-only step must never receive the password.
fn login_fields<'a>(
    name_only: bool,
    user: &'a str,
    password: &'a str,
    form: u64,
) -> (&'a str, Option<&'a str>, u64) {
    (user, (!name_only).then_some(password), form)
}

fn copied(gesture: Gesture, row: Row, field: Field) -> Checked<Outcome> {
    let mut value = None;
    gesture.reveal(row.selection, |entry| {
        value = match (entry, field) {
            (Entry::Login { username, .. }, Field::User) => Some(username),
            (Entry::Login { password, .. }, Field::Password) => Some(password),
            (Entry::Card { number, .. }, Field::Number) => Some(number),
            (Entry::Card { name, .. }, Field::Holder) => Some(name),
            _ => None,
        }
        .map(|v| Secret::new(v.to_owned()));
    })?;
    value.map(Outcome::Copy).ok_or(Error::Invalid)
}

/// Add an entry, or replace the one at an index.
fn written(
    gesture: Gesture,
    old: Option<(usize, Selection)>,
    site: &str,
    entry: Entry<'_>,
) -> Checked<Outcome> {
    let origin = Origin::parse(site)?;
    let selection = match old {
        Some((_, old)) => gesture.edit(old, &origin, entry)?,
        None => gesture.save(&origin, entry)?,
    };
    let sort = match entry {
        Entry::Login { username, .. } => Sort::Login(username.into()),
        Entry::Card { number, .. } => sort_of_card(number),
    };
    let row = Row {
        selection,
        site: origin.as_str().into(),
        eligible: origin.eligible(),
        sort,
    };
    Ok(Outcome::Put(old.map(|o| o.0), Box::new(row)))
}

impl Shell {
    fn scope(&self) -> Scope {
        self.model.current().profile
    }

    fn spot(&self) -> (Scope, TabId, u64) {
        let ws = self.model.current();
        (ws.profile, ws.active, ws.id)
    }

    fn prompt_owner(&self) -> isize {
        #[cfg(windows)]
        {
            self.owner()
        }
        #[cfg(target_os = "macos")]
        {
            0
        }
    }

    pub(super) fn vault_gesture(&self, scope: Scope) -> Checked<Gesture> {
        let owner = self.prompt_owner();
        let vault = vault_of(scope)?;
        Ok(vault
            .user_gesture(
                #[cfg(windows)]
                owner,
            )
            .with_prompt(move |purpose| prompt::ask(owner, purpose)))
    }

    pub(super) fn save_first(
        &mut self,
        site: String,
        user: String,
        password: Secret,
    ) -> Result<()> {
        if Store::for_profile(self.scope())?.blocked(&site)? {
            return Ok(());
        }
        self.work(Asker::First, move |gesture| {
            gesture.create_with_login(&Origin::parse(&site)?, &user, &password)?;
            Ok(Outcome::Created)
        })
    }

    /// Run one job for a surface. The press that led here is the only one it has.
    fn work(
        &mut self,
        asker: Asker,
        op: impl FnOnce(Gesture) -> Checked<Outcome> + Send + 'static,
    ) -> Result<()> {
        if self.locker.job.is_some() || self.vault.busy() {
            return Ok(());
        }
        let id = Uuid::new_v4();
        let place = self.spot();
        let gesture = match self.vault_gesture(place.0) {
            Ok(gesture) => gesture,
            Err(error) => {
                self.locker.job = Some(Job {
                    id,
                    asker,
                    place,
                    cancel: Cancellation::default(),
                });
                return self.done(id, Err(error));
            }
        };
        self.locker.job = Some(Job {
            id,
            asker,
            place,
            cancel: gesture.cancellation(),
        });
        let (tx, window) = (self.proxy.sender.clone(), self.window.id());
        let started = std::thread::Builder::new()
            .name("vault".into())
            .spawn(move || {
                let news = News::Done(id, op(gesture));
                let _ = tx.send_event((window, Event::Locker(news)));
            });
        if started.is_err() {
            return self.done(id, Err(Error::Unavailable));
        }
        Ok(())
    }

    /// Tell the floating view what is new, and keep it for when it opens.
    /// Every view is a window of its own on Windows, and none can blur what is under
    /// it. So the prompt and the menu get pictures of the views that they cover. The page cannot
    /// tell, and they go to nobody but floe's own view. A page that scrolls is asked
    /// again, and one that has just opened may still be painting.
    #[cfg(windows)]
    pub(super) fn look_behind(&mut self, all: bool) {
        let own = self.palette_bounds();
        let Some(float) = &mut self.locker.float else {
            return;
        };
        let shown = self.palette.as_ref().is_some_and(|p| p.shown && p.ready);
        if !shown || !self.prefs.glass {
            return;
        }
        if !all && (float.behind.0).is_some_and(|at| at.elapsed() < Duration::from_millis(125)) {
            float.behind.1 = true;
            return;
        }
        float.behind = (Some(Instant::now()), false);
        let at = own.position.to_logical::<i32>(1.);
        let size = (self.window.inner_size()).to_logical::<i32>(self.window.scale_factor());
        let high = own.size.to_logical::<i32>(1.);
        let own = [at.x, at.y, high.width, high.height];
        let up = float.data["up"] == true;
        let mut views: Vec<(&wry::WebView, _)> =
            vec![(&self.chrome, [0, 0, size.width, size.height])];
        for p in &self.placed {
            let b = p.bounds;
            let (w, h) = (b.width as i32, b.height as i32);
            let at = [b.x, b.y, w, h];
            if let Some(page) = (self.pages.get(&p.id)).filter(|_| covers(own, up, at)) {
                views.push((&page.view, at));
            }
        }
        let of = views.len();
        // floe's own view behind it stays as it is.
        for (index, (view, at)) in views.into_iter().enumerate().skip(usize::from(!all)) {
            let behind = Behind {
                token: float.token.clone(),
                index,
                of,
                at: seen_from(own, up, at),
            };
            let _ = super::platform::sample(view, self.proxy.clone(), move |jpeg| {
                Event::Behind(behind, jpeg)
            });
        }
    }

    #[cfg(windows)]
    pub(super) fn show_behind(&self, behind: &Behind, jpeg: &str) -> Result<()> {
        let here = (self.locker.float.as_ref()).is_some_and(|f| f.token == behind.token);
        if let Some(palette) = (self.palette.as_ref()).filter(|p| here && p.shown && p.ready) {
            let Behind {
                token,
                index,
                of,
                at,
            } = behind;
            palette.view.evaluate_script(&format!(
                "window.vaultBehind({},{index},{of},{at:?},'{jpeg}')",
                json!(token)
            ))?;
        }
        Ok(())
    }

    fn tell_float(&mut self, changes: Value) -> Result<()> {
        let Some(float) = &mut self.locker.float else {
            return Ok(());
        };
        if let (Some(data), Value::Object(new)) = (float.data.as_object_mut(), &changes) {
            data.extend(new.clone());
        }
        if let Some(palette) = self.palette.as_ref().filter(|p| p.shown && p.ready) {
            palette.view.evaluate_script(&format!(
                "window.vaultUpdate({},{changes})",
                json!(float.token)
            ))?;
        }
        Ok(())
    }

    fn tell_screen(&self, data: Value) -> Result<()> {
        Ok(self
            .chrome
            .evaluate_script(&format!("window.vaultScreen({data})"))?)
    }

    fn tell_done(&self, what: &str, error: Option<&str>) -> Result<()> {
        let token = self.locker.list.as_ref().map(|l| &l.token);
        let args = serde_json::to_string(&(token, what, error))?;
        Ok(self
            .chrome
            .evaluate_script(&format!("window.vaultDone(...{args})"))?)
    }

    fn tell_list(&mut self) -> Result<()> {
        let Some(list) = &mut self.locker.list else {
            return Ok(());
        };
        list.token = Uuid::new_v4().to_string();
        let rows: Vec<_> = (list.rows.iter().enumerate())
            .map(|(i, r)| r.json(i))
            .collect();
        let data = json!({ "phase": "open", "token": list.token, "rows": rows });
        self.tell_screen(data)
    }

    /// What the screen shows without a list.
    fn tell_locked(&self) -> Result<()> {
        let phase = if exists(self.scope()) {
            "locked"
        } else {
            "none"
        };
        let earlier = Store::for_profile(self.scope())?
            .has_logins()
            .unwrap_or(true);
        self.tell_screen(json!({ "phase": phase, "earlier":earlier }))
    }

    fn lock_list(&mut self) -> Result<()> {
        self.locker.stop(|a| *a == Asker::Screen);
        if self.locker.list.take().is_some() {
            self.tell_locked()?;
        }
        Ok(())
    }

    /// The screen is locked, or the computer has slept. Everything goes, in every
    /// container, and with it whatever a page has submitted.
    fn lock_vaults(&mut self) -> Result<()> {
        VAULTS.with_borrow(|all| all.values().for_each(|v| v.lock()));
        self.locker.stop(|_| true);
        self.locker.watches.clear();
        self.locker.going = None;
        native::take_back();
        if self.locker.floating() {
            self.hide_palette()?;
        }
        self.lock_list()
    }

    /// The form as the host knows it now. The page only adds where it goes and the
    /// number of its form, and both can only make the core refuse.
    fn target(&self, tab: TabId, site: &str, key: &str, place: &Place) -> Checked<Target> {
        let committed = self.vault_url(tab).ok_or(Error::UnsafeSite)?;
        let actions: Vec<&str> = place.actions.iter().map(String::as_str).collect();
        Target::check(Frame {
            scope: self.scope(),
            tab: self.locker.slot(tab),
            document: document(key).ok_or(Error::UnsafeSite)?,
            form: place.form,
            visible_secure_main_frame: true, // vault_url() answers for no other page
            committed: &committed,
            sender: site,
            actions: &actions,
        })
    }

    /// Every fill goes through the vault. Only the initial save can provision it.
    pub(super) fn offer_locker(&mut self, tab: TabId, form: &Form) -> Result<bool> {
        let ours = self.locker.float.as_ref().filter(|f| f.tab == tab);
        let menu = ours.is_some_and(|f| matches!(f.what, What::Menu { .. }));
        // A frame can learn how to speak for its tab. It is not the page in it.
        let here = |url: String| Origin::parse(&url).is_ok_and(|o| o.as_str() == form.site);
        if ours.is_some() && !self.vault_url(tab).is_some_and(here) {
            return Ok(true);
        }
        match form.kind {
            // Pressed or typed in the page, so the prompt over it stays.
            Kind::Dismiss | Kind::Cancel | Kind::Type | Kind::Down if ours.is_some() && !menu => {
                return Ok(true)
            }
            Kind::Dismiss | Kind::Cancel if menu => {
                if form.kind == Kind::Cancel {
                    self.locker.closed = Some((tab, Instant::now()));
                }
                self.hide_palette()?;
                return Ok(true);
            }
            Kind::Type | Kind::Down if !menu => return Ok(form.kind == Kind::Down),
            Kind::Type => {
                self.tell_float(json!({ "filter": form.user }))?;
                return Ok(true);
            }
            Kind::Down => {
                let Some(palette) = self.palette.as_ref().filter(|p| p.shown && p.ready) else {
                    return Ok(true);
                };
                // The page says so. Only the engine knows whether the key was there.
                if !keyboard::went_down(self.window.id()) {
                    return Ok(true);
                }
                keyboard::palette(self.window.id(), true);
                palette.view.focus()?;
                self.tell_float(json!({ "keys": true }))?;
                return Ok(true);
            }
            Kind::Dismiss | Kind::Cancel | Kind::Name => return Ok(false),
            Kind::Focus | Kind::Account | Kind::Card | Kind::Save => {}
        }
        let scope = self.scope();
        let place = &form.place;
        if self.model.current().active != tab
            || !Origin::parse(&form.site).is_ok_and(|o| o.eligible())
        {
            return Ok(true);
        }
        let Ok(target) = self.target(tab, &form.site, &form.key, place) else {
            return Ok(true);
        };
        if !exists(scope) {
            return Ok(form.kind != Kind::Save);
        }
        if form.kind == Kind::Save {
            if menu {
                self.hide_palette()?;
            }
            self.submitted(tab, form, target)?;
            return Ok(true);
        }
        let card = form.kind == Kind::Card;
        if self.locker.job.is_some()
            || self.vault.busy()
            || self.palette.as_ref().is_some_and(|p| p.shown)
            || (self.locker.closed).is_some_and(|(t, at)| t == tab && at.elapsed() < QUIET)
        {
            return Ok(true);
        }
        let Some(within) = (self.placed.iter()).find(|p| p.id == tab).map(|p| p.bounds) else {
            return Ok(true);
        };
        let zoom = self.pages.get(&tab).map_or(1., |p| f64::from(p.zoom) / 10.);
        let [x, y, w, h] = place.at.map(|n| if n.is_finite() { n * zoom } else { 0. });
        let within = [
            f64::from(within.x),
            f64::from(within.y),
            f64::from(within.width),
            f64::from(within.height),
        ];
        let spot = [
            sane(within[0] + x),
            sane(within[1] + y),
            sane(w),
            sane(h.min(200.)),
        ];
        let size = (self.window.inner_size()).to_logical::<f64>(self.window.scale_factor());
        let height = 72.;
        // Decided once. A list that has opened downwards stays there.
        let (_, up) = menu_bounds(spot, within, 260., size.width, size.height);
        let token = Uuid::new_v4().to_string();
        self.locker.float = Some(Float {
            tab,
            space: self.model.current().id,
            since: Instant::now(),
            life: MENU,
            data: json!({
                "kind": "menu", "token": token, "for": if card { "card" } else { "login" },
                "site": form.site, "up": up, "phase": "locked", "lookalike": false,
                "filter": form.user, "keys": false, "error": null, "rows": [],
            }),
            token,
            spot,
            within,
            height,
            what: What::Menu {
                name_only: form.kind == Kind::Account,
                recipient: form.recipient.clone().ok_or("Missing document channel")?,
                target: Box::new(target),
                key: form.key.clone(),
                rows: Vec::new(),
            },
            #[cfg(windows)]
            behind: (None, false),
        });
        self.open_palette()?;
        Ok(true)
    }

    fn submitted(&mut self, tab: TabId, form: &Form, target: Target) -> Result<()> {
        let scope = self.scope();
        if Store::for_profile(scope)?.blocked(&form.site)? {
            return Ok(());
        }
        let user = Secret::new(self.vault.whose(tab, form));
        let place = &form.place;
        let password = Some(form.secret.as_str());
        let (current, new) = match place.sort.as_str() {
            "change" => (Some(place.old.as_str()), password),
            "signup" => (None, password),
            _ => (password, None),
        };
        let Ok(vault) = vault_of(scope) else {
            return Ok(());
        };
        let transaction = count();
        let attempt = vault.submitted(
            target,
            transaction,
            Fields {
                username: &user,
                current,
                new,
                confirm: None, // detect.js compares it, and sends nothing if it differs
                edited: true,  // or nobody typed it
            },
        );
        // The last one of a tab counts, also if it is of no use.
        self.locker.watches.remove(&tab);
        let Ok(attempt) = attempt else {
            return Ok(());
        };
        let Some(page) = self.pages.get(&tab) else {
            return Ok(());
        };
        let Some(watch) = Watch::new(
            transaction,
            self.locker.slot(tab),
            scope,
            self.model.current().id,
            form.site.clone(),
            user,
            attempt,
        ) else {
            return Ok(());
        };
        self.ask_session(tab, transaction, &form.site);
        let answers = native::Answers::new(&page.view, self.proxy.clone(), tab, form.site.clone());
        self.locker.watches.insert(tab, (watch, answers));
        Ok(())
    }

    fn ask_session(&self, tab: TabId, transaction: u64, site: &str) {
        if let Some(page) = self.pages.get(&tab) {
            let tell = self.proxy.clone();
            native::session(&page.view, site, move |digest| {
                let news = News::Session(tab, transaction, digest);
                let _ = tell.send_event(Event::Locker(news));
            });
        }
    }

    /// The question about a password that has proven right. It waits until the
    /// tab is in front and nothing else floats.
    fn ask_to_save(&mut self, tab: TabId) -> Result<()> {
        let Some((watch, _)) = self.locker.watches.remove(&tab) else {
            return Ok(());
        };
        let mode = match watch.attempt.kind() {
            Some(vault::FormKind::Change) => "update",
            Some(vault::FormKind::SignUp) => "save",
            Some(vault::FormKind::Login) => "login",
            None => return Ok(()),
        };
        let token = Uuid::new_v4().to_string();
        let data = json!({
            "kind": "prompt", "token": token, "site": watch.site, "mode": mode,
            "user": watch.user.as_str(), "lookalike": false, "phase": "ask",
            "replaces": null, "peek": false, "tip": WIDE - 34., "error": null,
        });
        self.locker.float = Some(Float {
            tab,
            space: watch.space,
            since: Instant::now(),
            life: Duration::from_secs(90),
            data,
            token: token.clone(),
            spot: [8., 40., 0., 0.],
            within: [0.; 4],
            height: 320.,
            what: What::Prompt {
                site: watch.site.clone(),
                watch: Box::new(Some(watch)),
                offer: None,
            },
            #[cfg(windows)]
            behind: (None, false),
        });
        // The chrome shows the key in the address field, and says where it is.
        Ok(self
            .chrome
            .evaluate_script(&format!("window.vaultKey({})", json!(token)))?)
    }

    pub(super) fn locker_action(&mut self, action: Action) -> Result<()> {
        self.expire_locker()?;
        let token = match &action {
            Action::Review(t)
            | Action::Accept(t)
            | Action::Later(t)
            | Action::Never(t)
            | Action::Cancel(t)
            | Action::Suggest(t)
            | Action::Fill(t, _)
            | Action::FillCard(t, ..)
            | Action::Height(t, _)
            | Action::Focus(t)
            | Action::Spot(t, _) => t,
            _ => return self.screen_action(action),
        };
        if self.locker.float.as_ref().is_none_or(|f| f.token != *token) {
            return Ok(());
        }
        let asker = Asker::Float(token.clone());
        let busy = self.locker.job.is_some() || self.vault.busy() || self.locker.going.is_some();
        let Some(float) = &mut self.locker.float else {
            return Ok(());
        };
        match (action, &mut float.what) {
            (Action::Later(_), what) => {
                if matches!(what, What::Menu { .. }) {
                    self.locker.closed = Some((float.tab, Instant::now()));
                }
                self.hide_palette()
            }
            (Action::Focus(_), _) => {
                if let Some(palette) = self.palette.as_ref().filter(|p| p.shown && p.ready) {
                    keyboard::palette(self.window.id(), true);
                    palette.view.focus()?;
                    palette.view.evaluate_script("window.vaultFocus?.()")?;
                }
                Ok(())
            }
            (Action::Height(_, height), _) => {
                float.height = f64::from(height.clamp(40, 480));
                let bounds = self.palette_bounds();
                if let Some(palette) = self.palette.as_ref().filter(|p| p.shown && p.ready) {
                    palette.view.set_bounds(bounds)?;
                }
                Ok(())
            }
            (Action::Spot(_, [x, y, w, h, key]), What::Prompt { .. }) => {
                let open = self.palette.as_ref().is_some_and(|p| p.shown);
                float.spot = [x, y, w, h].map(sane);
                let size = (self.window.inner_size()).to_logical::<f64>(self.window.scale_factor());
                let at = prompt_bounds(float.spot, float.height, size.width, size.height);
                float.data["tip"] = json!((sane(key) - f64::from(at.x)).clamp(24., WIDE - 24.));
                if open {
                    return Ok(());
                }
                self.open_palette()
            }
            (Action::Never(_), What::Prompt { site, .. }) => {
                let site = std::mem::take(site);
                self.hide_palette()?;
                Store::for_profile(self.scope())?.never_save(&site)
            }
            (Action::Cancel(_), what) => {
                // Without its attempt there is nothing left to ask about.
                let over = matches!(what, What::Prompt { watch, offer, .. } if watch.is_none() && offer.is_none());
                self.locker.stop(|a| *a == asker);
                self.locker.hold();
                if over {
                    return self.hide_palette();
                }
                self.tell_float(json!({ "phase": "locked" }))
            }
            _ if busy => Ok(()),
            (Action::Review(_), What::Prompt { watch, .. }) => {
                let Some(watch) = watch.take() else {
                    return self.hide_palette();
                };
                self.tell_float(json!({ "phase": "checking" }))?;
                self.work(asker, move |g| {
                    g.review(watch.attempt)
                        .map(|r| Outcome::Reviewed(Box::new(r)))
                })
            }
            (Action::Accept(_), What::Prompt { offer, .. }) => {
                let Some(offer) = offer.take() else {
                    return self.hide_palette();
                };
                self.tell_float(json!({ "phase": "saving" }))?;
                self.work(asker, move |g| {
                    g.accept(offer)
                        .map(|e| Outcome::Accepted(e == vault::Event::Updated))
                })
            }
            (Action::Suggest(_), What::Menu { target, .. }) => {
                let target = target.clone();
                self.tell_float(json!({ "phase": "checking", "error": null }))?;
                self.work(asker, move |g| {
                    let mut rows = Vec::new();
                    let warned = g.suggestions(&target, |row| rows.push(Row::of(row)))?;
                    Ok(Outcome::Rows(rows, warned.is_some()))
                })
            }
            (Action::Fill(_, i), What::Menu { target, rows, .. }) => {
                let (Some(row), target) = (rows.get(i).copied(), target.clone()) else {
                    return Ok(());
                };
                self.fill(asker, row, *target, None)
            }
            (Action::FillCard(_, i, code), What::Menu { target, rows, .. }) => {
                let (Some(row), target) = (rows.get(i).copied(), target.clone()) else {
                    return Ok(());
                };
                self.fill(asker, row, *target, Some(code))
            }
            _ => Ok(()),
        }
    }

    fn fill(
        &mut self,
        asker: Asker,
        row: Selection,
        target: Target,
        code: Option<Secret>,
    ) -> Result<()> {
        self.tell_float(json!({ "phase": "filling" }))?;
        self.work(asker, move |g| {
            g.prepare_fill(row, target, code)
                .map(|p| Outcome::Permit(Box::new(p)))
        })
    }

    /// The Passwords & Cards screen. It only works from Settings.
    fn screen_action(&mut self, action: Action) -> Result<()> {
        let ws = self.model.current();
        let (tab, space) = (ws.active, ws.id);
        if self.vault_url(tab).as_deref() != Some(SETTINGS) {
            return Ok(());
        }
        match &action {
            Action::Open => {
                if self.locker.list.is_some() {
                    return self.lock_list();
                }
                return self.tell_locked();
            }
            Action::Lock => {
                self.locker.stop(|a| *a == Asker::Screen);
                self.locker.list = None;
                return self.tell_locked();
            }
            Action::Stop => {
                let ran = self.locker.job.is_some();
                self.locker.stop(|a| *a == Asker::Screen);
                if self.locker.list.is_none() {
                    return self.tell_locked();
                }
                return if ran {
                    self.tell_done("canceled", None)
                } else {
                    Ok(())
                };
            }
            Action::Stay(token) => {
                if let Some(list) = self.locker.list.as_mut().filter(|l| l.token == *token) {
                    list.used = Instant::now();
                }
                return Ok(());
            }
            _ => {}
        }
        if self.locker.job.is_some() || self.vault.busy() {
            return self.tell_done("failed", Some("stale"));
        }
        let ask = Asker::Screen;
        if matches!(
            action,
            Action::Passphrase | Action::Backup | Action::Restore | Action::Migrate
        ) {
            let scope = self.scope();
            if !exists(scope) {
                return self.tell_locked();
            }
            let store = Store::for_profile(scope)?;
            let path = if matches!(action, Action::Passphrase) {
                None
            } else {
                let dialog = rfd::FileDialog::new()
                    .set_parent(&self.window)
                    .add_filter("Encrypted floe passwords", &["floevault"]);
                let selected = if matches!(action, Action::Restore) {
                    dialog.pick_file()
                } else {
                    dialog
                        .set_file_name(if matches!(action, Action::Migrate) {
                            "earlier-logins.floevault"
                        } else {
                            "passwords.floevault"
                        })
                        .save_file()
                };
                let Some(path) = selected else {
                    return Ok(());
                };
                Some(path)
            };
            self.locker.list = None;
            self.tell_screen(json!({"phase":"checking"}))?;
            return self.work(ask, move |g| {
                let message = match (action, path) {
                    (Action::Passphrase, None) => {
                        g.set_passphrase()?;
                        "Passphrase saved. You will need it on each use.".into()
                    }
                    (Action::Backup, Some(path)) => {
                        g.backup(&path)?;
                        "Encrypted backup saved and verified.".into()
                    }
                    (Action::Restore, Some(path)) => {
                        let (added, skipped) = g.restore(&path)?;
                        format!("Restored {added} passwords. Skipped {skipped} existing accounts.")
                    }
                    (Action::Migrate, Some(path)) => {
                        let (added, same) = passwords::migrate(g, store, &path)?;
                        let remaining = Store::for_profile(scope)
                            .and_then(|s| s.has_logins())
                            .unwrap_or(true);
                        if remaining {
                            format!("Moved {added}. Verified {same}. Some earlier logins need attention and were kept. Check missing or conflicting accounts before retrying.")
                        } else {
                            format!("Moved {added} passwords. Verified {same} already saved.")
                        }
                    }
                    _ => return Err(Error::Invalid),
                };
                Ok(Outcome::Managed(message))
            });
        }
        if matches!(action, Action::Create | Action::Unlock) {
            self.locker.list = None;
            self.tell_screen(json!({ "phase": "checking" }))?;
            let create = matches!(action, Action::Create);
            return self.work(ask, move |g| {
                if create {
                    return g.create().map(|()| Outcome::Created);
                }
                let mut rows = Vec::new();
                g.unlock(|row| rows.push(Row::of(row)))?;
                Ok(Outcome::Rows(rows, false))
            });
        }
        let Some(list) = self
            .locker
            .list
            .as_mut()
            .filter(|l| l.tab == tab && l.space == space)
        else {
            return self.tell_locked();
        };
        list.used = Instant::now();
        let held = list.token.clone();
        let owner = self.prompt_owner();
        let row = |token: &str, i: usize| self.locker.row(token, i).cloned();
        match action {
            Action::Reveal(token, i) => match row(&token, i) {
                Some(row) => self.work(ask, move |g| revealed(g, row)),
                None => self.tell_done("failed", Some("stale")),
            },
            Action::Copy(token, i, field) => match row(&token, i) {
                Some(row) => self.work(ask, move |g| copied(g, row, field)),
                None => self.tell_done("failed", Some("stale")),
            },
            Action::Delete(token, i) => match row(&token, i) {
                Some(row) => self.work(ask, move |g| {
                    g.delete(row.selection).map(|_| Outcome::Gone(i))
                }),
                None => self.tell_done("failed", Some("stale")),
            },
            Action::AddLogin(token, site, user) if token == held => {
                let Ok(password) = prompt::password(owner) else {
                    return self.tell_done("canceled", None);
                };
                self.work(ask, move |g| {
                    let entry = Entry::Login {
                        username: user.trim(),
                        password: &password,
                    };
                    written(g, None, site.trim(), entry)
                })
            }
            Action::AddCard(token, site, name, number, month, year) if token == held => {
                self.work(ask, move |g| {
                    let entry = Entry::Card {
                        name: name.trim(),
                        number: &number,
                        month,
                        year,
                    };
                    written(g, None, site.trim(), entry)
                })
            }
            Action::EditLogin(token, i, user) => match row(&token, i) {
                Some(row) if matches!(row.sort, Sort::Login(_)) => {
                    let Ok(password) = prompt::password(owner) else {
                        return self.tell_done("canceled", None);
                    };
                    self.work(ask, move |g| {
                        let entry = Entry::Login {
                            username: user.trim(),
                            password: &password,
                        };
                        written(g, Some((i, row.selection)), &row.site, entry)
                    })
                }
                _ => self.tell_done("failed", Some("stale")),
            },
            Action::EditCard(token, i, name, number, month, year) => match row(&token, i) {
                Some(row) if matches!(row.sort, Sort::Card(..)) => self.work(ask, move |g| {
                    let entry = Entry::Card {
                        name: name.trim(),
                        number: &number,
                        month,
                        year,
                    };
                    written(g, Some((i, row.selection)), &row.site, entry)
                }),
                _ => self.tell_done("failed", Some("stale")),
            },
            _ => self.tell_done("failed", Some("stale")),
        }
    }

    pub(super) fn locker_news(&mut self, news: News) -> Result<()> {
        match news {
            News::Done(id, outcome) => self.done(id, outcome),
            News::Ready(id, look) => self.dispatch(id, &look),
            News::Filled(id, answer) => self.filled(id, &answer),
            News::Answer(tab, status, document) => {
                let url = self.shown(tab);
                if let Some((watch, _)) = self.locker.watches.get_mut(&tab) {
                    if let Ok(vault) = vault_of(watch.scope) {
                        watch.answered(status, document, &vault, &url);
                    }
                } else if status >= 400 && document {
                    self.refused(tab, &url)?;
                }
                Ok(())
            }
            News::Session(tab, transaction, digest) => {
                self.learn(tab, transaction, |w| w.session(digest))
            }
            News::Shown(tab, transaction, answer) => match serde_json::from_str::<Shown>(&answer) {
                Ok(shown) => self.learn(tab, transaction, |w| w.looked(shown)),
                Err(_) => Ok(()),
            },
        }
    }

    /// The page fails right after the question has come up. Then it was no success.
    fn refused(&mut self, tab: TabId, url: &str) -> Result<()> {
        let Some(float) = self.locker.float.as_mut().filter(|f| f.tab == tab) else {
            return Ok(());
        };
        if let What::Prompt { watch, .. } = &mut float.what {
            if let Some(watch) = watch.as_mut() {
                if let Ok(vault) = vault_of(watch.scope) {
                    watch.answered(400, true, &vault, url);
                }
            }
        }
        Ok(())
    }

    fn shown(&self, tab: TabId) -> String {
        (self.pages.get(&tab))
            .and_then(|p| super::platform::shown(&p.view))
            .unwrap_or_default()
    }

    fn learn(&mut self, tab: TabId, transaction: u64, note: impl FnOnce(&mut Watch)) -> Result<()> {
        let url = self.shown(tab);
        let watch = self.locker.watches.get_mut(&tab);
        if let Some((watch, _)) = watch.filter(|(w, _)| w.transaction == transaction) {
            note(watch);
            if let Ok(vault) = vault_of(watch.scope) {
                watch.weigh(&vault, &url);
            }
        }
        Ok(())
    }

    fn done(&mut self, id: Uuid, outcome: Checked<Outcome>) -> Result<()> {
        self.expire_locker()?;
        // Dropping it wipes it. Whoever asked is not there any more.
        let Some(job) = self.locker.job.take_if(|j| j.id == id) else {
            return Ok(());
        };
        let outcome = if job.cancel.expired() && !matches!(outcome, Ok(Outcome::Managed(_))) {
            Err(Error::Stale)
        } else {
            outcome
        };
        let (scope, tab, space) = self.spot();
        if job.place != (scope, tab, space) {
            return Ok(());
        }
        if job.asker == Asker::First {
            let notice = if matches!(outcome, Ok(Outcome::Created)) {
                "Password saved in your encrypted vault."
            } else {
                "Save stopped. Check Passwords & Cards."
            };
            return Ok(self
                .chrome
                .evaluate_script(&format!("window.notice({})", json!(notice)))?);
        }
        if let Asker::Float(token) = &job.asker {
            if self.locker.float.as_ref().is_none_or(|f| f.token != *token) {
                return Ok(());
            }
            return self.float_done(id, outcome);
        }
        if self.vault_url(tab).as_deref() != Some(SETTINGS) {
            return Ok(());
        }
        let outcome = match outcome {
            Ok(outcome) => outcome,
            Err(error) => {
                let error = code(&error);
                return if self.locker.list.is_some() {
                    self.tell_done("failed", Some(error))
                } else if exists(scope) {
                    self.tell_screen(json!({ "phase": "failed", "error": error }))
                } else {
                    self.tell_screen(json!({ "phase": "none", "error": error }))
                };
            }
        };
        let now = Instant::now();
        let list = |rows| List {
            tab,
            space,
            token: String::new(),
            opened: now,
            used: now,
            rows,
        };
        match outcome {
            Outcome::Created => {
                self.locker.list = Some(list(Vec::new()));
                self.tell_list()
            }
            Outcome::Rows(rows, _) => {
                self.locker.list = Some(list(rows));
                self.tell_list()
            }
            Outcome::Managed(message) => {
                self.tell_locked()?;
                Ok(self
                    .chrome
                    .evaluate_script(&format!("window.notice({})", json!(message)))?)
            }
            Outcome::Reveal(value) if self.locker.list.is_some() => {
                self.tell_done("shown", None)?;
                prompt::show(self.prompt_owner(), &value);
                Ok(())
            }
            Outcome::Copy(value) if self.locker.list.is_some() => match native::lend(&value) {
                Ok(()) => self.tell_done("copied", None),
                Err(_) => self.tell_done("failed", Some("clipboard")),
            },
            Outcome::Put(index, row) => {
                let Some(list) = &mut self.locker.list else {
                    return Ok(());
                };
                match index.and_then(|i| list.rows.get_mut(i)) {
                    Some(old) => *old = *row,
                    None => list.rows.push(*row),
                }
                self.tell_list()?;
                self.tell_done("saved", None)
            }
            Outcome::Gone(index) => {
                let Some(list) = &mut self.locker.list else {
                    return Ok(());
                };
                if index < list.rows.len() {
                    list.rows.remove(index);
                }
                self.tell_list()?;
                self.tell_done("deleted", None)
            }
            _ => Ok(()),
        }
    }

    fn float_done(&mut self, id: Uuid, outcome: Checked<Outcome>) -> Result<()> {
        let Some(float) = &mut self.locker.float else {
            return Ok(());
        };
        let outcome = match outcome {
            Ok(outcome) => outcome,
            Err(error) => {
                return self.tell_float(json!({ "phase": "failed", "error": code(&error) }));
            }
        };
        match (outcome, &mut float.what) {
            (Outcome::Reviewed(review), What::Prompt { offer, .. }) => match *review {
                Review::Unchanged => self.tell_float(json!({ "phase": "same" })),
                Review::Offer(found) => {
                    let user = found.username().map(|u| u.to_string());
                    let update = found.prompt() == Prompt::UpdatePassword;
                    let changes = json!({
                        "phase": "ready", "mode": if update { "update" } else { "save" },
                        "user": user, "replaces": if update { user.clone() } else { None },
                        "lookalike": found.warning().is_some(),
                    });
                    *offer = Some(found);
                    float.since = Instant::now();
                    self.tell_float(changes)
                }
            },
            (Outcome::Accepted(update), What::Prompt { .. }) => {
                let mode = if update { "update" } else { "save" };
                self.tell_float(json!({ "phase": "saved", "mode": mode }))
            }
            (Outcome::Rows(rows, lookalike), What::Menu { rows: held, .. }) => {
                let card = float.data["for"] == "card";
                let rows: Vec<Row> = rows
                    .into_iter()
                    .filter(|r| r.eligible && matches!(r.sort, Sort::Card(..)) == card)
                    .collect();
                *held = rows.iter().map(|r| r.selection).collect();
                float.since = Instant::now();
                float.life = DISPLAY_WINDOW;
                let shown: Vec<_> = rows.iter().enumerate().map(|(i, r)| r.json(i)).collect();
                self.tell_float(json!({ "phase": "open", "rows": shown, "lookalike": lookalike }))
            }
            (
                Outcome::Permit(permit),
                What::Menu {
                    key,
                    recipient,
                    name_only,
                    ..
                },
            ) => {
                let Preparation::Ready(permit) = *permit else {
                    return self.tell_float(json!({ "phase": "open" }));
                };
                let (tab, key) = (float.tab, key.clone());
                let site = float.data["site"].as_str().unwrap_or_default();
                let Some(page) = self.pages.get(&tab) else {
                    return self.hide_palette();
                };
                let tell = (self.proxy.sender.clone(), self.window.id());
                page.view.evaluate_script_with_callback(
                    &call(site, &key, "look", ""),
                    move |answer| {
                        let news = News::Ready(id, answer);
                        let _ = tell.0.send_event((tell.1, Event::Locker(news)));
                    },
                )?;
                self.locker.going = Some(Going {
                    name_only: *name_only,
                    recipient: recipient.clone(),
                    id,
                    tab,
                    key,
                    permit: Some(permit),
                    completion: None,
                    place: None,
                    since: Instant::now(),
                });
                Ok(())
            }
            _ => Ok(()),
        }
    }

    /// The engine has answered for the form. If it is still the one that was chosen
    /// for, the values go in, and nowhere else.
    fn dispatch(&mut self, id: Uuid, look: &str) -> Result<()> {
        let Some(mut going) = self.locker.going.take_if(|g| g.id == id) else {
            return Ok(());
        };
        let place = serde_json::from_str::<Option<Place>>(look).ok().flatten();
        let site = self
            .vault_url(going.tab)
            .and_then(|url| Origin::parse(&url).ok());
        let (Some(permit), Some(place), Some(site), Some(page)) = (
            going.permit.take(),
            place,
            site,
            self.pages.get(&going.tab).filter(|p| !p.loading),
        ) else {
            return self.fill_failed(&Error::UnsafeSite);
        };
        let tell = (self.proxy.sender.clone(), self.window.id());
        let key = going.key.clone();
        let sent = self
            .target(going.tab, site.as_str(), &key, &place)
            .and_then(|live| {
                permit.dispatch(&live, |target, fill| {
                    let site = target.origin().as_str();
                    let form = place.form;
                    let args = match fill {
                        Fill::Login { username, password } => passwords::wire::seal(
                            &going.recipient,
                            site,
                            &key,
                            "login",
                            login_fields(going.name_only, username, password, form),
                        )?,
                        Fill::Card {
                            name,
                            number,
                            month,
                            year,
                            cvv,
                        } => passwords::wire::seal(
                            &going.recipient,
                            site,
                            &key,
                            "card",
                            (form, name, number, month, year, cvv),
                        )?,
                    };
                    let script = call(site, &key, "", &args);
                    page.view
                        .evaluate_script_with_callback(&script, move |answer| {
                            let news = News::Filled(id, answer);
                            let _ = tell.0.send_event((tell.1, Event::Locker(news)));
                        })
                        .map_err(|_| Error::Stale)
                })
            });
        match sent {
            // The page checks this very form before each thing it writes, so the
            // end is held against the same facts.
            Ok(completion) => {
                self.locker.going = Some(Going {
                    completion: Some(completion),
                    place: Some(place),
                    since: Instant::now(),
                    ..going
                });
                Ok(())
            }
            Err(error) => self.fill_failed(&error),
        }
    }

    fn filled(&mut self, id: Uuid, answer: &str) -> Result<()> {
        let Some(going) = self.locker.going.take_if(|g| g.id == id) else {
            return Ok(());
        };
        let live = going.place.and_then(|place| {
            let site = Origin::parse(&self.vault_url(going.tab)?).ok()?;
            self.target(going.tab, site.as_str(), &going.key, &place)
                .ok()
        });
        let (Some(live), Some(completion)) = (live, going.completion) else {
            return self.fill_failed(&Error::Stale);
        };
        match completion.finish(&live, answer == "true") {
            // Something else may be in front by now, and is left alone.
            Ok(_)
                if self
                    .locker
                    .float
                    .as_ref()
                    .is_none_or(|f| f.tab != going.tab) =>
            {
                Ok(())
            }
            Ok(_) => {
                self.hide_palette()?;
                if let Some(page) = self.pages.get(&going.tab) {
                    page.view.focus()?;
                }
                Ok(())
            }
            Err(error) => self.fill_failed(&error),
        }
    }

    fn fill_failed(&mut self, error: &Error) -> Result<()> {
        self.tell_float(json!({ "phase": "failed", "error": code(error) }))
    }

    /// Everything that has had its time, or whose place is gone.
    pub(super) fn expire_locker(&mut self) -> Result<()> {
        let ws = self.model.current();
        let (tab, space) = (ws.active, ws.id);
        let here = self.vault_url(tab);
        let site = here.as_deref().and_then(passwords::registrable);
        let gone = self.locker.float.as_ref().is_some_and(|f| {
            let origin = f.data["site"].as_str().unwrap_or_default();
            f.tab != tab
                || f.space != space
                || f.since.elapsed() >= f.life
                || match f.what {
                    // The answer to a sign-in may lead on within the site.
                    What::Prompt { .. } => passwords::registrable(origin) != site,
                    What::Menu { .. } => {
                        here.as_deref().and_then(passwords::origin).as_deref() != Some(origin)
                    }
                }
        });
        if gone {
            self.hide_palette()?;
        }
        if self
            .locker
            .going
            .as_ref()
            .is_some_and(|g| g.since.elapsed() >= Duration::from_secs(5))
        {
            self.locker.going = None;
            self.fill_failed(&Error::Stale)?;
        }
        let over = self.locker.list.as_ref().is_some_and(|l| {
            l.tab != tab
                || l.space != space
                || here.as_deref() != Some(SETTINGS)
                || l.used.elapsed() >= IDLE
                || l.opened.elapsed() >= MOST
        });
        if over {
            self.lock_list()?;
        }
        if here.as_deref() != Some(SETTINGS) {
            self.locker.stop(|a| *a == Asker::Screen);
        }
        Ok(())
    }

    /// A page is on its way in this tab. What hung from a field of the last one goes.
    pub(super) fn left(&mut self, tab: TabId) -> Result<()> {
        self.locker.stop(|a| *a == Asker::First);
        let menu = |f: &Float| f.tab == tab && matches!(f.what, What::Menu { .. });
        if self.locker.float.as_ref().is_some_and(menu) {
            self.hide_palette()?;
        }
        self.locker.going.take_if(|g| g.tab == tab);
        Ok(())
    }

    /// Returns when to look again.
    pub(super) fn watch_locker(&mut self, now: Instant) -> Option<Instant> {
        let locker = &self.locker;
        let idle = locker.float.is_none()
            && locker.list.is_none()
            && locker.job.is_none()
            && locker.watches.is_empty()
            && !native::lent();
        let awake = native::awake();
        let (last, wall) = std::mem::replace(&mut self.locker.seen, (awake, SystemTime::now()));
        if idle {
            return None;
        }
        let slept = wall.elapsed().unwrap_or_default()
            > awake.saturating_sub(last) + Duration::from_secs(20);
        // While the system asks, its own question may stand on another desktop.
        if slept || self.locker.job.is_none() && native::locked() {
            let _ = self.lock_vaults();
            return None;
        }
        if self.expire_locker().is_err() {
            eprintln!("floe: the vault's view was not updated");
        }
        #[cfg(windows)]
        if (self.locker.float.as_ref())
            .is_some_and(|f| f.behind.1 || f.since.elapsed() < Duration::from_secs(4))
        {
            self.look_behind(false);
        }
        self.locker
            .watches
            .retain(|_, (w, _)| w.attempt.kind().is_some());
        let active = self.model.current().active;
        let free = !self.palette.as_ref().is_some_and(|p| p.shown)
            && self.locker.float.is_none()
            && self.locker.job.is_none()
            && !self.vault.busy()
            && !self.setup;
        let ready = (self.locker.watches.get(&active)).is_some_and(|(w, _)| {
            w.attempt.ready()
                && passwords::registrable(&w.site)
                    == self
                        .vault_url(active)
                        .as_deref()
                        .and_then(passwords::registrable)
        });
        if free && ready && self.ask_to_save(active).is_err() {
            eprintln!("floe: the question about a password was not shown");
        }
        let mut due = Vec::new();
        for (tab, (watch, _)) in &mut self.locker.watches {
            if watch.due(now) {
                due.push((*tab, watch.transaction, watch.site.clone()));
            }
        }
        for (tab, transaction, site) in due {
            // Until the next page is there, the last one would answer.
            if let Some(page) = self.pages.get(&tab).filter(|p| !p.loading) {
                self.ask_session(tab, transaction, &site);
                let tell = (self.proxy.sender.clone(), self.window.id());
                let _ = page
                    .view
                    .evaluate_script_with_callback(AFTER, move |answer| {
                        let news = News::Shown(tab, transaction, answer);
                        let _ = tell.0.send_event((tell.1, Event::Locker(news)));
                    });
            }
        }
        let next = self.locker.watches.values().map(|(w, _)| w.wake()).min();
        Some(
            next.unwrap_or(now + Duration::from_secs(1))
                .min(now + Duration::from_secs(1)),
        )
    }
}
