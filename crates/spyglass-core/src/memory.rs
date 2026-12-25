//! What the resident remembers between runs without a database: the file counter and the last region.
use crate::{files, log, Rect};
use serde::{Deserialize, Serialize};
use std::{
    io,
    path::PathBuf,
    sync::{Mutex, MutexGuard},
};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Content {
    /// The last number given to a file. The first is 1.
    counter: u64,
    last_region: Option<Rect>,
}

/// One small JSON file, `Paths::memory_file`. Only the resident writes it.
#[derive(Debug)]
pub struct Memory {
    file: PathBuf,
    content: Mutex<Content>,
}

impl Memory {
    /// A damaged file is kept beside the new one. Losing it costs no capture: a file name that is
    /// taken gets an extra number.
    pub fn open(file: PathBuf) -> Self {
        let content = match files::read(&file) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|_| {
                let _ = files::set_aside(&file);
                Content::default()
            }),
            Err(_) => Content::default(),
        };
        Self {
            file,
            content: Mutex::new(content),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Content> {
        self.content.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn write(&self, content: &Content) -> io::Result<()> {
        files::write_atomic(&self.file, &serde_json::to_vec(content)?)
    }

    /// The number for the next file. It counts on even when the number cannot be written.
    pub fn next_number(&self) -> u64 {
        let mut content = self.lock();
        content.counter = content.counter.saturating_add(1);
        if let Err(e) = self.write(&content) {
            eprintln!("The file counter could not be saved: {e}");
            log::failed("Saving the file counter", e);
        }
        content.counter
    }

    pub fn last_region(&self) -> Option<Rect> {
        self.lock().last_region
    }

    pub fn set_last_region(&self, region: Rect) -> io::Result<()> {
        let mut content = self.lock();
        if content.last_region.replace(region) == Some(region) {
            return Ok(());
        }
        self.write(&content)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn numbers_and_the_region_survive_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("data").join("memory.json");
        let first = Memory::open(file.clone());
        assert_eq!((first.next_number(), first.last_region()), (1, None));
        let area = Rect::new(-300, 20, 640, 480);
        first.set_last_region(area).unwrap();
        let second = Memory::open(file.clone());
        assert_eq!(
            (second.next_number(), second.last_region()),
            (2, Some(area))
        );

        fs::write(&file, "{ broken").unwrap();
        assert_eq!(Memory::open(file).next_number(), 1);
        assert!(dir.path().join("data/memory.unreadable.json").exists());
    }

    #[test]
    fn captures_at_the_same_time_get_different_numbers() {
        let dir = tempfile::tempdir().unwrap();
        let memory = Memory::open(dir.path().join("memory.json"));
        let mut all: Vec<u64> = std::thread::scope(|s| {
            let work = || (0..5).map(|_| memory.next_number()).collect::<Vec<_>>();
            let threads: Vec<_> = (0..4).map(|_| s.spawn(work)).collect();
            threads
                .into_iter()
                .flat_map(|t| t.join().unwrap())
                .collect()
        });
        all.sort();
        assert_eq!(all, (1..=20).collect::<Vec<_>>());
    }
}
