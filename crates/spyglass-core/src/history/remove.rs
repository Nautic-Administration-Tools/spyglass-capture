//! Taking captures out of the history, together with what was read of their files.
use super::{CaptureFile, History, HistoryError, Kind, Result};
use crate::ai::ResultStore;
use std::{
    fs, io,
    path::{Path, PathBuf},
};

/// What is needed to delete a capture.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Old {
    pub id: i64,
    pub path: PathBuf,
    pub kind: Kind,
    /// Size of the file when it was added.
    pub bytes: u64,
}

/// Whether the file was deleted. A disk or share that is away now says nothing about it.
pub fn is_gone(path: &Path) -> bool {
    let not_found = matches!(fs::metadata(path), Err(e) if e.kind() == io::ErrorKind::NotFound);
    not_found && path.ancestors().last().is_some_and(Path::exists)
}

impl History {
    /// Removes these entries, and what was read of each file that no other entry has. With
    /// `CaptureFile::Delete` the files go too. An entry whose file cannot be deleted stays, and
    /// the others still go. Returns how many went.
    pub fn remove(&self, ids: &[i64], file: CaptureFile, results: &ResultStore) -> Result<usize> {
        let mut paths = Vec::new();
        let mut failed = None;
        for &id in ids {
            let Some(entry) = self.get(id)? else {
                continue;
            };
            match self.delete(id, file) {
                Ok(true) => paths.push(entry.path),
                Ok(false) => {}
                Err(error) => failed = Some(error),
            }
        }
        let removed = paths.len();
        self.forget_files(paths, results)?;
        failed.map_or(Ok(removed), Err)
    }

    /// Deletes what was read of these files, unless an entry still has the file.
    fn forget_files(&self, mut paths: Vec<PathBuf>, results: &ResultStore) -> Result<()> {
        paths.retain(|path| matches!(self.knows(path), Ok(false)));
        results.forget(&paths).map_err(|e| HistoryError::Failed {
            path: self.path.clone(),
            detail: format!("deleting what was read failed: {e}"),
        })?;
        self.take_in_results(results).map(drop)
    }

    /// Captures from before this time. Favourites are never among them.
    pub fn older_than(&self, time_ms: i64) -> Result<Vec<Old>> {
        self.list("time_ms < ?1 AND NOT pinned ORDER BY id", [time_ms])
    }

    pub(super) fn list(&self, filter: &str, values: impl rusqlite::Params) -> Result<Vec<Old>> {
        let sql = format!("SELECT id, path, kind, bytes FROM captures WHERE {filter}");
        let read = || {
            let mut select = self.db.prepare(&sql)?;
            let rows = select.query_map(values, |row| {
                Ok(Old {
                    id: row.get(0)?,
                    path: row.get::<_, String>(1)?.into(),
                    kind: Kind::from_str(&row.get::<_, String>(2)?),
                    bytes: row.get::<_, i64>(3)?.max(0) as u64,
                })
            })?;
            rows.collect::<rusqlite::Result<Vec<_>>>()
        };
        read().map_err(|e| self.error(&e))
    }

    /// Removes the entries after `after` whose file was deleted outside Spyglass, at most `limit`
    /// entries at a time. Favourites stay. Returns the last id that was looked at, or `None` when
    /// there was nothing left.
    pub fn tidy_entries(
        &self,
        after: i64,
        limit: u32,
        results: &ResultStore,
    ) -> Result<Option<i64>> {
        let some = self.list(
            "id > ?1 ORDER BY id LIMIT ?2",
            rusqlite::params![after, limit],
        )?;
        let mut gone = Vec::new();
        for old in &some {
            // A transcript that is left has no file, and nobody should miss it.
            let is_expected = old.kind == Kind::Transcript;
            if !is_expected && is_gone(&old.path) && !self.get(old.id)?.is_some_and(|e| e.pinned) {
                gone.push(old.id);
            }
        }
        self.remove(&gone, CaptureFile::Keep, results)?;
        Ok(some.last().map(|old| old.id))
    }

    /// Deletes what was read of files that were deleted and have no entry.
    pub fn tidy_results(&self, results: &ResultStore) -> Result<()> {
        let all = results.all().into_iter();
        let all = all.filter(|r| r.kept.is_none()).map(|r| r.original);
        self.forget_files(all.filter(|p| is_gone(p)).collect(), results)
    }
}
