//! Made-up sound sources, for tests and demo pictures. Nothing here opens a device.
use crate::audio::probe::{Heard, Listening, SoundProbe, Wake};
use anyhow::{bail, Result};
use spyglass_core::{
    audio::{AudioSource, FoundSource},
    recording::Report,
};
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex, PoisonError},
};

#[derive(Default)]
pub struct Room {
    /// The recorder program is not there.
    pub missing: bool,
    pub listening: usize,
    pub asked: Vec<Vec<AudioSource>>,
}

/// Shows the room of `made_up`, and a level for each source that is asked for.
#[derive(Default)]
pub struct FakeSounds(pub Arc<Mutex<Room>>);

impl FakeSounds {
    pub fn room(&self) -> std::sync::MutexGuard<'_, Room> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

pub fn made_up() -> Vec<FoundSource> {
    let microphone = |name: &str, active| FoundSource {
        source: AudioSource::Microphone {
            id: name.into(),
            name: name.into(),
        },
        active,
    };
    let speakers = |name: &str, active| FoundSource {
        source: AudioSource::Speakers {
            id: name.into(),
            name: name.into(),
        },
        active,
    };
    let app = |program: &str, name: &str, active| FoundSource {
        source: AudioSource::App {
            program: program.into(),
            name: name.into(),
        },
        active,
    };
    vec![
        microphone("Headset microphone", true),
        microphone("Webcam microphone", false),
        app("ms-teams.exe", "Teams", true),
        app("browser.exe", "Web browser", false),
        speakers("Desk speakers", true),
        speakers("Headset", false),
    ]
}

struct Fake {
    room: Arc<Mutex<Room>>,
    waiting: VecDeque<Heard>,
    wake: Wake,
}

impl SoundProbe for FakeSounds {
    fn start(&self, wake: Wake) -> Result<Box<dyn Listening>> {
        let mut room = self.room();
        if room.missing {
            bail!("no recorder");
        }
        room.listening += 1;
        Ok(Box::new(Fake {
            room: self.0.clone(),
            waiting: VecDeque::new(),
            wake,
        }))
    }
}

impl Listening for Fake {
    fn listen(&mut self, sources: &[AudioSource]) -> Result<()> {
        let mut room = self.room.lock().unwrap_or_else(PoisonError::into_inner);
        room.asked.push(sources.to_vec());
        let levels = (0..sources.len()).map(|i| [34, 12, 6, 55][i % 4]).collect();
        self.waiting
            .push_back(Heard::Report(Report::Sources { found: made_up() }));
        self.waiting
            .push_back(Heard::Report(Report::Levels { levels }));
        (self.wake)(true);
        Ok(())
    }

    fn next(&mut self) -> Option<Heard> {
        self.waiting.pop_front()
    }
}

impl Drop for Fake {
    fn drop(&mut self) {
        let mut room = self.room.lock().unwrap_or_else(PoisonError::into_inner);
        room.listening -= 1;
    }
}
