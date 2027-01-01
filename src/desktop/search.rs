//! One ordered queue per window. The worker owns history, and searches the
//! same snapshot of the tabs that will be saved. No webview crosses threads.
use super::{
    history::{History, Visit},
    import::Store,
    session, Browser, Event, Proxy, TabId,
};
use std::{
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc::{self, RecvTimeoutError},
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug)]
pub(super) struct Request {
    pub revision: u64,
    pub workspace: u64,
    pub active: TabId,
    pub floating: bool,
    generation: u64,
}

enum Job {
    Suggest(Request, String),
    Update(Option<Visit>),
    Terms(Option<[u8; 16]>, String),
    Forget(Option<[u8; 16]>, mpsc::Sender<bool>),
    Stop,
}

pub(super) struct Worker {
    tx: mpsc::Sender<Job>,
    latest: Arc<AtomicU64>,
    pending: Arc<Mutex<Option<Browser>>>,
    thread: Option<thread::JoinHandle<()>>,
}

impl Worker {
    pub fn start(model: &Browser, proxy: &Proxy) -> std::io::Result<Self> {
        let mut history = History::load(model)?;
        let (tx, rx) = mpsc::channel();
        let latest = Arc::new(AtomicU64::new(0));
        let generation = latest.clone();
        let mut model = model.clone();
        let pending = Arc::new(Mutex::new(None));
        let snapshots = pending.clone();
        let sender = proxy.sender.clone();
        let window = proxy.target.get();
        let thread = thread::spawn(move || {
            let mut imported: Option<(Instant, Request, String)> = None;
            let mut save = None;
            let mut save_cache = session::SaveCache::default();
            let mut flush = |model: &Browser| {
                if session::save_cached(model, &mut save_cache).is_err() {
                    let _ = sender.send_event((window, Event::SaveFailed));
                }
            };
            loop {
                let now = Instant::now();
                if save.is_some_and(|at| now >= at) {
                    history.flush();
                    flush(&model);
                    save = None;
                }
                if imported.as_ref().is_some_and(|(at, _, _)| *at <= now) {
                    let (_, request, query) = imported.take().unwrap();
                    let ws = model.current();
                    let current = generation.clone();
                    let stale = move || current.load(Ordering::Relaxed) != request.generation;
                    if !stale() && ws.id == request.workspace && ws.active == request.active {
                        let matches = Store::for_profile(ws.profile)
                            .and_then(|store| store.search(&query, stale));
                        if let Ok(hits) = matches {
                            if !hits.is_empty() {
                                let urls = hits.iter().map(|hit| hit.url.clone()).collect();
                                let data = serde_json::to_string(&(request.revision, query, hits))
                                    .unwrap();
                                let event = Event::History(request, data, urls);
                                let _ = sender.send_event((window, event));
                            }
                        }
                    }
                }
                let next = save.into_iter().chain(imported.as_ref().map(|x| x.0)).min();
                let job = match next {
                    Some(at) => match rx.recv_timeout(at.saturating_duration_since(Instant::now()))
                    {
                        Err(RecvTimeoutError::Timeout) => continue,
                        result => result.ok(),
                    },
                    None => rx.recv().ok(),
                };
                match job {
                    Some(Job::Suggest(request, query)) => {
                        let ws = model.current();
                        let stale = || generation.load(Ordering::Relaxed) != request.generation;
                        if stale() || ws.id != request.workspace || ws.active != request.active {
                            continue;
                        }
                        let hits = history.suggest(ws, &query, stale);
                        if stale() {
                            continue;
                        }
                        let urls = hits.iter().map(|hit| hit.address().to_owned()).collect();
                        let data = serde_json::to_string(&(request.revision, hits)).unwrap();
                        let event = Event::Suggestions(request, data, urls);
                        let _ = sender.send_event((window, event));
                        if request.floating {
                            imported =
                                Some((Instant::now() + Duration::from_millis(100), request, query));
                        }
                    }
                    Some(Job::Update(visit)) => {
                        let next = snapshots.lock().unwrap().take();
                        if let Some(next) = next {
                            model = next;
                        }
                        if let Some(visit) = visit {
                            history.page(visit);
                        }
                        // A load, title and location update often arrive together.
                        save.get_or_insert_with(|| Instant::now() + Duration::from_millis(80));
                    }
                    Some(Job::Terms(profile, terms)) => {
                        history.search(profile, &terms);
                        save.get_or_insert_with(|| Instant::now() + Duration::from_millis(80));
                    }
                    Some(Job::Forget(profile, done)) => {
                        let gone = history.forget(profile);
                        flush(&model);
                        save = None;
                        history.flush();
                        let _ = done.send(gone);
                    }
                    Some(Job::Stop) | None => {
                        history.flush();
                        if save.is_some() {
                            flush(&model);
                        }
                        break;
                    }
                }
            }
        });
        Ok(Self {
            tx,
            latest,
            pending,
            thread: Some(thread),
        })
    }

    pub fn update(&self, model: &Browser, visit: Option<(TabId, bool)>) {
        let visit = visit.and_then(|(id, finished)| Visit::capture(model, id, finished));
        // Never accumulate whole session copies behind a slow disk. Neither
        // cloning nor serialization holds the lock.
        let snapshot = model.clone();
        let previous = self.pending.lock().unwrap().replace(snapshot);
        if previous.is_none() || visit.is_some() {
            let _ = self.tx.send(Job::Update(visit));
        }
    }

    pub fn search(&self, profile: Option<[u8; 16]>, terms: &str) {
        let _ = self.tx.send(Job::Terms(profile, terms.to_owned()));
    }

    pub fn cancel(&self) {
        self.latest.fetch_add(1, Ordering::Relaxed);
    }

    pub fn current(&self, request: Request) -> bool {
        self.latest.load(Ordering::Relaxed) == request.generation
    }

    pub fn suggest(
        &self,
        revision: u64,
        workspace: u64,
        active: TabId,
        floating: bool,
        query: String,
    ) {
        let generation = self.latest.fetch_add(1, Ordering::Relaxed) + 1;
        let request = Request {
            revision,
            workspace,
            active,
            floating,
            generation,
        };
        let _ = self.tx.send(Job::Suggest(request, query));
    }

    /// Waits until it is done, and tells whether the history is gone.
    pub fn forget(&self, profile: Option<[u8; 16]>) -> bool {
        self.cancel();
        let (done, wait) = mpsc::channel();
        self.tx.send(Job::Forget(profile, done)).is_ok() && wait.recv().unwrap_or(false)
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.cancel();
        let _ = self.tx.send(Job::Stop);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
