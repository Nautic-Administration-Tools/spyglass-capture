//! The index of what was read, described and transcribed. The files of `ResultStore` are the truth.
use super::{History, HistoryError, Result};
use crate::ai::{Reading, ResultStore};
use rusqlite::{params, Connection, Row, Transaction, TransactionBehavior};

/// What the list shows of a result.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Read {
    /// For `ResultStore::get`.
    pub id: String,
    pub title: String,
    pub category: String,
    pub tags: Vec<String>,
    /// Somebody should look at it.
    pub check: bool,
}

/// Beside the columns of `captures`. A path has one result.
pub(super) const COLUMNS: &str = "r.id, r.title, r.category, r.check_it, \
    (SELECT group_concat(tag, char(10)) FROM tags WHERE result = r.id)";
pub(super) const JOIN: &str =
    " LEFT JOIN results r ON r.id = (SELECT id FROM results WHERE path = captures.path LIMIT 1)";

pub(super) fn of(row: &Row<'_>, first: usize) -> rusqlite::Result<Option<Read>> {
    let Some(id) = row.get(first)? else {
        return Ok(None);
    };
    let tags: Option<String> = row.get(first + 4)?;
    Ok(Some(Read {
        id,
        title: row.get(first + 1)?,
        category: row.get(first + 2)?,
        check: row.get(first + 3)?,
        tags: tags
            .iter()
            .flat_map(|t| t.lines())
            .map(String::from)
            .collect(),
    }))
}

impl History {
    /// Takes over what changed since the last time. Do it after `take_in`: a recording can have a
    /// new name before the history knows it. Returns how many results changed.
    pub fn take_in_results(&self, store: &ResultStore) -> Result<usize> {
        let news = store.news();
        for id in &news {
            store.seen(id);
            let done = match store.get(id) {
                Some(result) if !store.is_past(&result) => self.index(&result),
                _ => self.forget_result(id),
            };
            if let Err(error) = done {
                store.not_seen(id);
                return Err(error);
            }
        }
        Ok(news.len())
    }

    /// For a new history: reads all results again.
    pub fn index_all(&self, store: &ResultStore) -> Result<()> {
        let all = store.all();
        for result in all.iter().filter(|result| !store.is_past(result)) {
            // Nothing else says that there was a recording.
            if let Some(left) = &result.kept {
                self.insert(left, true)?;
            }
            self.index(result)?;
        }
        Ok(())
    }

    pub(super) fn index(&self, result: &Reading) -> Result<()> {
        let path = self.text_path(&result.original)?;
        let earlier = result
            .earlier_name
            .as_deref()
            .map(|p| self.text_path(p))
            .transpose()?;
        let shown = result.shown();
        let mut search = vec![shown.title.clone(), shown.category.clone()];
        search.extend([shown.application.clone(), shown.description.clone()]);
        search.extend(shown.tags.iter().cloned());
        search.extend(shown.fields.iter().map(|f| f.value.to_string()));
        search.push(shown.plain());
        let search = search.join("\n").to_lowercase();
        let write = |db: &Connection| {
            let known: Option<String> = match db.query_row(
                "SELECT path FROM results WHERE id = ?1",
                [&result.id],
                |row| row.get(0),
            ) {
                Err(rusqlite::Error::QueryReturnedNoRows) => None,
                other => Some(other?),
            };
            // The file has another name now, so its capture follows. The earlier name counts only the
            // first time: another capture can have that name later.
            for old in known.as_deref().or(earlier).into_iter() {
                if old != path {
                    let name = super::file_name(&result.original);
                    let old_name = super::file_name(old.as_ref());
                    db.execute(
                        "UPDATE captures SET path = ?2,
                         search = ?4 || substr(search, length(?3) + 1) WHERE path = ?1",
                        params![old, path, old_name, name],
                    )?;
                }
            }
            db.execute("DELETE FROM tags WHERE result = ?1", [&result.id])?;
            db.execute(
                "DELETE FROM results WHERE id = ?1 OR path = ?2",
                params![result.id, path],
            )?;
            db.execute(
                "INSERT INTO results (id, path, title, category, check_it, search)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    result.id,
                    path,
                    shown.title,
                    shown.category,
                    result.needs_check(),
                    search
                ],
            )?;
            for tag in &shown.tags {
                let sql = "INSERT OR IGNORE INTO tags (result, tag) VALUES (?1, ?2)";
                db.execute(sql, params![result.id, tag])?;
            }
            Ok(())
        };
        self.together(write)
    }

    fn forget_result(&self, id: &str) -> Result<()> {
        self.together(|db| {
            db.execute("DELETE FROM tags WHERE result = ?1", [id])?;
            db.execute("DELETE FROM results WHERE id = ?1", [id])
                .map(drop)
        })
    }

    /// Every tag with the number of its results, most used first.
    pub fn tags(&self) -> Result<Vec<(String, u64)>> {
        self.counted("SELECT tag, count(*) FROM tags GROUP BY tag ORDER BY 2 DESC, 1")
    }

    pub fn categories(&self) -> Result<Vec<(String, u64)>> {
        self.counted(
            "SELECT category, count(*) FROM results WHERE category <> ''
             GROUP BY category ORDER BY 2 DESC, 1",
        )
    }

    fn counted(&self, sql: &str) -> Result<Vec<(String, u64)>> {
        let read = || {
            let mut select = self.db.prepare(sql)?;
            let rows = select.query_map([], |row| {
                Ok((row.get(0)?, row.get::<_, i64>(1)?.max(0) as u64))
            })?;
            rows.collect::<rusqlite::Result<Vec<_>>>()
        };
        read().map_err(|e| self.error(&e))
    }

    fn together(&self, work: impl FnOnce(&Connection) -> rusqlite::Result<()>) -> Result<()> {
        let all = || {
            // It reads before it writes. When two do that at once, neither can go on, and SQLite
            // gives up without waiting. So the right to write comes first.
            let change = Transaction::new_unchecked(&self.db, TransactionBehavior::Immediate)?;
            work(&change)?;
            change.commit()
        };
        all().map_err(|e: rusqlite::Error| -> HistoryError { self.error(&e) })
    }
}
