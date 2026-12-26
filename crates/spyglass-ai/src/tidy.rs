//! Removes from the history the captures whose files were deleted outside Spyglass. It takes only
//! what nothing else needs, and a run that was stopped goes on where it was.
use anyhow::Result;
use spyglass_core::{
    ai::{store::now_ms, ResultStore},
    history::History,
    paths::Paths,
    tidy::Tidy,
};
use spyglass_platform::work::{take_share, Share};
use std::fs::{self, File};

/// Entries between two notes of how far the run is.
const BATCH: u32 = 100;

pub fn run(paths: &Paths) -> Result<()> {
    take_share(Share::Quiet);
    fs::create_dir_all(paths.data())?;
    let lock = File::create(paths.data().join("tidy.lock"))?;
    if lock.try_lock().is_err() {
        return Ok(());
    }
    let file = paths.tidy_file();
    let mut state = Tidy::read(&file);
    if paths.history_file().exists() {
        let history = History::open(&paths.history_file())?;
        let results = ResultStore::new(paths.ai());
        history.take_in_results(&results)?;
        while let Some(after) = history.tidy_entries(state.after, BATCH, &results)? {
            state.after = after;
            state.write(&file)?;
        }
        history.tidy_results(&results)?;
    }
    let done = Tidy {
        done_ms: now_ms(),
        after: 0,
    };
    Ok(done.write(&file)?)
}
