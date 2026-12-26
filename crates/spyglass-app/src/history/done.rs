//! What the background actions of this window end with, and what the window then does.
use super::{bulk, delete::Deleting, librarian::Order, sound, HistoryPage};
use crate::work::Work;
use spyglass_core::{history::Entry, registry::Problem};
use std::path::PathBuf;

/// What a background action of this window ends with.
pub(super) enum Done {
    Said(&'static str),
    Found(i64, PathBuf),
    Recycled,
    /// Many were deleted. `kept` could not go to the recycle bin and are still there.
    Bulk {
        removed: usize,
        kept: usize,
    },
    /// The recycle bin does not take this file, for this reason.
    NoBin(Box<Entry>, String),
    /// The audio file is gone and the transcript stays.
    SoundGone {
        file: PathBuf,
        /// Not in the recycle bin.
        for_good: bool,
        /// What else went wrong.
        left: Option<Problem>,
    },
    /// The recycle bin does not take the audio file, for this reason.
    SoundNoBin(Box<Entry>, String),
    /// The audio files of many recordings. `without` have no transcript, `kept` could not go.
    Sounds {
        gone: usize,
        without: usize,
        kept: usize,
    },
    /// The earlier name is back.
    Renamed,
    Nothing,
}

impl HistoryPage {
    pub(super) fn hear_work(&mut self) {
        let recycled = self.recycling.iter_mut().map(Work::take);
        let results: Vec<_> = [self.work.take(), self.finding.take()]
            .into_iter()
            .chain(recycled)
            .flatten()
            .collect();
        self.recycling.retain(Work::is_running);
        for result in results {
            match result {
                Ok(Done::Said(text)) => self.notice.set(text),
                Ok(Done::Found(id, path)) => self.ask(Order::Found(id, path)),
                Ok(Done::Recycled) => {
                    self.reload();
                    self.notice.set("The capture is in the recycle bin.");
                }
                Ok(Done::Bulk { removed, kept }) => {
                    self.reload();
                    self.ask(Order::Results);
                    let done = format!("{removed} removed from the history.");
                    if kept == 0 {
                        self.notice.set(done);
                    } else {
                        self.trouble = Some(format!(
                            "{done} {kept} could not go to the recycle bin. They are still there."
                        ));
                    }
                }
                Ok(Done::NoBin(entry, why)) => {
                    self.deleting = Some(Deleting::for_good(*entry, why));
                }
                Ok(Done::SoundGone {
                    file,
                    for_good,
                    left,
                }) => {
                    self.reload();
                    self.ask(Order::Results);
                    self.strip.only_transcript(file);
                    match left {
                        Some(problem) => self.trouble = Some(problem.message),
                        None if for_good => {
                            let text = "The audio file is deleted. The transcript is still here.";
                            self.notice.set(text);
                        }
                        None => self.notice.set(
                            "The audio file is in the recycle bin. The transcript is still here.",
                        ),
                    }
                }
                Ok(Done::SoundNoBin(entry, why)) => {
                    self.sound = Some(sound::SoundQuestion::for_good(*entry, why));
                }
                Ok(Done::Sounds {
                    gone,
                    without,
                    kept,
                }) => {
                    self.reload();
                    self.ask(Order::Results);
                    let done = bulk::sounds_said(gone, without);
                    if kept == 0 {
                        self.notice.set(done);
                    } else {
                        self.trouble = Some(format!(
                            "{done} {kept} could not be deleted. Their audio files are still there."
                        ));
                    }
                }
                Ok(Done::Renamed) => self.after_renaming(),
                Ok(Done::Nothing) => {}
                Err(problem) => self.trouble = Some(problem.message),
            }
        }
    }
}
