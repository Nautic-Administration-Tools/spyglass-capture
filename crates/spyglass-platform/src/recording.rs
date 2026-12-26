//! What a video recording needs from the system: pictures, sound, a clock and a file writer. The
//! traits keep the sources apart from the writer, so tests can feed made-up pictures and sound.
//! Only `spyglass-recorder` turns this on, so the resident carries none of it.
use anyhow::{bail, Result};
use spyglass_core::video::VideoQuality;

mod inset;
mod nv12;
pub use inset::{Feed, Inset, Placed};
pub use nv12::{nv12_bytes, nv12_from_bgra};

/// Sound is 16-bit stereo at this rate everywhere.
pub const SOUND_RATE: u32 = 48_000;
/// Times are in units of 100 nanoseconds, as the system's capture clock counts.
pub const SECOND: i64 = 10_000_000;

pub trait Clock {
    fn now(&self) -> i64;
}

pub trait Pictures {
    /// Width and height of every picture. Fixed.
    fn size(&self) -> (u32, u32);
    /// Takes the newest picture. `false` when nothing changed since the last call, and then the
    /// picture taken before stays.
    fn take(&mut self) -> Result<bool>;
    /// Shows the picture taken last: top-down BGRA, rows the given number of bytes apart.
    fn read(&mut self, see: &mut dyn FnMut(&[u8], usize)) -> Result<()>;

    /// `take` and a copy into `out`, without padding between the rows.
    fn newest(&mut self, out: &mut Vec<u8>) -> Result<bool> {
        if !self.take()? {
            return Ok(false);
        }
        let (width, height) = self.size();
        let row = width as usize * 4;
        out.resize(row * height as usize, 0);
        self.read(&mut |from, pitch| {
            for (line, from) in out.chunks_exact_mut(row).zip(from.chunks(pitch)) {
                line.copy_from_slice(&from[..row]);
            }
        })?;
        Ok(true)
    }
}

/// Pictures that go into a video file: where they come from and the file writer together, so the
/// pictures can stay on the graphics card all the way.
pub trait Film {
    /// The size of the video.
    fn size(&self) -> (u32, u32);
    /// As in `Pictures`.
    fn take(&mut self) -> Result<bool>;
    /// Writes the picture taken last. `false` when the encoder is behind, and then nothing was
    /// written.
    fn write(&mut self, at: i64, duration: i64) -> Result<bool>;
    /// Writes the picture of the last `write` again, also when a newer one was taken since.
    fn repeat(&mut self, at: i64, duration: i64) -> Result<bool>;
    /// A picture was written whole since the last call, to seek to. It looks rougher than the ones
    /// before it until it was written a few more times.
    fn keyed(&mut self) -> bool {
        false
    }
    fn sound(&mut self, samples: &[i16], at: i64) -> Result<()>;
    /// Completes the file.
    fn finish(self: Box<Self>) -> Result<()>;
}

/// A stretch of sound as it arrived.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Packet {
    /// Clock time of the first sample.
    pub time: i64,
    /// Left and right in turns.
    pub samples: Vec<i16>,
}

pub trait Sound {
    /// The next packet, or `None` when there is nothing new. Never blocks. A system that records
    /// what the speakers play sends nothing while it is silent.
    fn read(&mut self) -> Result<Option<Packet>>;

    /// `read` into a packet that the caller keeps, so that nothing is allocated for each one.
    fn read_into(&mut self, packet: &mut Packet) -> Result<bool> {
        let next = self.read()?;
        Ok(next.map(|next| *packet = next).is_some())
    }
}

/// Tells when a process has ended, without asking for the list of all of them.
pub trait Watch {
    fn ended(&self) -> bool;
}

