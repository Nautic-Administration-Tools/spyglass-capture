//! What is to be done. A producer writes a job and then starts the worker. Every step is one rename.
use super::{is_id, new_id, now_ms, read, read_all};
use crate::{
    ai::job::{Job, State, Status, Work},
    files,
};
use std::{
    fs::{self, File, TryLockError},
    io::{self, ErrorKind},
    path::{Path, PathBuf},
};

const KEEP_DONE: usize = 200;
/// A job is tried this often when the worker stops in the middle of it.
const MAX_TRIES: u32 = 2;
const PAUSED: &str = "paused";

#[derive(Clone, Debug)]
pub struct Queue {
    folder: PathBuf,
}

/// Held by the one worker. The system lets it go when the worker ends in any way.
#[derive(Debug)]
pub struct Lock(#[allow(dead_code)] File);

impl Queue {
    /// `folder` is `Paths::ai`.
    pub fn new(folder: impl Into<PathBuf>) -> Self {
        Self {
            folder: folder.into(),
        }
    }

    fn place(&self, state: State) -> PathBuf {
        self.folder.join(match state {
            State::Waiting => "queue",
            State::Running => "running",
            State::Done => "done",
            State::Failed => "failed",
        })
    }
    fn file(&self, state: State, id: &str) -> PathBuf {
        self.place(state).join(format!("{id}.json"))
    }

    /// Returns the id. The same work that waits already is not added again. Start the worker after
    /// this, never before.
    pub fn add(&self, work: Work) -> io::Result<String> {
        if let Some(same) = self
            .list(State::Waiting)
            .into_iter()
            .find(|j| j.work == work)
        {
            return Ok(same.id);
        }
        let job = Job {
            id: new_id(),
            added_ms: now_ms(),
            work,
            ..Default::default()
        };
        self.write(State::Waiting, &job)?;
        Ok(job.id)
    }

    fn write(&self, state: State, job: &Job) -> io::Result<()> {
        files::write_atomic(&self.file(state, &job.id), &serde_json::to_vec_pretty(job)?)
    }

    /// Oldest first, but what waits is in the order of the work: the user, agents, then the rest.
    pub fn list(&self, state: State) -> Vec<Job> {
        let mut jobs: Vec<Job> = read_all(&self.place(state));
        if state == State::Waiting {
            jobs.sort_by_key(|j| j.work.asked);
        }
        jobs
    }

    pub fn find(&self, id: &str) -> Option<(State, Job)> {
        let states = [State::Waiting, State::Running, State::Done, State::Failed];
        let one = |state| read(&self.file(state, id)).map(|job| (state, job));
        is_id(id)
            .then(|| states.into_iter().find_map(one))
            .flatten()
    }

    /// `None`: another worker is at work.
    pub fn lock(&self) -> io::Result<Option<Lock>> {
        fs::create_dir_all(&self.folder)?;
        let file = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(self.folder.join("worker.lock"))?;
        match file.try_lock() {
            Ok(()) => Ok(Some(Lock(file))),
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Error(e)) => Err(e),
        }
    }

    /// For the worker that holds the lock: what the last one left goes back to the queue, or fails
    /// when it has stopped a worker too often.
    pub fn recover(&self) -> io::Result<()> {
        for mut job in self.list(State::Running) {
            job.tries += 1;
            if job.tries >= MAX_TRIES {
                self.fail(job, "This file stopped the work twice, so it was set aside")?;
            } else {
                self.write(State::Running, &job)?;
                self.go(&job.id, State::Running, State::Waiting)?;
            }
        }
        Ok(())
    }

    /// `None`: it was cancelled in the meantime.
    pub fn claim(&self, id: &str) -> io::Result<Option<Job>> {
        match self.go(id, State::Waiting, State::Running) {
            Ok(()) => Ok(read(&self.file(State::Running, id))),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn go(&self, id: &str, from: State, to: State) -> io::Result<()> {
        fs::create_dir_all(self.place(to))?;
        files::rename_with_retry(&self.file(from, id), &self.file(to, id))
    }

    /// Notes a finished step of a job that runs.
    pub fn keep(&self, job: &Job) -> io::Result<()> {
        self.write(State::Running, job)
    }

    pub fn finish(&self, mut job: Job) -> io::Result<()> {
        job.problem = None;
        self.end(State::Done, job)
    }

    /// `problem` is one sentence without its full stop.
    pub fn fail(&self, mut job: Job, problem: &str) -> io::Result<()> {
        job.problem = Some(problem.to_owned());
        self.end(State::Failed, job)
    }

    /// The new file comes first: a crash between the two steps can only do the work again.
    fn end(&self, state: State, mut job: Job) -> io::Result<()> {
        job.ended_ms = now_ms();
        self.write(state, &job)?;
        let _ = fs::remove_file(self.file(State::Running, &job.id));
        let _ = fs::remove_file(self.cancel_file(&job.id));
        let folder = self.place(state);
        let mut names: Vec<_> = fs::read_dir(folder)?.flatten().map(|f| f.path()).collect();
        names.sort();
        let extra = names.len().saturating_sub(KEEP_DONE);
        names[..extra]
            .iter()
            .for_each(|old| drop(fs::remove_file(old)));
        Ok(())
    }

    /// Lets the worker put a job back, for when it has to stop.
    pub fn put_back(&self, id: &str) -> io::Result<()> {
        self.go(id, State::Running, State::Waiting)
    }

    /// Tries a job that failed once more. Start the worker after this.
    pub fn again(&self, id: &str) -> io::Result<()> {
        let Some((State::Failed, mut job)) = self.find(id) else {
            return Err(ErrorKind::NotFound.into());
        };
        (job.tries, job.problem, job.ended_ms) = (0, None, 0);
        self.write(State::Waiting, &job)?;
        fs::remove_file(self.file(State::Failed, id))
    }

    fn cancel_file(&self, id: &str) -> PathBuf {
        self.folder.join("cancel").join(id)
    }

    /// Takes a job from the queue, or asks the worker to stop with it. Returns false when it was
    /// already over.
    pub fn cancel(&self, id: &str) -> io::Result<bool> {
        if !is_id(id) {
            return Ok(false);
        }
        if fs::remove_file(self.file(State::Waiting, id)).is_ok() {
            return Ok(true);
        }
        if !self.file(State::Running, id).exists() {
            return Ok(false);
        }
        files::write_atomic(&self.cancel_file(id), b"")?;
        Ok(true)
    }

    pub fn is_cancelled(&self, id: &str) -> bool {
        self.cancel_file(id).exists()
    }

    /// For the worker, after it stopped.
    pub fn drop_cancelled(&self, id: &str) {
        let _ = fs::remove_file(self.file(State::Running, id));
        let _ = fs::remove_file(self.cancel_file(id));
    }

    /// Removes a job that is over from the list. The result stays.
    pub fn forget(&self, id: &str) {
        if is_id(id) {
            let _ = fs::remove_file(self.file(State::Done, id));
            let _ = fs::remove_file(self.file(State::Failed, id));
        }
    }

    /// The worker finishes no other job until the user says so. Start the worker after `false`.
    pub fn pause(&self, on: bool) -> io::Result<()> {
        let file = self.folder.join(PAUSED);
        if on {
            return files::write_atomic(&file, b"");
        }
        match fs::remove_file(file) {
            Err(e) if e.kind() != ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }
    pub fn is_paused(&self) -> bool {
        self.folder.join(PAUSED).exists()
    }

    /// Held by the recorder while it records a video, so heavy work can wait. `None`: it cannot be
    /// told, and the recording goes on all the same.
    pub fn mark_recording(&self) -> Option<Lock> {
        fs::create_dir_all(&self.folder).ok()?;
        let file = self.recording_file().ok()?;
        file.try_lock().is_ok().then_some(Lock(file))
    }
    pub fn is_recording(&self) -> bool {
        self.recording_file()
            .is_ok_and(|f| matches!(f.try_lock(), Err(TryLockError::WouldBlock)))
    }
    fn recording_file(&self) -> io::Result<File> {
        let path = self.folder.join("recording.lock");
        File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(path)
    }

    pub fn status(&self) -> Status {
        read(&self.folder.join("status.json")).unwrap_or_default()
    }
    pub fn set_status(&self, status: &Status) -> io::Result<()> {
        let bytes = serde_json::to_vec(status)?;
        files::write_atomic(&self.folder.join("status.json"), &bytes)
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }
}
