//! Reading, playing and writing sound. A `SoundFile` reads anything that Windows can decode,
//! also the sound of a video, a stretch at a time, at the rate the caller asks for.
use spyglass_core::sound::{Edit, Original};
use std::{
    fs::File,
    io::{BufWriter, Seek, SeekFrom, Write},
    path::Path,
};

#[cfg(windows)]
pub use crate::windows::sound::{Player, SoundFile};
#[cfg(not(windows))]
pub use elsewhere::{Player, SoundFile};

/// The rate and channels of what `SoundWriter` takes and `Player` plays.
pub const RATE: u32 = 48_000;
pub const CHANNELS: u16 = 2;

/// What the player does now.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Playing {
    pub playing: bool,
    /// In the time of the edit.
    pub position_ms: u64,
    /// Why nothing can be heard: one sentence.
    pub problem: Option<String>,
}

/// What plays an edit. The studio's tests put a silent one in its place.
pub trait Speaker: Send {
    fn play(&mut self, edit: &Edit, from_ms: u64);
    /// Stops the sound and keeps the position.
    fn pause(&mut self);
    /// Stops the sound and goes back to where it was started.
    fn stop(&mut self);
    fn now(&self) -> Playing;
}

impl Original for SoundFile {
    fn seek(&mut self, ms: u64) -> Result<(), String> {
        SoundFile::seek(self, ms)
    }
    fn read(&mut self) -> Result<Option<Vec<f32>>, String> {
        SoundFile::read(self)
    }
}

/// Writes 48 kHz stereo to a WAV file, or else to M4A with AAC. Call `finish`, or the file is not
/// complete.
pub struct SoundWriter(Kind);

enum Kind {
    Wav(Wav),
    #[cfg(windows)]
    M4a(crate::windows::sound::M4a),
}

impl SoundWriter {
    pub fn create(path: &Path) -> Result<Self, String> {
        let wav = path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("wav"));
        if wav {
            return Ok(Self(Kind::Wav(Wav::create(path)?)));
        }
        #[cfg(windows)]
        return Ok(Self(Kind::M4a(crate::windows::sound::M4a::create(path)?)));
        #[cfg(not(windows))]
        Err("Only WAV files can be written on this system".into())
    }

    /// Samples that alternate between left and right.
    pub fn write(&mut self, samples: &[f32]) -> Result<(), String> {
        match &mut self.0 {
            Kind::Wav(wav) => wav.write(samples),
            #[cfg(windows)]
            Kind::M4a(m4a) => m4a.write(samples),
        }
    }

    pub fn finish(self) -> Result<(), String> {
        match self.0 {
            Kind::Wav(wav) => wav.finish(),
            #[cfg(windows)]
            Kind::M4a(m4a) => m4a.finish(),
        }
    }
}

fn not_written(error: std::io::Error) -> String {
    format!("The file could not be written: {error}")
}

struct Wav {
    file: BufWriter<File>,
    bytes: u64,
}

impl Wav {
    fn header(bytes: u32) -> [u8; 44] {
        let mut h = [0; 44];
        let mut at = 0;
        let mut put = |part: &[u8]| {
            h[at..at + part.len()].copy_from_slice(part);
            at += part.len();
        };
        let block = CHANNELS * 2;
        put(b"RIFF");
        put(&bytes.saturating_add(36).to_le_bytes());
        put(b"WAVEfmt ");
        put(&16u32.to_le_bytes());
        put(&1u16.to_le_bytes());
        put(&CHANNELS.to_le_bytes());
        put(&RATE.to_le_bytes());
        put(&(RATE * u32::from(block)).to_le_bytes());
        put(&block.to_le_bytes());
        put(&16u16.to_le_bytes());
        put(b"data");
        put(&bytes.to_le_bytes());
        h
    }

    fn create(path: &Path) -> Result<Self, String> {
        let mut file = BufWriter::new(File::create(path).map_err(not_written)?);
        file.write_all(&Self::header(0)).map_err(not_written)?;
        Ok(Self { file, bytes: 0 })
    }

    fn write(&mut self, samples: &[f32]) -> Result<(), String> {
        self.bytes += samples.len() as u64 * 2;
        if self.bytes > u64::from(u32::MAX - 44) {
            return Err("This is too long for a WAV file".into());
        }
        for sample in samples {
            let value = (sample.clamp(-1.0, 1.0) * 32767.0) as i16;
            self.file
                .write_all(&value.to_le_bytes())
                .map_err(not_written)?;
        }
        Ok(())
    }

    fn finish(mut self) -> Result<(), String> {
        let header = Self::header(self.bytes as u32);
        self.file.seek(SeekFrom::Start(0)).map_err(not_written)?;
        self.file.write_all(&header).map_err(not_written)?;
        self.file.flush().map_err(not_written)
    }
}

#[cfg(not(windows))]
mod elsewhere {
    use super::{Edit, Path, Playing, Speaker};

    const NOT_HERE: &str = "Sound files cannot be read on this system yet";

    pub struct SoundFile;

    impl SoundFile {
        pub fn open(_: &Path, _: u32, _: u16) -> Result<Self, String> {
            Err(NOT_HERE.into())
        }
        pub fn length_ms(&self) -> u64 {
            0
        }
        pub fn seek(&mut self, _: u64) -> Result<(), String> {
            Err(NOT_HERE.into())
        }
        pub fn read(&mut self) -> Result<Option<Vec<f32>>, String> {
            Err(NOT_HERE.into())
        }
    }

    pub struct Player;

    impl Player {
        pub fn new(_: &Path) -> Self {
            Self
        }
    }

    impl Speaker for Player {
        fn play(&mut self, _: &Edit, _: u64) {}
        fn pause(&mut self) {}
        fn stop(&mut self) {}
        fn now(&self) -> Playing {
            Playing {
                problem: Some(NOT_HERE.into()),
                ..Playing::default()
            }
        }
    }
}