pub trait Encoder {
    /// Top-down BGRA of the size the encoder was made for.
    fn picture(&mut self, bgra: &[u8], at: i64, duration: i64) -> Result<()>;
    /// A picture without a copy in between: `fill` writes its `bytes` in NV12, as
    /// `nv12_from_bgra` does. `false` when the encoder is behind, and then nothing was written.
    fn picture_with(
        &mut self,
        _bytes: usize,
        _fill: &mut dyn FnMut(&mut [u8]) -> Result<()>,
        _at: i64,
        _duration: i64,
    ) -> Result<bool> {
        bail!("This file holds sound only")
    }
    /// The last picture again. `false` when it was not written.
    fn repeat(&mut self, _at: i64, _duration: i64) -> Result<bool> {
        Ok(false)
    }
    /// As `Film::keyed`.
    fn keyed(&mut self) -> bool {
        false
    }
    fn sound(&mut self, samples: &[i16], at: i64) -> Result<()>;
    /// Completes the file.
    fn finish(self: Box<Self>) -> Result<()>;
}

/// How a video is encoded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rate {
    pub fps: u32,
    pub quality: VideoQuality,
}

impl From<u32> for Rate {
    fn from(fps: u32) -> Self {
        Self {
            fps,
            quality: VideoQuality::default(),
        }
    }
}

/// Which way a sound device goes. Speakers are recorded through loopback.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flow {
    Speakers,
    Microphone,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Device {
    pub id: String,
    pub name: String,
}

/// A program that runs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Program {
    pub process: u32,
    pub parent: u32,
    /// Such as `ms-teams.exe`.
    pub file: String,
}

/// A program that has opened the speakers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Session {
    pub process: u32,
    /// It plays something now.
    pub active: bool,
}

/// The sound of the system: what there is, and how to open it.
pub trait SoundSystem {
    fn default_device(&self, flow: Flow) -> Option<String>;
    /// The devices that are plugged in and turned on.
    fn devices(&self, flow: Flow) -> Result<Vec<Device>>;
    fn open_device(&self, flow: Flow, id: &str) -> Result<Box<dyn Sound>>;
    /// Only what this process and the processes it started play.
    fn open_program(&self, process: u32) -> Result<Box<dyn Sound>>;
    /// `None` when the system cannot tell. Then the programs are asked for again and again.
    fn watch(&self, _process: u32) -> Option<Box<dyn Watch>> {
        None
    }
    fn programs(&self) -> Result<Vec<Program>>;
    fn sessions(&self) -> Result<Vec<Session>>;
    /// Processes with a window that a user would name.
    fn windowed(&self) -> Result<Vec<u32>>;
    /// The name of the program for people, from its file.
    fn title(&self, process: u32) -> Option<String>;
}

/// The clock time of the first sample of a packet. Some devices give no time or a wrong one (process
/// loopback is one), and then it follows from the arrival and the packet before.
pub fn stamp(device: Option<i64>, now: i64, length: i64, last_end: Option<i64>) -> i64 {
    match device {
        Some(t) if t > now - 2 * SECOND && t < now + SECOND / 2 => t,
        _ => {
            let arrived = now - length;
            match last_end {
                Some(end) if (arrived - end).abs() < SECOND / 5 => end,
                _ => arrived,
            }
        }
    }
}

/// What a video file holds, as the system's own reader sees it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Probe {
    pub width: u32,
    pub height: u32,
    pub ms: u64,
    /// Time in milliseconds and the RGB colour at the centre of every picture.
    pub pictures: Vec<(u64, [u8; 3])>,
    /// Stereo sample pairs, and the loudest sample.
    pub sound_frames: u64,
    pub loudest: u16,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_or_wrong_time_of_a_device_follows_from_the_arrival() {
        let (now, length) = (100 * SECOND, SECOND / 100);
        assert_eq!(stamp(Some(now - length), now, length, None), now - length);
        assert_eq!(stamp(Some(0), now, length, None), now - length);
        assert_eq!(stamp(None, now, length, None), now - length);
        let end = now - length - SECOND / 100;
        assert_eq!(stamp(Some(0), now, length, Some(end)), end);
        assert_eq!(
            stamp(Some(0), now, length, Some(now - 3 * SECOND)),
            now - length
        );
    }
}
