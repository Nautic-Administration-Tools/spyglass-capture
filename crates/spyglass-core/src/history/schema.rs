//! Database layout and its upgrades.
use super::HistoryError;
use rusqlite::{Connection, TransactionBehavior};
use std::path::Path;

/// "SPGC". Marks the file as ours, so another program's database is never changed.
const APPLICATION_ID: i64 = 0x5350_4743;

/// Step N brings version N to N + 1. Never edit a released step; add a new one.
pub(super) const MIGRATIONS: &[&str] = &[
    "
    CREATE TABLE captures (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        path TEXT NOT NULL,
        time_ms INTEGER NOT NULL,
        kind TEXT NOT NULL,
        width INTEGER NOT NULL,
        height INTEGER NOT NULL,
        bytes INTEGER NOT NULL,
        app TEXT NOT NULL,
        window_title TEXT NOT NULL,
        text TEXT,
        link TEXT,
        delete_link TEXT,
        pinned INTEGER NOT NULL DEFAULT 0,
        search TEXT NOT NULL
    );
    CREATE INDEX captures_by_time ON captures (time_ms DESC, id DESC);
    CREATE TABLE counter (value INTEGER NOT NULL);
    INSERT INTO counter VALUES (0);
",
    "
    CREATE TABLE results (
        id TEXT PRIMARY KEY,
        path TEXT NOT NULL,
        title TEXT NOT NULL,
        category TEXT NOT NULL,
        check_it INTEGER NOT NULL,
        search TEXT NOT NULL
    ) WITHOUT ROWID;
    CREATE INDEX results_by_path ON results (path);
    CREATE TABLE tags (
        result TEXT NOT NULL,
        tag TEXT NOT NULL,
        PRIMARY KEY (result, tag)
    ) WITHOUT ROWID;
    CREATE INDEX tags_by_name ON tags (tag);
",
];

/// Reads before it writes, so a damaged or foreign file stays as it is.
pub(super) fn prepare(
    db: &mut Connection,
    path: &Path,
    is_new: bool,
    migrations: &[&str],
) -> Result<(), HistoryError> {
    let damaged = |detail: String| HistoryError::Damaged {
        path: path.to_path_buf(),
        detail,
    };
    let number = |db: &Connection, name: &str| {
        db.pragma_query_value(None, name, |row| row.get::<_, i64>(0))
            .map_err(|e| HistoryError::from_sqlite(path, &e))
    };
    if !is_new && number(db, "application_id")? != APPLICATION_ID {
        return Err(damaged("this is not a Spyglass history".into()));
    }
    let newest = migrations.len() as i64;
    let version = number(db, "user_version")?;
    if version > newest {
        return Err(HistoryError::Newer {
            path: path.to_path_buf(),
            version,
        });
    }
    if version == newest {
        return Ok(());
    }
    let fail = |e: rusqlite::Error| HistoryError::from_sqlite(path, &e);
    let change = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(fail)?;
    // Read again: another copy of the program may have upgraded it in the meantime.
    let version = number(&change, "user_version")?;
    let done = usize::try_from(version).map_err(|_| damaged(format!("version {version}")))?;
    for step in migrations.iter().skip(done) {
        change.execute_batch(step).map_err(fail)?;
    }
    change
        .pragma_update(None, "application_id", APPLICATION_ID)
        .map_err(fail)?;
    change
        .pragma_update(None, "user_version", newest.max(version))
        .map_err(fail)?;
    change.commit().map_err(fail)
}
