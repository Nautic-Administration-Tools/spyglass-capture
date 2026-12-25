//! One audio recording: every source mixed into one file and, when asked, also each source in a
//! file of its own, all on the same timeline. Sound is written as it comes, so hours of it take no
//! more memory than a second.
use crate::{mixer::Mixer, recording::SOUND_LAG, sources::Sources, timeline::Timeline};
use anyhow::Result;
use spyglass_platform::recording::{Clock, Encoder, SECOND};
use std::{path::PathBuf, rc::Rc};

/// A file never ends up shorter than this, because an empty one cannot be completed.
const SHORTEST: i64 = SECOND / 5;
/// Sound from before the start that still counts.
const SLACK: i64 = SECOND / 30;

/// The file of one source.
pub struct Single {
    mixer: Mixer,
    /// `None` after it failed. The mixed file goes on.
    file: Option<Box<dyn Encoder>>,
    pub path: PathBuf,
}

impl Single {
    pub fn new(file: Box<dyn Encoder>, path: PathBuf) -> Self {
        Self {
            mixer: Mixer::new(),
            file: Some(file),
            path,
        }
    }

    fn write(&mut self, until: i64, samples: &mut Vec<i16>) {
        let at = self.mixer.take_into(until, samples);
        if samples.is_empty() {
            return;
        }
        if let Some(file) = &mut self.file {
            if let Err(e) = file.sound(samples, at) {
                eprintln!("The file of one source stopped: {e:#}");
                self.file = None;
            }
        }
    }
}

pub struct AudioRecording {
    clock: Rc<dyn Clock>,
    sounds: Sources,
    file: Box<dyn Encoder>,
    mixer: Mixer,
    /// Empty, or one for each source.
    singles: Vec<Single>,
    time: Timeline,
    /// What is on its way to an encoder.
    block: Vec<i16>,
}

/// What `finish` leaves.
pub struct Ended {
    pub ms: u64,
    /// The source and file of each separate file, complete or not.
    pub singles: Vec<PathBuf>,
}

impl AudioRecording {
    pub fn start(
        clock: Rc<dyn Clock>,
        sounds: Sources,
        file: Box<dyn Encoder>,
        singles: Vec<Single>,
    ) -> Self {
        let time = Timeline::new(clock.now());
        Self {
            clock,
            sounds,
            file,
            mixer: Mixer::new(),
            singles,
            time,
            block: Vec::new(),
        }
    }

    /// The recording began at `at`, a moment ago: what was heard since then belongs to it, such
    /// as while the files were made.
    pub fn since(mut self, at: i64) -> Self {
        self.time = Timeline::new(at);
        self
    }

    pub fn ms(&self) -> u64 {
        self.mixer.ms()
    }

    pub fn sources(&mut self) -> &mut Sources {
        &mut self.sounds
    }

    pub fn pause(&mut self) -> Result<()> {
        if !self.time.is_paused() {
            self.step()?;
            self.time.pause(self.clock.now());
        }
        Ok(())
    }

    pub fn resume(&mut self) {
        self.time.resume(self.clock.now());
    }

    /// Writes what is due. Call it many times a second.
    pub fn step(&mut self) -> Result<()> {
        let now = self.clock.now();
        self.time.tick(now);
        self.sounds.look(now);
        let (time, mixer, singles) = (&self.time, &mut self.mixer, &mut self.singles);
        self.sounds.read(now, |source, slot, packet| {
            if let Some(at) = time.place(packet.time, SLACK) {
                mixer.add(slot, at, packet);
                if let Some(single) = singles.get_mut(source) {
                    single.mixer.add(slot, at, packet);
                }
            }
        });
        if self.time.is_paused() {
            return Ok(());
        }
        self.write(self.time.active(now) - SOUND_LAG)
    }

    fn write(&mut self, until: i64) -> Result<()> {
        for single in &mut self.singles {
            single.write(until, &mut self.block);
        }
        let at = self.mixer.take_into(until, &mut self.block);
        match self.block.is_empty() {
            true => Ok(()),
            false => self.file.sound(&self.block, at),
        }
    }

    /// Completes the files. A failure of the mixed file is returned after all are tried.
    pub fn finish(mut self) -> (Ended, Result<()>) {
        let last = self.step();
        let end = self.time.active(self.clock.now()).max(SHORTEST);
        let rest = self.write(end);
        let ms = self.mixer.ms();
        let mut singles = Vec::new();
        for single in self.singles {
            if let Some(Err(e)) = single.file.map(|f| f.finish()) {
                eprintln!("The file of one source is not complete: {e:#}");
            }
            singles.push(single.path);
        }
        if let Err(e) = last.and(rest) {
            eprintln!("The end of the recording is missing: {e:#}");
        }
        let done = self.file.finish();
        (Ended { ms, singles }, done)
    }
}
