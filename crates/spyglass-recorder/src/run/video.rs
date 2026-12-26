//! A video recording.
use super::{ask_for, files::settle, notice, Every, Tell, BEAT};
use crate::{film::Plain, fit::Fit, recording::Recording, sources::Sources, Devices};
use anyhow::{Context, Result};
use spyglass_core::{
    ai::Queue,
    files,
    inbox::{Inbox, Kind, NewEntry},
    recording::{Job, Report, Request},
};
use spyglass_platform::recording::{Clock, Film, SoundSystem, SECOND};
use std::{
    fs,
    rc::Rc,
    sync::mpsc::{Receiver, RecvTimeoutError, TryRecvError},
    thread,
    time::Duration,
};

/// The graphics card can refuse after it began. Within this time the recording starts again
/// through memory, and nobody loses more than that.
const YOUNG_MS: u64 = 3_000;
/// How often the sound is emptied while waiting for `Go`.
const WAITING: Duration = Duration::from_millis(100);
/// The resident takes a silent recorder for a dead one, so `Ready` is said again this often.
const STILL_READY: i64 = 3 * SECOND;

/// The ways from the screen to the file, the best one first.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Way {
    /// Everything stays on the graphics card.
    Card,
    /// Through memory, with the encoder of the graphics card or with the one of Windows. A
    /// graphics card can promise an encoder and then refuse.
    Memory { hardware: bool },
}

const WAYS: [Way; 3] = [
    Way::Card,
    Way::Memory { hardware: true },
    Way::Memory { hardware: false },
];
/// When the user wants the graphics card left alone: the encoder of Windows and nothing else.
const PROCESSOR: [Way; 1] = [Way::Memory { hardware: false }];

struct Studio<'a> {
    job: &'a Job,
    devices: &'a mut dyn Devices,
    system: Rc<dyn SoundSystem>,
    clock: Rc<dyn Clock>,
}

impl Studio<'_> {
    fn open(&mut self, way: Way) -> Result<Box<dyn Film>> {
        let sound = !self.job.sounds.is_empty();
        match way {
            Way::Card => self
                .devices
                .fast_film(self.job, sound)
                .context("No way on the graphics card")?,
            Way::Memory { hardware } => {
                let pictures = self.devices.pictures(self.job)?;
                let (width, height) = pictures.size();
                let fit = Fit::within(width, height, self.job.options.size);
                let file = self
                    .devices
                    .video_file(self.job, fit.size, sound, hardware)?;
                Ok(Box::new(Plain::new(pictures, fit, file)))
            }
        }
    }

    /// The first way from `ways` that opens, and the ways after it.
    fn prepare<'w>(&mut self, mut ways: &'w [Way]) -> Result<(Box<dyn Film>, Way, &'w [Way])> {
        loop {
            let (&way, rest) = ways.split_first().context("No way to record")?;
            match self.open(way) {
                Ok(film) => return Ok((film, way, rest)),
                Err(e) if rest.is_empty() => return Err(e),
                Err(e) => eprintln!("Recording another way: {e:#}"),
            }
            ways = rest;
        }
    }

    /// What is missing of the sound and the webcam.
    fn missing(&self, recording: &Recording) -> Option<String> {
        let all = [self.devices.webcam_trouble(), recording.missing()];
        let all: Vec<_> = all.into_iter().flatten().collect();
        (!all.is_empty()).then(|| all.join(". "))
    }

    fn sources(&self) -> Sources {
        Sources::new(self.system.clone(), &self.job.sounds, self.clock.now())
    }

    /// Writes the first picture. A way that refuses it gives way to the next one.
    fn begin<'w>(
        &mut self,
        mut ready: Option<(Box<dyn Film>, Way, &'w [Way])>,
        mut ways: &'w [Way],
        mut sources: Option<Sources>,
    ) -> Result<(Recording, Way, &'w [Way])> {
        loop {
            let (film, way, rest) = match ready.take() {
                Some(ready) => ready,
                None => self.prepare(ways)?,
            };
            let sounds = sources.take().unwrap_or_else(|| self.sources());
            let wait = || thread::sleep(Duration::from_millis(5));
            let fps = self.job.options.frame_rate;
            match Recording::start_at(fps, self.clock.clone(), film, sounds, wait) {
                Ok(recording) => return Ok((recording, way, rest)),
                Err(e) if rest.is_empty() => return Err(e),
                Err(e) => eprintln!("Recording another way: {e:#}"),
            }
            ways = rest;
        }
    }
}

