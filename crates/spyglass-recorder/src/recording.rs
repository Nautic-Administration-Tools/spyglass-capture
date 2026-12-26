//! One video recording: pictures at a steady rate and mixed sound, both on the capture clock, with
//! the paused time left out. A picture that did not change is written only twice a second. It
//! knows no devices, so tests give it made-up ones.
use crate::{mixer::Mixer, sources::Sources, timeline::Timeline};
use anyhow::{bail, Result};
use spyglass_platform::recording::{Clock, Film, SECOND};
use std::rc::Rc;

/// Pictures a second, unless the user chose otherwise.
pub const FPS: u32 = 30;
/// An unchanged picture is written again after this long, so a crash loses little and players stay
/// happy.
const STILL: i64 = SECOND / 2;
/// After a change the picture is written this many times more, because the encoder sharpens it
/// with each one.
const SETTLE: u32 = 8;
/// Sound is written this far behind the clock, because devices deliver it a little late.
pub(crate) const SOUND_LAG: i64 = SECOND / 4;
/// The first picture must come within this time.
const FIRST_PICTURE: i64 = 4 * SECOND;

pub struct Recording {
    clock: Rc<dyn Clock>,
    film: Box<dyn Film>,
    sounds: Sources,
    mixer: Mixer,
    time: Timeline,
    /// How long one picture is.
    frame: i64,
    /// The length so far, counted in pictures of the video.
    frames: i64,
    /// Up to where pictures are in the file. Less than `frames` while nothing changes.
    written: i64,
    /// The picture taken last is not written yet.
    changed: bool,
    /// How many times it is still written at the full rate.
    settling: u32,
}

impl Recording {
    /// Waits for the first picture and writes it. `wait` sleeps a moment between looks.
    pub fn start(
        clock: Rc<dyn Clock>,
        film: Box<dyn Film>,
        sounds: Sources,
        wait: impl FnMut(),
    ) -> Result<Self> {
        Self::start_at(FPS, clock, film, sounds, wait)
    }

    /// With this many pictures a second.
    pub fn start_at(
        fps: u32,
        clock: Rc<dyn Clock>,
        mut film: Box<dyn Film>,
        sounds: Sources,
        mut wait: impl FnMut(),
    ) -> Result<Self> {
        let frame = SECOND / i64::from(fps.max(1));
        let asked = clock.now();
        while !film.take()? {
            if clock.now() - asked > FIRST_PICTURE {
                bail!("Windows gave no picture of the screen");
            }
            wait();
        }
        if !film.write(0, frame)? {
            bail!("The encoder did not take the first picture");
        }
        // The first picture can take the encoder a moment. The recording begins after it, so no
        // gap follows it.
        let time = Timeline::new(clock.now());
        Ok(Self {
            clock,
            film,
            sounds,
            mixer: Mixer::new(),
            time,
            frame,
            frames: 1,
            written: 1,
            changed: false,
            settling: SETTLE,
        })
    }

    /// Length of the video so far in milliseconds.
    pub fn ms(&self) -> u64 {
        (self.frames * self.frame / (SECOND / 1000)).max(0) as u64
    }

    pub fn size(&self) -> (u32, u32) {
        self.film.size()
    }

    pub fn is_paused(&self) -> bool {
        self.time.is_paused()
    }

    /// What is missing of the sound.
    pub fn missing(&self) -> Option<String> {
        self.sounds.missing()
    }

    /// How long until the next picture is due, in clock units.
    pub fn until_next(&self) -> i64 {
        match self.time.is_paused() {
            true => SECOND / 10,
            false => {
                (self.frames * self.frame - self.time.active(self.clock.now())).clamp(0, self.frame)
            }
        }
    }

    pub fn pause(&mut self) -> Result<()> {
        if !self.time.is_paused() {
            self.step()?;
            self.fill()?;
            self.time.pause(self.clock.now());
        }
        Ok(())
    }

    pub fn resume(&mut self) {
        self.time.resume(self.clock.now());
    }

    /// Writes what is due. Call it about once per picture.
    pub fn step(&mut self) -> Result<()> {
        let now = self.clock.now();
        self.time.tick(now);
        self.listen(now);
        if self.time.is_paused() {
            return Ok(());
        }
        let active = self.time.active(self.clock.now());
        let due = active / self.frame;
        if due >= self.frames {
            self.picture(due)?;
            self.frames = due + 1;
        }
        self.write_sound(active - SOUND_LAG)
    }

    /// The picture of number `due`. What is skipped before it shows the one written last. An
    /// encoder that is behind takes nothing, and then the next call makes up for it.
    fn picture(&mut self, due: i64) -> Result<()> {
        self.changed |= self.film.take()?;
        if self.changed {
            if self.written < due {
                self.repeat_until(due)?;
            }
            if self.film.write(due * self.frame, self.frame)? {
                self.written = due + 1;
                self.changed = false;
                self.settling = SETTLE;
            }
        } else if self.settling > 0 {
            self.settling -= 1;
            self.repeat_until(due + 1)?;
        } else if due + 1 - self.written >= STILL / self.frame {
            // Forget what was said while things moved.
            self.film.keyed();
            self.repeat_until(due + 1)?;
            if self.film.keyed() {
                self.settling = SETTLE;
            }
        }
        Ok(())
    }

    fn repeat_until(&mut self, end: i64) -> Result<()> {
        let (at, length) = (self.written * self.frame, (end - self.written) * self.frame);
        if self.film.repeat(at, length)? {
            self.written = end;
        }
        Ok(())
    }

    /// Makes the pictures reach as far as the recording.
    fn fill(&mut self) -> Result<()> {
        if self.written < self.frames {
            self.repeat_until(self.frames)?;
        }
        Ok(())
    }

    fn listen(&mut self, now: i64) {
        self.sounds.look(now);
        let (time, mixer, frame) = (&self.time, &mut self.mixer, self.frame);
        self.sounds.read(now, |_, slot, packet| {
            if let Some(at) = time.place(packet.time, frame) {
                mixer.add(slot, at, packet);
            }
        });
    }

    fn write_sound(&mut self, until: i64) -> Result<()> {
        if self.sounds.is_empty() {
            return Ok(());
        }
        let (at, samples) = self.mixer.take(until);
        match samples.is_empty() {
            true => Ok(()),
            false => self.film.sound(&samples, at),
        }
    }

    /// Completes the file. The sound ends with the last picture.
    pub fn finish(mut self) -> Result<()> {
        // Also after trouble the file is worth completing.
        let last = self.step().and_then(|()| self.fill());
        let sound = self.write_sound(self.frames * self.frame);
        self.film.finish()?;
        if let Err(e) = last.and(sound) {
            eprintln!("The end of the recording is missing: {e:#}");
        }
        Ok(())
    }
}
