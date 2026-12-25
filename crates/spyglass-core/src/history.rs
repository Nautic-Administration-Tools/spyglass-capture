//! The list of captures, in a SQLite database. The files themselves stay where they are.
mod schema;

pub use crate::inbox::{Kind, NewEntry};
use crate::{files, registry::Problem};
use rusqlite::{params, params_from_iter, types::Value, Connection, ErrorCode, OpenFlags, Row};
use std::{
    fmt, fs, io,
    path::{Path, PathBuf},
    time::Duration,
};

/// Rows per page are limited, so a mistake cannot load the whole history.
pub const MAX_PAGE: u32 = 1_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub id: i64,
    pub path: PathBuf,
    pub time_ms: i64,
    pub kind: Kind,
    pub width: u32,
    pub height: u32,
    /// File size when it was added.
    pub bytes: u64,
    pub app: String,
    pub window_title: String,
    /// Text recognised in the image. `None` when it was not read yet.
    pub text: Option<String>,
    pub link: Option<String>,
    pub delete_link: Option<String>,
    pub pinned: bool,
}

impl Entry {
    /// Asks the disk, so call it only for visible entries.
    pub fn file_is_missing(&self) -> bool {
        !self.path.exists()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Query {
    /// Every word must occur in the title, app, recognised text or file name. Case is ignored.
    pub text: String,
    /// From this time on.
    pub from_ms: Option<i64>,
    /// Up to, but not including, this time.
    pub before_ms: Option<i64>,
    pub kind: Option<Kind>,
    pub pinned_only: bool,
}

/// Newest first.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EntryPage {
    pub entries: Vec<Entry>,
    /// Matches on all pages together.
    pub total: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CaptureFile {
    #[default]
    Keep,
    /// Only when the user asked for it.
    Delete,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HistoryError {
    /// The file cannot be used. It was not changed.
    Damaged {
        path: PathBuf,
        detail: String,
    },
    /// Written by a newer Spyglass. It was not changed.
    Newer {
        path: PathBuf,
        version: i64,
    },
    /// A capture file could not be deleted. Its entry is still in the history.
    FileNotDeleted {
        path: PathBuf,
        detail: String,
    },
    Failed {
        path: PathBuf,
        detail: String,
    },
}

impl HistoryError {
    fn from_sqlite(path: &Path, error: &rusqlite::Error) -> Self {
        let (path, detail) = (path.to_path_buf(), error.to_string());
        match error.sqlite_error_code() {
            Some(ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase) => {
                Self::Damaged { path, detail }
            }
            _ => Self::Failed { path, detail },
        }
    }
}

impl fmt::Display for HistoryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Damaged { path, .. } => write!(
                f,
                "The history {} is damaged or is not a Spyglass history. It was left unchanged, and your captures are safe. Start a new history to keep this one as a backup.",
                path.display()
            ),
            Self::Newer { path, .. } => write!(
                f,
                "The history {} was made by a newer version of Spyglass. It was left unchanged. Update Spyglass to use it.",
                path.display()
            ),
            Self::FileNotDeleted { path, .. } => write!(
                f,
                "The file {} could not be deleted. It is still in the history. Close programs that use it and try again.",
                path.display()
            ),
            Self::Failed { path, .. } => write!(
                f,
                "The history {} cannot be used now. Your captures are safe. Try again.",
                path.display()
            ),
        }
    }
}
impl std::error::Error for HistoryError {}

impl From<HistoryError> for Problem {
    fn from(error: HistoryError) -> Self {
        let detail = match &error {
            HistoryError::Newer { version, .. } => format!("history version {version}"),
            HistoryError::Damaged { detail, .. }
            | HistoryError::FileNotDeleted { detail, .. }
            | HistoryError::Failed { detail, .. } => detail.clone(),
        };
        Problem::new(error.to_string(), detail)
    }
}

type Result<T, E = HistoryError> = std::result::Result<T, E>;

/// Use it from a background thread: searches read the disk.
#[derive(Debug)]
pub struct History {
    db: Connection,
    path: PathBuf,
}

const COLUMNS: &str = "id, path, time_ms, kind, width, height, bytes, app, window_title, text, \
                       link, delete_link, pinned";

impl History {
    /// Creates the database when there is none. A file that cannot be used stays unchanged.
    pub fn open(path: &Path) -> Result<Self> {
        Self::open_with(path, schema::MIGRATIONS)
    }

