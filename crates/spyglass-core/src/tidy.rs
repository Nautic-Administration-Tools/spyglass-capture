//! When the history was last cleared of captures whose files were deleted outside Spyglass. The
//! tray program asks whether it is time, and `spyglass-ai tidy` does the work.
use crate::files;
use serde::{Deserialize, Serialize};
use std::{io, path::Path};

const EVERY_MS: i64 = 14 * 24 * 3_600_000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tidy {
    /// When a run last reached the end.
    pub done_ms: i64,
    /// The last entry that an unfinished run looked at.
    pub after: i64,
}

impl Tidy {
    /// A missing or damaged file only means that a run is due.
    pub fn read(file: &Path) -> Self {
        let bytes = files::read(file).ok();
        bytes
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    pub fn write(&self, file: &Path) -> io::Result<()> {
        files::write_atomic(file, &serde_json::to_vec(self)?)
    }

    /// An unfinished run stays due, because `done_ms` changes only at the end.
    pub fn is_due(&self, now_ms: i64) -> bool {
        // A clock that was set back must not stop the runs.
        now_ms - self.done_ms >= EVERY_MS || now_ms < self.done_ms
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_run_is_due_after_two_weeks() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("tidy.json");
        assert!(Tidy::read(&file).is_due(EVERY_MS));
        let done = Tidy {
            done_ms: EVERY_MS,
            after: 0,
        };
        done.write(&file).unwrap();
        assert_eq!(Tidy::read(&file), done);
        assert!(!done.is_due(2 * EVERY_MS - 1));
        assert!(done.is_due(2 * EVERY_MS) && done.is_due(0));
    }
}
