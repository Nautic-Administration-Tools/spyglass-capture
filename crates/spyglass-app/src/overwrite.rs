//! What picture and sound editing share when they write over a file: nobody else may be reading it,
//! and the version before goes to the recycle bin.
use crate::{ai, recovery::is_same, services::Services};
use spyglass_core::{
    ai::{Job, State},
    history::History,
    log,
    registry::Problem,
};
use std::path::Path;

/// Refuses while the background work has a job for this file, which would end with what is no
/// longer in it.
pub fn is_free(services: &Services, file: &Path, states: &[State]) -> Result<(), Problem> {
    let queue = ai::queue(services);
    let mine = |job: Job| is_same(&job.work.file, file);
    match states.iter().any(|s| queue.list(*s).into_iter().any(mine)) {
        true => Err(Problem::new(
            "Spyglass is still reading this file. Wait until that is ready, or cancel it.",
            "a job for this file",
        )),
        false => Ok(()),
    }
}

/// Moves the version before away, and says where it is.
pub fn put_away(services: &Services, kept: &Path) -> String {
    match services.desktop.recycle(kept) {
        Ok(()) => "The version before is in the recycle bin.".into(),
        Err(e) => {
            log::failed("Moving the version before to the recycle bin", e);
            let name = ai::file_name(kept);
            format!("The version before is beside it, as “{name}”.")
        }
    }
}

/// The file is safe whatever happens here. Only the history would show its old size or text.
pub fn tell_history(services: &Services, file: &Path, size: Option<(u32, u32)>, forget_text: bool) {
    let told = History::open(&services.paths.history_file())
        .and_then(|history| history.overwritten(file, size, forget_text));
    if let Err(e) = told {
        log::failed("Telling the history of an overwritten file", e);
    }
}