    fn open_with(path: &Path, migrations: &[&str]) -> Result<Self> {
        let failed = |e: io::Error| HistoryError::Failed {
            path: path.to_path_buf(),
            detail: e.to_string(),
        };
        let is_new = match fs::metadata(path) {
            // SQLite would silently fill an empty file, but a history is never empty.
            Ok(data) if data.len() == 0 => {
                return Err(HistoryError::Damaged {
                    path: path.to_path_buf(),
                    detail: "the file is empty".into(),
                })
            }
            Ok(_) => false,
            Err(e) if e.kind() == io::ErrorKind::NotFound => true,
            Err(e) => return Err(failed(e)),
        };
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder).map_err(failed)?;
        }
        // No SQLITE_OPEN_URI: a folder name may contain `?` or `%`.
        let flags = OpenFlags::SQLITE_OPEN_READ_WRITE
            | OpenFlags::SQLITE_OPEN_CREATE
            | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        let fail = |e: rusqlite::Error| HistoryError::from_sqlite(path, &e);
        let mut db = Connection::open_with_flags(path, flags).map_err(fail)?;
        db.busy_timeout(Duration::from_secs(5)).map_err(fail)?;
        schema::prepare(&mut db, path, is_new, migrations)?;
        Ok(Self {
            db,
            path: path.to_path_buf(),
        })
    }

    /// Reads the whole database to look for damage. Can take a while.
    pub fn check(&self) -> Result<()> {
        let answer: String = self
            .db
            .query_row("PRAGMA quick_check(1)", [], |row| row.get(0))
            .map_err(|e| self.error(&e))?;
        if answer == "ok" {
            return Ok(());
        }
        Err(HistoryError::Damaged {
            path: self.path.clone(),
            detail: answer,
        })
    }

    /// Moves the captures left by the resident program into the history. Returns how many.
    /// A note is removed only after its entry is stored. A repeated note adds nothing.
    pub fn take_in(&self, inbox: &crate::inbox::Inbox) -> Result<usize> {
        let mut count = 0;
        for (note, entry) in inbox.waiting() {
            count += self.insert(&entry, true)?;
            let _ = fs::remove_file(note);
        }
        Ok(count)
    }

    /// Adds a capture and returns its id. A missing file is no error.
    pub fn add(&self, new: &NewEntry) -> Result<i64> {
        self.insert(new, false)?;
        Ok(self.db.last_insert_rowid())
    }

    /// One statement, so two threads or programs that read the same note add one entry.
    fn insert(&self, new: &NewEntry, only_unknown: bool) -> Result<usize> {
        let bytes = fs::metadata(&new.path).map_or(0, |m| m.len());
        self.db
            .execute(
                "INSERT INTO captures
                 (path, time_ms, kind, width, height, bytes, app, window_title, search)
                 SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9
                 WHERE NOT (?10 AND EXISTS
                     (SELECT 1 FROM captures WHERE path = ?1 AND time_ms = ?2))",
                params![
                    self.text_path(&new.path)?,
                    new.time_ms,
                    new.kind.as_str(),
                    new.width,
                    new.height,
                    i64::try_from(bytes).unwrap_or(i64::MAX),
                    new.app,
                    new.window_title,
                    search_text(&new.path, &new.app, &new.window_title, None),
                    only_unknown,
                ],
            )
            .map_err(|e| self.error(&e))
    }

    pub fn get(&self, id: i64) -> Result<Option<Entry>> {
        let sql = format!("SELECT {COLUMNS} FROM captures WHERE id = ?1");
        match self.db.query_row(&sql, [id], entry) {
            Ok(entry) => Ok(Some(entry)),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(e) => Err(self.error(&e)),
        }
    }

    /// Entries `offset..offset + limit` of the matches, newest first.
    pub fn page(&self, query: &Query, offset: u64, limit: u32) -> Result<EntryPage> {
        self.read_page(query, offset, limit)
            .map_err(|e| self.error(&e))
    }

    fn read_page(&self, query: &Query, offset: u64, limit: u32) -> rusqlite::Result<EntryPage> {
        let (filter, mut values) = filter(query);
        // One transaction, so the total and the entries agree.
        let read = self.db.unchecked_transaction()?;
        let total: i64 = read.query_row(
            &format!("SELECT count(*) FROM captures{filter}"),
            params_from_iter(&values),
            |row| row.get(0),
        )?;
        values.push(i64::from(limit.min(MAX_PAGE)).into());
        values.push(i64::try_from(offset).unwrap_or(i64::MAX).into());
        let mut select = read.prepare(&format!(
            "SELECT {COLUMNS} FROM captures{filter} ORDER BY time_ms DESC, id DESC LIMIT ? OFFSET ?"
        ))?;
        let entries = select
            .query_map(params_from_iter(&values), entry)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(EntryPage {
            entries,
            total: total.max(0) as u64,
        })
    }

    /// Returns false when the entry no longer exists. The same holds for the other setters.
    pub fn set_text(&self, id: i64, text: Option<&str>) -> Result<bool> {
        let Some(e) = self.get(id)? else {
            return Ok(false);
        };
        let search = search_text(&e.path, &e.app, &e.window_title, text);
        self.update("text = ?2, search = ?3", params![id, text, search])
    }

    pub fn set_shared(
        &self,
        id: i64,
        link: Option<&str>,
        delete_link: Option<&str>,
    ) -> Result<bool> {
        self.update(
            "link = ?2, delete_link = ?3",
            params![id, link, delete_link],
        )
    }

    pub fn set_pinned(&self, id: i64, pinned: bool) -> Result<bool> {
        self.update("pinned = ?2", params![id, pinned])
    }

    /// For a file that the user moved.
    pub fn set_path(&self, id: i64, path: &Path) -> Result<bool> {
        let Some(e) = self.get(id)? else {
            return Ok(false);
        };
        let search = search_text(path, &e.app, &e.window_title, e.text.as_deref());
        self.update(
            "path = ?2, search = ?3",
            params![id, self.text_path(path)?, search],
        )
    }

    /// Removes the entry. With `CaptureFile::Delete` the file goes first; when that fails, the
    /// entry stays. A file that is already gone is fine.
    pub fn delete(&self, id: i64, file: CaptureFile) -> Result<bool> {
        if file == CaptureFile::Delete {
            let Some(entry) = self.get(id)? else {
                return Ok(false);
            };
            match fs::remove_file(&entry.path) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => {
                    return Err(HistoryError::FileNotDeleted {
                        path: entry.path,
                        detail: e.to_string(),
                    })
                }
                _ => {}
            }
        }
        let deleted = self.db.execute("DELETE FROM captures WHERE id = ?1", [id]);
        deleted.map(|n| n > 0).map_err(|e| self.error(&e))
    }

    /// The next value of the `%i` file name token. It never goes back.
    pub fn next_counter(&self) -> Result<u64> {
        self.db
            .query_row(
                "UPDATE counter SET value = value + 1 RETURNING value",
                [],
                |row| row.get::<_, i64>(0),
            )
            .map(|n| n.max(0) as u64)
            .map_err(|e| self.error(&e))
    }

    fn update(&self, change: &str, values: impl rusqlite::Params) -> Result<bool> {
        self.db
            .execute(
                &format!("UPDATE captures SET {change} WHERE id = ?1"),
                values,
            )
            .map(|n| n > 0)
            .map_err(|e| self.error(&e))
    }

    fn error(&self, error: &rusqlite::Error) -> HistoryError {
        HistoryError::from_sqlite(&self.path, error)
    }

    fn text_path<'a>(&self, path: &'a Path) -> Result<&'a str> {
        // Storing an approximation would later point to another file.
        path.to_str().ok_or_else(|| HistoryError::Failed {
            path: self.path.clone(),
            detail: format!("the file name {} is not valid Unicode", path.display()),
        })
    }
}

