//! What a step says while it works, and how it hears that it has to stop.
use spyglass_core::ai::{store::now_ms, Part, Progress, Queue, Status};
use std::{
    fmt,
    time::{Duration, Instant},
};

const BEAT: Duration = Duration::from_secs(4);
const LOOK: Duration = Duration::from_millis(300);

/// Why a step ended without a result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Trouble {
    Cancelled,
    /// One sentence for the user, without its full stop.
    Failed(String),
}

impl Trouble {
    pub fn say(text: impl Into<String>) -> Self {
        Self::Failed(text.into())
    }
}

impl fmt::Display for Trouble {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cancelled => f.write_str("Cancelled"),
            Self::Failed(text) => f.write_str(text),
        }
    }
}

impl From<std::io::Error> for Trouble {
    fn from(error: std::io::Error) -> Self {
        Self::say(match error.kind() {
            std::io::ErrorKind::StorageFull => "There is not enough disk space".to_owned(),
            std::io::ErrorKind::PermissionDenied => "Windows gives no access to the file".into(),
            std::io::ErrorKind::NotFound => "The file was moved or deleted".into(),
            _ => format!("Windows reported a problem: {error}"),
        })
    }
}

pub type Step<T> = Result<T, Trouble>;

/// Writes `status.json`, not more often than people can read it.
pub struct Live<'a> {
    queue: &'a Queue,
    pub status: Status,
    /// The job that can be cancelled now.
    job: String,
    written: Option<Instant>,
    looked: Option<Instant>,
    stopped: bool,
    started: Instant,
}

impl<'a> Live<'a> {
    pub fn new(queue: &'a Queue) -> Self {
        Self {
            queue,
            status: Status::default(),
            job: String::new(),
            written: None,
            looked: None,
            stopped: false,
            started: Instant::now(),
        }
    }

    pub fn begin(&mut self, job: &spyglass_core::ai::Job) {
        self.job = job.id.clone();
        (self.stopped, self.looked) = (false, None);
        let file = job.work.file.clone();
        self.status.running = Some(Progress {
            job: job.id.clone(),
            file,
            doing: "Starting".into(),
            ..Default::default()
        });
        self.write();
    }

    pub fn end(&mut self) {
        self.job.clear();
        self.status.running = None;
        self.write();
    }

    /// `part` of `whole` is done. A `whole` of 0 means that nobody knows.
    pub fn tell(&mut self, doing: &str, part: u64, whole: u64) {
        let Some(now) = &mut self.status.running else {
            return;
        };
        let is_new = now.doing != doing;
        if is_new {
            self.started = Instant::now();
        }
        let thousandths = (part.min(whole) * 1000)
            .checked_div(whole)
            .map(|t| t as u16);
        now.seconds_left = thousandths.filter(|t| *t >= 30).and_then(|t| {
            let so_far = self.started.elapsed().as_secs_f64();
            // The first seconds say little about the rest.
            let left = so_far * f64::from(1000 - t) / f64::from(t);
            (so_far > 3.0).then_some(left.ceil() as u32)
        });
        (now.doing, now.thousandths) = (doing.to_owned(), thousandths);
        let old = self
            .written
            .is_none_or(|w| w.elapsed() > Duration::from_millis(700));
        if is_new || old {
            self.write();
        }
    }

    pub fn download(&mut self, part: Option<(Part, u64, u64)>) {
        let is_new = self.status.download.map(|d| d.0) != part.map(|d| d.0);
        self.status.download = part;
        if is_new
            || self
                .written
                .is_none_or(|w| w.elapsed() > Duration::from_millis(700))
        {
            self.write();
        }
    }

    pub fn write(&mut self) {
        self.written = Some(Instant::now());
        self.status.beat_ms = now_ms();
        // Only for people: the work goes on without it.
        let _ = self.queue.set_status(&self.status);
    }

    /// Call it often. Says whether the user cancelled, and keeps the status fresh.
    pub fn must_stop(&mut self) -> bool {
        if self.written.is_none_or(|w| w.elapsed() > BEAT) {
            self.write();
        }
        if !self.stopped && self.looked.is_none_or(|l| l.elapsed() > LOOK) {
            self.looked = Some(Instant::now());
            self.stopped = !self.job.is_empty() && self.queue.is_cancelled(&self.job);
        }
        self.stopped
    }

    pub fn check(&mut self) -> Step<()> {
        if self.must_stop() {
            return Err(Trouble::Cancelled);
        }
        Ok(())
    }
}
