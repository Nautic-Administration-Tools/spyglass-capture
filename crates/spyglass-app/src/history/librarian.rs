//! The thread that owns the history database, so the window never waits for the disk.
use eframe::egui::{Context, ViewportId};
use spyglass_core::{
    history::{self, CaptureFile, EntryPage, History, HistoryError, Query},
    inbox::Inbox,
    paths::Paths,
};
use std::{
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc, Arc,
    },
    time::Duration,
};

/// How often it looks for captures that were just taken.
const LOOK: Duration = Duration::from_secs(2);
/// Entries in one answer.
pub const PART: u32 = 120;

pub enum Order {
    /// Part `index` of the matches. An order from before a new search is skipped.
    Part {
        round: u64,
        query: Query,
        index: u64,
    },
    /// Where this file is in the whole list, newest first.
    Locate(PathBuf),
    Pin(i64, bool),
    Delete(i64, CaptureFile),
    /// The user moved the file and showed where it is.
    Found(i64, PathBuf),
    /// Puts the unusable file aside and starts a new history.
    StartFresh,
}

pub enum News {
    Part {
        round: u64,
        index: u64,
        part: EntryPage,
    },
    /// The place of a file, when the history has it.
    Located(PathBuf, Option<u64>),
    /// Captures came or went, or one of them changed.
    Changed,
    Unusable(HistoryError),
    /// The old history is kept here.
    Fresh(PathBuf),
    Failed(HistoryError),
}

pub struct Librarian {
    orders: mpsc::Sender<(Order, Option<Arc<()>>)>,
    news: mpsc::Receiver<News>,
    round: Arc<AtomicU64>,
    /// Every change that is not done yet holds a copy.
    changing: Arc<()>,
}

impl Librarian {
    /// `captures` is shared by all windows, so that each hears what another one changed.
    pub fn start(ctx: &Context, paths: &Paths, captures: Arc<AtomicU64>) -> Self {
        let (orders, receive) = mpsc::channel();
        let (send, news) = mpsc::channel();
        let round = Arc::new(AtomicU64::new(0));
        let desk = Desk {
            file: paths.history_file(),
            inbox: Inbox::new(paths.inbox()),
            news: send,
            round: round.clone(),
            ctx: ctx.clone(),
            window: ctx.viewport_id(),
            captures,
        };
        std::thread::spawn(move || desk.run(&receive));
        Self {
            orders,
            news,
            round,
            changing: Arc::default(),
        }
    }

    pub fn ask(&self, order: Order) {
        if let Order::Part { round, .. } = &order {
            self.round.store(*round, Ordering::Relaxed);
        }
        let change = !matches!(order, Order::Part { .. } | Order::Locate(_));
        // The thread lives as long as this value.
        let _ = self
            .orders
            .send((order, change.then(|| self.changing.clone())));
    }

    /// Whether a change, such as a deletion, is not done yet. Its news comes before it is done.
    pub fn is_changing(&self) -> bool {
        Arc::strong_count(&self.changing) > 1
    }

    pub fn news(&self) -> Option<News> {
        self.news.try_recv().ok()
    }
}

struct Desk {
    file: PathBuf,
    inbox: Inbox,
    news: mpsc::Sender<News>,
    round: Arc<AtomicU64>,
    ctx: Context,
    window: ViewportId,
    captures: Arc<AtomicU64>,
}

impl Desk {
    fn tell(&self, news: News) {
        let _ = self.news.send(news);
        self.ctx.request_repaint_of(self.window);
    }

    fn open(&self) -> Option<History> {
        let opened = History::open(&self.file).and_then(|history| {
            history.take_in(&self.inbox)?;
            Ok(history)
        });
        opened.map_err(|e| self.tell(News::Unusable(e))).ok()
    }

    fn run(self, orders: &mpsc::Receiver<(Order, Option<Arc<()>>)>) {
        let mut seen = self.captures.load(Ordering::Relaxed);
        let mut history = self.open();
        loop {
            let (order, _until_done) = match orders.recv_timeout(LOOK) {
                Ok(order) => order,
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    let new = history.as_ref().map(|h| h.take_in(&self.inbox));
                    if let Some(Ok(1..)) = new {
                        self.captures.fetch_add(1, Ordering::Relaxed);
                    }
                    let now = self.captures.load(Ordering::Relaxed);
                    if std::mem::replace(&mut seen, now) != now {
                        self.tell(News::Changed);
                    }
                    continue;
                }
            };
            if matches!(order, Order::StartFresh) {
                // Closed first: Windows does not move a file that is open.
                drop(history.take());
                match history::set_aside(&self.file) {
                    Ok(backup) => {
                        history = self.open();
                        self.tell(News::Fresh(backup));
                    }
                    Err(e) => self.tell(News::Failed(e)),
                }
                continue;
            }
            if history.is_none() {
                // It was busy or away a moment ago.
                history = self.open();
            }
            let Some(history) = &history else { continue };
            let changed = match order {
                Order::Part {
                    round,
                    query,
                    index,
                } => {
                    if round != self.round.load(Ordering::Relaxed) {
                        continue;
                    }
                    match history.page(&query, index * u64::from(PART), PART) {
                        Ok(part) => self.tell(News::Part { round, index, part }),
                        Err(e) => self.tell(News::Unusable(e)),
                    }
                    continue;
                }
                Order::Locate(file) => {
                    match place(history, &file) {
                        Ok(place) => self.tell(News::Located(file, place)),
                        Err(e) => self.tell(News::Unusable(e)),
                    }
                    continue;
                }
                Order::Pin(id, on) => history.set_pinned(id, on),
                Order::Delete(id, file) => history.delete(id, file),
                Order::Found(id, path) => history.set_path(id, &path),
                Order::StartFresh => continue,
            };
            match changed {
                Ok(_) => {
                    seen = self.captures.fetch_add(1, Ordering::Relaxed) + 1;
                    self.tell(News::Changed);
                }
                Err(e) => self.tell(News::Failed(e)),
            }
        }
    }
}

/// How many captures are newer than the one of this file.
fn place(history: &History, file: &Path) -> Result<Option<u64>, HistoryError> {
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    let query = Query {
        text: name.into_owned(),
        ..Query::default()
    };
    let found = history.page(&query, 0, 200)?;
    let Some(entry) = found.entries.iter().find(|e| e.path == file) else {
        return Ok(None);
    };
    let newer = Query {
        from_ms: Some(entry.time_ms + 1),
        ..Query::default()
    };
    Ok(Some(history.page(&newer, 0, 1)?.total))
}
