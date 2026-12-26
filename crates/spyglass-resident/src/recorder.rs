//! Runs `spyglass-recorder` for one video or audio recording: starts it, talks to it, and notices
//! when it dies or stops answering. Dropping this closes its input, and then it saves the file by
//! itself.
use spyglass_core::{
    audio::AudioSource,
    files,
    inbox::{Inbox, Kind, NewEntry},
    log, mp4,
    recording::{line, place_sources, separate_stem, AudioJob, Job, Report, Request, Transcript},
};
use spyglass_platform::Monitor;
use spyglass_ui_model::{backend::Wake, flow::Event};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Command, Stdio},
    sync::mpsc::{self, Receiver, Sender},
    time::{Duration, Instant},
};

/// A file with less than this holds no picture that plays.
const WORTH_KEEPING: u64 = 4096;
/// Sound takes far less room. With less than this there are only the headers.
const AUDIO_WORTH_KEEPING: u64 = 2048;

/// What the program is started for.
#[derive(Clone, Debug)]
pub enum Work {
    Video(Job),
    Audio(AudioJob),
}

impl Work {
    pub fn transcript(&self) -> Option<&Transcript> {
        match self {
            Self::Video(job) => job.transcript.as_ref(),
            Self::Audio(job) => job.transcript.as_ref(),
        }
    }

    fn request(&self) -> Request {
        match self {
            Self::Video(job) => Request::Start(job.clone()),
            Self::Audio(job) => Request::StartAudio(job.clone()),
        }
    }
}

/// How long the recorder may say nothing.
#[derive(Clone, Copy, Debug)]
pub struct Patience {
    /// Until the first picture. Devices and encoders load.
    pub start: Duration,
    pub between: Duration,
    /// While it completes the file.
    pub finishing: Duration,
}

impl Default for Patience {
    fn default() -> Self {
        Self {
            start: Duration::from_secs(20),
            between: Duration::from_secs(10),
            finishing: Duration::from_secs(60),
        }
    }
}

enum Heard {
    Said(Report),
    /// Its output closed.
    Ended,
    /// What was saved of the recording after it was lost.
    Rescued(Option<PathBuf>),
}

pub struct Recorder {
    child: Child,
    input: Option<ChildStdin>,
    heard: Receiver<Heard>,
    sender: Sender<Heard>,
    wake: Wake,
    work: Work,
    patience: Patience,
    deadline: Instant,
    /// Nothing more is expected from the program itself.
    lost: bool,
    /// Started with `Job::wait` and no `Go` yet, so nothing is recorded.
    waiting: bool,
    /// As they were at the start. A change ends the recording.
    pub monitors: Vec<Monitor>,
}

impl Recorder {
    pub fn start(
        program: &Path,
        work: Work,
        monitors: Vec<Monitor>,
        patience: Patience,
        wake: Wake,
    ) -> std::io::Result<Self> {
        let mut command = Command::new(program);
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut child = command.spawn()?;
        let input = child.stdin.take();
        let output = child.stdout.take();
        let (sender, heard) = mpsc::channel();
        let (tell, waker) = (sender.clone(), wake.clone());
        std::thread::spawn(move || {
            for text in output.into_iter().flat_map(|o| BufReader::new(o).lines()) {
                let Ok(text) = text else { break };
                if let Ok(report) = serde_json::from_str(&text) {
                    if tell.send(Heard::Said(report)).is_err() {
                        return;
                    }
                    waker();
                }
            }
            let _ = tell.send(Heard::Ended);
            waker();
        });
        let mut this = Self {
            child,
            input,
            heard,
            sender,
            wake,
            work: work.clone(),
            patience,
            deadline: Instant::now() + patience.start,
            lost: false,
            waiting: matches!(&work, Work::Video(job) if job.wait),
            monitors,
        };
        this.send(&work.request());
        Ok(this)
    }

    pub fn send(&mut self, request: &Request) {
        if matches!(request, Request::Stop | Request::Discard) {
            self.deadline = Instant::now() + self.patience.finishing;
        }
        if *request == Request::Go {
            self.waiting = false;
            // As for a start: the first picture can take a moment.
            self.deadline = Instant::now() + self.patience.start;
        }
        if let Some(input) = &mut self.input {
            // A recorder that is gone shows by its output closing.
            let _ = input.write_all(line(request).as_bytes());
            let _ = input.flush();
        }
    }

    /// What was asked for after the recording.
    pub fn transcript(&self) -> Option<&Transcript> {
        self.work.transcript()
    }

    /// What happened since the last look, and when to look again for silence.
    pub fn look(&mut self, now: Instant) -> (Vec<Event>, Duration) {
        let mut events = Vec::new();
        while let Ok(heard) = self.heard.try_recv() {
            match heard {
                Heard::Said(report) if !self.lost => {
                    // A recorder that completes the file keeps the longer time.
                    self.deadline = self.deadline.max(now + self.patience.between);
                    events.push(Event::Recorder(report));
                }
                Heard::Ended if !self.lost => self.give_up("The recorder ended unexpectedly"),
                Heard::Rescued(kept) => events.push(Event::RecorderLost { kept }),
                _ => {}
            }
        }
        if !self.lost && now >= self.deadline {
            self.give_up("The recorder does not answer");
        }
        let left = self.deadline.saturating_duration_since(now);
        let left = if self.lost {
            Duration::from_secs(1)
        } else {
            left
        };
        (events, left.max(Duration::from_millis(10)))
    }

