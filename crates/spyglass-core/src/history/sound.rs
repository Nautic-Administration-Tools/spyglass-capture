//! Recordings of which only the transcript is left, because the user deleted the sound.
use super::{is_gone, History, HistoryError, Kind, NewEntry, Old, Result};
use crate::ai::{Reading, ResultStore};
use std::fs;

fn has_lines(result: &Reading) -> bool {
    !result.shown().segments.is_empty()
}

impl History {
    /// Audio recordings that have a transcript, so that the sound can go. Without the favourites.
    pub fn with_transcript(&self, results: &ResultStore) -> Result<Vec<Old>> {
        let mut all = self.list(
            "kind = 'audio' AND NOT pinned
             AND EXISTS (SELECT 1 FROM results WHERE path = captures.path) ORDER BY id",
            [],
        )?;
        all.retain(|old| results.of(&old.path).as_ref().is_some_and(has_lines));
        all.retain(|old| !is_gone(&old.path));
        Ok(all)
    }

    /// Marks this recording as only a transcript. Do it before the file goes, and `find_sound`
    /// when the file could not go. False when there is nothing that can stay: no recording, or no
    /// transcript of it.
    pub fn keep_transcript(&self, id: i64, results: &ResultStore) -> Result<bool> {
        let Some(entry) = self.get(id)?.filter(|e| e.kind == Kind::Audio) else {
            return Ok(false);
        };
        let Some(result) = results.of(&entry.path).filter(has_lines) else {
            return Ok(false);
        };
        let left = NewEntry {
            path: entry.path,
            time_ms: entry.time_ms,
            kind: Kind::Transcript,
            width: 0,
            height: 0,
            app: entry.app,
            window_title: entry.window_title,
        };
        self.note(&result, Some(left), results)?;
        self.set_kind(id, Kind::Transcript, 0)
    }

    /// Takes the mark away when the sound is there: it could not go, or the user brought it back.
    /// True when this is a recording again.
    pub fn find_sound(&self, id: i64, results: &ResultStore) -> Result<bool> {
        let Some(entry) = self.get(id)?.filter(|e| e.kind == Kind::Transcript) else {
            return Ok(false);
        };
        let Some(file) = fs::metadata(&entry.path).ok().filter(|m| m.is_file()) else {
            return Ok(false);
        };
        if let Some(result) = results.of(&entry.path) {
            self.note(&result, None, results)?;
        }
        self.set_kind(id, Kind::Audio, file.len())
    }

    fn note(&self, result: &Reading, left: Option<NewEntry>, results: &ResultStore) -> Result<()> {
        let done = results.change(&result.id, |r| r.kept = left);
        done.map(drop).map_err(|e| HistoryError::Failed {
            path: self.path.clone(),
            detail: format!("marking the transcript failed: {e}"),
        })
    }

    fn set_kind(&self, id: i64, kind: Kind, bytes: u64) -> Result<bool> {
        let bytes = i64::try_from(bytes).unwrap_or(i64::MAX);
        let values = rusqlite::params![id, kind.as_str(), bytes];
        self.update("kind = ?2, bytes = ?3", values)
    }
}
