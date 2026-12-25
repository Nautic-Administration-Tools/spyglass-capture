//! Saves edits in the background, in order, without holding up the editor.
use super::{Edit, Library};
use crate::registry::Problem;
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{mpsc, Arc, Mutex, MutexGuard, PoisonError},
    thread::JoinHandle,
    time::{Duration, Instant},
};

struct Pending {
    edit: Edit,
    number: u64,
    finished: bool,
    due: Instant,
}

enum Message {
    Save(Box<Pending>),
    Flush(mpsc::Sender<()>),
}

/// How saving goes for each edit file, so that one window never shows the trouble of another.
#[derive(Default)]
struct Progress {
    sent: u64,
    /// The newest version that was handed over and is not on the disk yet.
    unsaved: HashMap<PathBuf, u64>,
    problems: HashMap<PathBuf, Problem>,
}

type Shared = Mutex<Progress>;

fn lock(shared: &Shared) -> MutexGuard<'_, Progress> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

/// One thread writes every edit, so an older version never replaces a newer one. Dropping it
/// saves what is waiting.
pub struct Autosaver {
    send: Option<mpsc::Sender<Message>>,
    progress: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl Autosaver {
    /// The promise to users is that a forced stop costs at most 5 seconds of edits.
    pub const INTERVAL: Duration = Duration::from_secs(2);

    pub fn start(library: Library) -> Self {
        Self::with_interval(library, Self::INTERVAL)
    }

    pub fn with_interval(library: Library, interval: Duration) -> Self {
        let (send, receive) = mpsc::channel();
        let progress = Arc::new(Shared::default());
        let shared = progress.clone();
        let thread = std::thread::spawn(move || run(&library, interval, &receive, &shared));
        Self {
            send: Some(send),
            progress,
            thread: Some(thread),
        }
    }

    /// Call after every change. Returns at once. Changes within the interval are saved together.
    pub fn changed(&self, edit: Edit) {
        self.send(edit, false);
    }

    /// Call when the user closes the editor. Saves without waiting for the interval.
    pub fn finished(&self, edit: Edit) {
        self.send(edit, true);
    }

    /// Waits until everything handed over so far was tried.
    pub fn flush(&self) {
        let (done, wait) = mpsc::channel();
        if self
            .send
            .as_ref()
            .is_some_and(|s| s.send(Message::Flush(done)).is_ok())
        {
            let _ = wait.recv();
        }
    }

    /// Whether everything handed over so far is on the disk.
    pub fn is_idle(&self) -> bool {
        lock(&self.progress).unsaved.is_empty()
    }

    /// Whether the newest version of this edit is on the disk, to show "Saved".
    pub fn is_saved(&self, edit: &Edit) -> bool {
        !lock(&self.progress).unsaved.contains_key(edit.file())
    }

    /// The latest failure of this edit, once. It stays in memory and saving is tried again.
    pub fn take_problem(&self, edit: &Edit) -> Option<Problem> {
        lock(&self.progress).problems.remove(edit.file())
    }

    fn send(&self, edit: Edit, finished: bool) {
        let file = edit.file().to_path_buf();
        // Held until it is sent, so the numbers arrive in order.
        let mut progress = lock(&self.progress);
        progress.sent += 1;
        let number = progress.sent;
        progress.unsaved.insert(file.clone(), number);
        let pending = Pending {
            edit,
            number,
            finished,
            due: Instant::now(),
        };
        let sent = self
            .send
            .as_ref()
            .is_some_and(|s| s.send(Message::Save(pending.into())).is_ok());
        if !sent {
            let problem = Problem::new(
                "Automatic saving stopped. Save the picture now and restart Spyglass.",
                "the autosave thread ended",
            );
            progress.problems.insert(file, problem);
        }
    }
}

impl Drop for Autosaver {
    fn drop(&mut self) {
        self.send = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn run(library: &Library, interval: Duration, receive: &mpsc::Receiver<Message>, shared: &Shared) {
    let mut waiting: HashMap<PathBuf, Pending> = HashMap::new();
    let save = |waiting: &mut HashMap<PathBuf, Pending>, all: bool| {
        let now = Instant::now();
        waiting.retain(|file, p| {
            if !all && p.due > now {
                return true;
            }
            let result = if p.finished {
                library.finish(&p.edit)
            } else {
                library.autosave(&p.edit)
            };
            let mut progress = lock(shared);
            let Err(error) = result else {
                if progress.unsaved.get(file) == Some(&p.number) {
                    progress.unsaved.remove(file);
                }
                progress.problems.remove(file);
                return false;
            };
            progress.problems.insert(file.clone(), error);
            p.due = now + interval;
            true
        });
    };
    loop {
        let next = waiting.values().map(|p| p.due).min();
        let message = match next {
            None => receive
                .recv()
                .map_err(|_| mpsc::RecvTimeoutError::Disconnected),
            Some(due) => receive.recv_timeout(due.saturating_duration_since(Instant::now())),
        };
        match message {
            Ok(Message::Save(mut new)) => {
                if !new.finished {
                    // Keeps the first deadline, so steady drawing cannot postpone saving forever.
                    let earlier = waiting.get(new.edit.file()).filter(|p| !p.finished);
                    new.due = earlier.map_or(new.due + interval, |p| p.due);
                }
                waiting.insert(new.edit.file().to_path_buf(), *new);
                save(&mut waiting, false);
            }
            Ok(Message::Flush(done)) => {
                save(&mut waiting, true);
                let _ = done.send(());
            }
            Err(mpsc::RecvTimeoutError::Timeout) => save(&mut waiting, false),
            Err(mpsc::RecvTimeoutError::Disconnected) => return save(&mut waiting, true),
        }
    }
}