/// Holds until `Go`, without writing anything. `false` means that nothing is wanted any more.
fn hold(
    requests: &Receiver<Request>,
    sources: &mut Sources,
    clock: &Rc<dyn Clock>,
    tell: &mut Tell,
) -> bool {
    let mut again = Every::new(clock, STILL_READY);
    // Without sound there is nothing to empty, and little reason to wake.
    let look = if sources.is_empty() {
        WAITING * 10
    } else {
        WAITING
    };
    loop {
        match requests.recv_timeout(look) {
            Ok(Request::Go) => return true,
            Ok(Request::Stop | Request::Discard) | Err(RecvTimeoutError::Disconnected) => {
                return false
            }
            Ok(_) | Err(RecvTimeoutError::Timeout) => {}
        }
        if again.due() {
            tell(&Report::Ready);
        }
        // What is heard now is not part of the recording.
        let now = clock.now();
        sources.look(now);
        sources.read(now, |_, _, _| {});
    }
}

pub(crate) fn video(
    job: &Job,
    requests: &Receiver<Request>,
    tell: &mut Tell,
    devices: &mut dyn Devices,
) -> Result<Report> {
    fs::create_dir_all(&job.folder).context("The folder for videos cannot be made")?;
    let system = devices.sounds()?;
    let clock = devices.clock();
    if job.options.webcam.on {
        devices.open_webcam(&job.options.webcam);
    }
    let ways: &[Way] = match job.processor_only {
        true => &PROCESSOR,
        false => &WAYS,
    };
    let mut studio = Studio {
        job,
        devices,
        system,
        clock: clock.clone(),
    };
    let (mut ready, mut sources) = (None, None);
    if job.wait {
        let prepared = studio.prepare(ways)?;
        let mut heard = studio.sources();
        tell(&Report::Ready);
        if !hold(requests, &mut heard, &clock, tell) {
            drop(prepared);
            fs::remove_file(&job.temporary)
                .or_else(|e| match e.kind() {
                    std::io::ErrorKind::NotFound => Ok(()),
                    _ => Err(e),
                })
                .context("The unused video could not be removed")?;
            return Ok(Report::Discarded);
        }
        (ready, sources) = (Some(prepared), Some(heard));
    }
    // Heavy work in the background waits while this is held.
    let ai = job.inbox.parent().map(|data| Queue::new(data.join("ai")));
    let busy = ai.and_then(|queue| queue.mark_recording());
    let (mut recording, mut way, mut rest) = studio.begin(ready, ways, sources)?;
    let mut said = studio.missing(&recording);
    tell(&Report::Started {
        notice: said.clone(),
    });
    let mut beat = Every::new(&clock, BEAT);
    let trouble = loop {
        // Sleeping is precise on Windows, and waiting for a message is not.
        let wait = recording.until_next().clamp(0, SECOND / 10) as u64;
        thread::sleep(Duration::from_nanos(wait * 100));
        match requests.try_recv() {
            Ok(Request::Pause) => {
                if let Err(e) = recording.pause() {
                    break Some(e);
                }
            }
            Ok(Request::Resume) => recording.resume(),
            Ok(Request::Stop) | Err(TryRecvError::Disconnected) => break None,
            Ok(Request::Discard) => {
                let _ = recording.finish();
                fs::remove_file(&job.temporary)
                    .context("The discarded video could not be removed")?;
                return Ok(Report::Discarded);
            }
            Ok(
                Request::Start(_)
                | Request::StartAudio(_)
                | Request::Listen { .. }
                | Request::Cameras
                | Request::Go,
            )
            | Err(TryRecvError::Empty) => {}
        }
        if let Err(e) = recording.step() {
            if way != Way::Card || recording.ms() > YOUNG_MS || rest.is_empty() {
                break Some(e);
            }
            eprintln!("Recording again another way: {e:#}");
            // The file is let go of before it is made again.
            drop(recording);
            (recording, way, rest) = studio.begin(None, rest, None)?;
        }
        notice(&mut said, studio.missing(&recording), tell);
        if beat.due() {
            tell(&Report::Time { ms: recording.ms() });
        }
    };
    if let Some(e) = &trouble {
        eprintln!("The recording stopped: {e:#}");
    }
    let ((width, height), ms) = (recording.size(), recording.ms());
    let completed = recording.finish();
    // Even a file that could not be completed plays up to its last fragment.
    if fs::metadata(&job.temporary).map_or(0, |m| m.len()) == 0 {
        completed?;
    } else if let Err(e) = completed {
        eprintln!("{e:#}");
    }
    settle([job.temporary.as_path()]);
    let path = files::name_new(&job.temporary, &job.folder, &job.stem, "mp4")
        .with_context(|| format!("The video is kept as {}", job.temporary.display()))?;
    let entry = NewEntry {
        path: path.clone(),
        time_ms: job.time_ms,
        kind: Kind::Video,
        width,
        height,
        app: job.app.clone(),
        window_title: job.window_title.clone(),
    };
    if let Err(e) = Inbox::new(&job.inbox).leave(&entry) {
        eprintln!("The video could not be added to the history: {e}");
    }
    drop(busy);
    if let Some(transcript) = &job.transcript {
        ask_for(transcript, &path, Vec::new(), job.time_ms, &job.app);
    }
    Ok(Report::Saved {
        path,
        width,
        height,
        ms,
    })
}
