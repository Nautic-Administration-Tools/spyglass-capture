//! Notes about new captures. The small resident program writes them, and the studio moves them into
//! the history, so the resident does not need the database.
use crate::files;
use serde::{Deserialize, Serialize};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    #[default]
    Image,
    Video,
    /// GIF and similar.
    Animation,
    Audio,
    /// A PDF or another file from outside that was read. Spyglass cannot show it itself.
    Document,
    /// What is left of an audio recording after its file was deleted. The path is where that was.
    Transcript,
}

impl Kind {
    #[cfg(feature = "history")]
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Image => "image",
            Self::Video => "video",
            Self::Animation => "animation",
            Self::Audio => "audio",
            Self::Document => "document",
            Self::Transcript => "transcript",
        }
    }
    #[cfg(feature = "history")]
    pub(crate) fn from_str(text: &str) -> Self {
        match text {
            "video" => Self::Video,
            "animation" => Self::Animation,
            "audio" => Self::Audio,
            "document" => Self::Document,
            "transcript" => Self::Transcript,
            _ => Self::Image,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewEntry {
    pub path: PathBuf,
    /// Milliseconds since 1970, UTC.
    pub time_ms: i64,
    pub kind: Kind,
    pub width: u32,
    pub height: u32,
    pub app: String,
    pub window_title: String,
}

pub struct Inbox {
    folder: PathBuf,
}

impl Inbox {
    pub fn new(folder: impl Into<PathBuf>) -> Self {
        Self {
            folder: folder.into(),
        }
    }

    /// One file per capture, so both programs can work at the same time.
    pub fn leave(&self, entry: &NewEntry) -> io::Result<PathBuf> {
        files::write_new(
            &self.folder,
            &entry.time_ms.to_string(),
            "json",
            &serde_json::to_vec(entry)?,
        )
    }

    /// Oldest first. Notes that cannot be read stay where they are.
    pub fn waiting(&self) -> Vec<(PathBuf, NewEntry)> {
        let read = |path: &Path| serde_json::from_slice::<NewEntry>(&fs::read(path).ok()?).ok();
        let mut found: Vec<_> = fs::read_dir(&self.folder)
            .into_iter()
            .flatten()
            .flatten()
            .map(|item| item.path())
            .filter(|path| path.extension().is_some_and(|e| e == "json"))
            .filter_map(|path| read(&path).map(|entry| (path, entry)))
            .collect();
        found.sort_by_key(|(_, entry)| entry.time_ms);
        found
    }
}

#[cfg(all(test, feature = "history"))]
mod tests {
    use super::*;
    use crate::history::{History, Query};

    #[test]
    fn notes_reach_the_history_once_and_damaged_ones_stay() {
        let folder = tempfile::tempdir().unwrap();
        let inbox = Inbox::new(folder.path().join("inbox"));
        let history = History::open(&folder.path().join("history.db")).unwrap();
        assert_eq!(history.take_in(&inbox).unwrap(), 0);
        let entry = NewEntry {
            path: folder.path().join("a.png"),
            time_ms: 5,
            ..Default::default()
        };
        inbox.leave(&entry).unwrap();
        inbox.leave(&entry).unwrap();
        let damaged = folder.path().join("inbox").join("9.json");
        fs::write(&damaged, b"{").unwrap();
        assert_eq!(history.take_in(&inbox).unwrap(), 1);
        assert_eq!(history.take_in(&inbox).unwrap(), 0);
        assert!(damaged.exists());
        assert_eq!(history.page(&Query::default(), 0, 10).unwrap().total, 1);
    }
}