/// Moves a damaged history to a backup beside it, after the user agreed to start a new one.
/// Close the `History` first. Returns the backup's path.
pub fn set_aside(path: &Path) -> Result<PathBuf> {
    let failed = |e: io::Error| HistoryError::Failed {
        path: path.to_path_buf(),
        detail: format!("moving it aside failed: {e}"),
    };
    let backup = files::set_aside(path).map_err(failed)?;
    // SQLite needs this file to undo a half-finished change, and it must not touch a new history.
    let journal = |path: &Path| {
        let mut name = path.as_os_str().to_owned();
        name.push("-journal");
        PathBuf::from(name)
    };
    match fs::rename(journal(path), journal(&backup)) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(failed(e)),
        _ => Ok(backup),
    }
}

/// SQLite ignores case only for A to Z, so a lower-case copy is stored for searching.
fn search_text(path: &Path, app: &str, title: &str, text: Option<&str>) -> String {
    let file = path.file_name().unwrap_or_default().to_string_lossy();
    [&file, app, title, text.unwrap_or_default()]
        .join("\n")
        .to_lowercase()
}

fn filter(query: &Query) -> (String, Vec<Value>) {
    let mut parts = Vec::new();
    let mut values: Vec<Value> = Vec::new();
    for word in query.text.to_lowercase().split_whitespace() {
        parts.push("instr(search, ?) > 0");
        values.push(word.to_owned().into());
    }
    if let Some(from) = query.from_ms {
        parts.push("time_ms >= ?");
        values.push(from.into());
    }
    if let Some(before) = query.before_ms {
        parts.push("time_ms < ?");
        values.push(before.into());
    }
    if let Some(kind) = query.kind {
        parts.push("kind = ?");
        values.push(kind.as_str().to_owned().into());
    }
    if query.pinned_only {
        parts.push("pinned <> 0");
    }
    let text = if parts.is_empty() {
        String::new()
    } else {
        format!(" WHERE {}", parts.join(" AND "))
    };
    (text, values)
}

fn entry(row: &Row<'_>) -> rusqlite::Result<Entry> {
    Ok(Entry {
        id: row.get(0)?,
        path: row.get::<_, String>(1)?.into(),
        time_ms: row.get(2)?,
        kind: Kind::from_str(&row.get::<_, String>(3)?),
        width: row.get(4)?,
        height: row.get(5)?,
        bytes: row.get::<_, i64>(6)?.max(0) as u64,
        app: row.get(7)?,
        window_title: row.get(8)?,
        text: row.get(9)?,
        link: row.get(10)?,
        delete_link: row.get(11)?,
        pinned: row.get(12)?,
    })
}

#[cfg(test)]
mod tests;