    /// Ends the program and keeps what it wrote. On a thread, because a slow drive must not stop
    /// the resident.
    fn give_up(&mut self, why: &'static str) {
        self.lost = true;
        log::note(why, &[]);
        self.input = None;
        let _ = self.child.kill();
        // Waiting is short after a kill, and frees the file.
        let _ = self.child.wait();
        let (work, sender, wake) = (self.work.clone(), self.sender.clone(), self.wake.clone());
        let waiting = self.waiting;
        std::thread::spawn(move || {
            // Before `Go` the file holds nothing that anybody wanted to keep.
            let kept = match (waiting, &work) {
                (true, Work::Video(job)) => {
                    let _ = fs::remove_file(&job.temporary);
                    None
                }
                _ => rescue(&work),
            };
            let _ = sender.send(Heard::Rescued(kept));
            wake();
        });
    }
}

/// Gives what was written its length, so players can jump in it. It also plays without.
fn settle(file: &Path) {
    if let Err(e) = mp4::settle(file) {
        if e.kind() != std::io::ErrorKind::NotFound {
            log::failed("Completing a part of a recording", e);
        }
    }
}

/// Gives a part of a recording its name and its place in the history. The file is fragmented, so
/// it plays up to the last fragment.
fn rescue(work: &Work) -> Option<PathBuf> {
    let (temporary, folder, stem, extension, enough) = match work {
        Work::Video(j) => (&j.temporary, &j.folder, &j.stem, "mp4", WORTH_KEEPING),
        Work::Audio(j) => (&j.temporary, &j.folder, &j.stem, "m4a", AUDIO_WORTH_KEEPING),
    };
    if fs::metadata(temporary).ok()?.len() < enough {
        let _ = fs::remove_file(temporary);
        return None;
    }
    settle(temporary);
    let path =
        files::name_new(temporary, folder, stem, extension).unwrap_or_else(|_| temporary.clone());
    let mut sources = Vec::new();
    if let Work::Audio(j) = work {
        let single = |(i, source): (usize, &AudioSource)| {
            let name = format!("{}.m4a", separate_stem(temporary, i + 1));
            (folder.join(name), source.clone())
        };
        let singles: Vec<_> = j.sources.iter().enumerate().map(single).collect();
        singles.iter().for_each(|(file, _)| settle(file));
        sources = place_sources(&path, singles);
    }
    let (inbox, entry) = match work {
        Work::Video(j) => {
            let entry = NewEntry {
                time_ms: j.time_ms,
                kind: Kind::Video,
                app: j.app.clone(),
                window_title: j.window_title.clone(),
                ..NewEntry::default()
            };
            (&j.inbox, entry)
        }
        Work::Audio(j) => {
            let entry = NewEntry {
                time_ms: j.time_ms,
                kind: Kind::Audio,
                ..NewEntry::default()
            };
            (&j.inbox, entry)
        }
    };
    let entry = NewEntry {
        path: path.clone(),
        ..entry
    };
    if let Err(e) = Inbox::new(inbox).leave(&entry) {
        log::failed("Adding a recording to the history", e);
    }
    if let Some(transcript) = work.transcript() {
        match transcript.queue(&path, sources, entry.time_ms, &entry.app) {
            Ok(_) => {
                if let Err(e) = spyglass_platform::work::start_ai_work() {
                    log::failed("Starting the work on a transcript", e);
                }
            }
            Err(e) => log::failed("Asking for a transcript", e),
        }
    }
    Some(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_lost_recorder_wrote_keeps_its_place_in_the_history() {
        let dir = tempfile::tempdir().unwrap();
        let job = Job {
            folder: dir.path().to_owned(),
            stem: "quay".into(),
            temporary: dir.path().join("quay.recording-1.mp4"),
            inbox: dir.path().join("inbox"),
            ..Job::default()
        };
        let work = Work::Video(job.clone());
        assert_eq!(rescue(&work), None, "no file at all");
        fs::write(&job.temporary, [0; 100]).unwrap();
        assert_eq!(rescue(&work), None, "no picture in it");
        assert!(!job.temporary.exists());
        fs::write(&job.temporary, [0; 9000]).unwrap();
        assert_eq!(rescue(&work), Some(dir.path().join("quay.mp4")));
        let notes = Inbox::new(&job.inbox).waiting();
        assert_eq!((notes.len(), notes[0].1.kind), (1, Kind::Video));
    }

    #[test]
    fn a_small_part_of_an_audio_recording_is_kept_too() {
        let dir = tempfile::tempdir().unwrap();
        let job = AudioJob {
            folder: dir.path().to_owned(),
            stem: "call".into(),
            temporary: dir.path().join("call.recording-1.m4a"),
            sources: vec![AudioSource::DefaultMicrophone],
            inbox: dir.path().join("inbox"),
            ..AudioJob::default()
        };
        fs::write(&job.temporary, [0; 3000]).unwrap();
        let single = dir.path().join("call.recording-1.source 1.m4a");
        fs::write(single, [0; 3000]).unwrap();
        let kept = rescue(&Work::Audio(job.clone()));
        assert_eq!(kept, Some(dir.path().join("call.m4a")));
        assert!(dir.path().join("call sources/My microphone.m4a").is_file());
        let notes = Inbox::new(&job.inbox).waiting();
        assert_eq!((notes.len(), notes[0].1.kind), (1, Kind::Audio));
    }
}
