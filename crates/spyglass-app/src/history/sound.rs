//! Deleting the audio file of a recording and keeping its transcript.
use super::{delete, details, Done, HistoryPage};
use crate::{
    ai,
    recovery::is_same,
    services::Services,
    theme::{
        controls,
        widgets::{Action, Look},
    },
    work::Work,
};
use eframe::egui::Context;
use spyglass_core::{
    ai::{State, Want},
    history::{is_gone, Entry, History},
    log,
    registry::Problem,
};
use spyglass_platform::RecycleError;
use spyglass_ui_model::icons::Icon;
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

#[derive(Clone)]
pub(super) struct SoundQuestion {
    entry: Entry,
    /// Why the recycle bin does not take the file. Then the user decides again.
    no_bin: Option<String>,
}

impl SoundQuestion {
    pub fn new(entry: Entry) -> Self {
        let no_bin = None;
        Self { entry, no_bin }
    }

    pub fn for_good(entry: Entry, why: String) -> Self {
        let no_bin = Some(why);
        Self { entry, no_bin }
    }
}

pub(super) enum Outcome {
    /// The audio file is gone and the transcript stays. With what else went wrong.
    Gone(Option<Problem>),
    NoTranscript,
    /// The recycle bin does not take the file, for this reason.
    NoBin(String),
}

/// Whether the file is still needed for a transcript.
fn is_busy(services: &Services, file: &Path) -> bool {
    let queue = ai::queue(services);
    [State::Waiting, State::Running].iter().any(|state| {
        queue
            .list(*state)
            .iter()
            .any(|job| job.work.want.contains(&Want::Transcript) && is_same(&job.work.file, file))
    })
}

/// Off the UI thread. An error means that the audio file is still there.
pub(super) fn delete_sound(
    services: &Services,
    id: i64,
    file: &Path,
    sources: Option<&Path>,
    for_good: bool,
) -> Result<Outcome, Problem> {
    if is_busy(services, file) {
        let text = "Spyglass is still transcribing this file. Wait until that is ready, or \
                    cancel it.";
        return Err(Problem::new(text, "a job for this file"));
    }
    let history = History::open(&services.paths.history_file())?;
    let results = ai::results(services);
    // Marked before the file goes: after a crash, the file is there and opening it repairs that.
    if !history.keep_transcript(id, &results)? {
        return Ok(Outcome::NoTranscript);
    }
    let gone = if is_gone(file) {
        Ok(())
    } else if for_good {
        std::fs::remove_file(file).map_err(|e| RecycleError::Failed(e.into()))
    } else {
        services.desktop.recycle(file)
    };
    if let Err(error) = gone {
        history.find_sound(id, &results)?;
        return match error {
            RecycleError::NotPossible(why) => Ok(Outcome::NoBin(why)),
            e => {
                log::failed("Deleting an audio file", &e);
                let text = format!("{e} The audio file is still in its place.");
                Err(Problem::new(text, "deleting the audio file"))
            }
        };
    }
    // Here and not in the window, which can be closed by now.
    services.captures_changed();
    let left = sources.and_then(|folder| match for_good {
        true => std::fs::remove_dir_all(folder).err().map(|e| {
            let text = format!(
                "The audio file is deleted, but not all separate files are. They are in {}.",
                folder.display()
            );
            Problem::new(text, e.to_string())
        }),
        false => delete::recycle_folder(services, folder).err(),
    });
    Ok(Outcome::Gone(left))
}

impl HistoryPage {
    pub(super) fn ask_sound(&mut self, ctx: &Context, services: &Arc<Services>) {
        let Some(SoundQuestion { entry, no_bin }) = self.sound.clone() else {
            return;
        };
        let sources = details::separate_files(&entry);
        let stays = "The transcript, the tags and the name stay.";
        let (title, mut text) = match &no_bin {
            None => (
                "Delete the audio file?",
                format!("The audio file goes to the recycle bin. {stays}"),
            ),
            Some(why) => (
                "Delete the audio file for good?",
                format!("{why} If you delete the audio file, you cannot get it back. {stays}"),
            ),
        };
        if sources.is_some() {
            text += match no_bin {
                None => " The separate files of each source go to the recycle bin too.",
                Some(_) => " The separate files of each source are deleted too.",
            };
        }
        let for_good = no_bin.is_some();
        // Another name for the second question, so that it takes the keyboard again.
        let id = match for_good {
            true => "delete sound for good",
            false => "delete sound",
        };
        let (choice, closed) = controls::dialog(ctx, id, title, |ui| {
            controls::text(ui, &details::name(&entry));
            ui.add_space(4.0);
            controls::muted(ui, &text);
            ui.add_space(8.0);
            let mut choice = None;
            ui.horizontal_wrapped(|ui| {
                let label = match for_good {
                    true => "Delete for good",
                    false => "Delete audio file",
                };
                let delete = Action::new(Icon::Delete, label).look(Look::Main).show(ui);
                if delete.clicked() {
                    choice = Some(true);
                }
                let cancel = Action::new(Icon::Close, "Cancel").show(ui);
                // Enter does nothing final when there is no recycle bin.
                controls::start_here(if for_good { &cancel } else { &delete });
                if cancel.clicked() {
                    choice = Some(false);
                }
            });
            choice
        });
        if choice.is_none() && !closed {
            return;
        }
        self.sound = None;
        controls::keep_focus_here(ctx);
        self.grid.focus_again();
        if choice == Some(true) {
            self.start_sound(ctx, services, entry, sources, for_good);
        }
    }

    fn start_sound(
        &mut self,
        ctx: &Context,
        services: &Arc<Services>,
        entry: Entry,
        sources: Option<PathBuf>,
        for_good: bool,
    ) {
        self.trouble = None;
        // An earlier question about this file must not make the editor let it go.
        self.strip.forget_question();
        let services = services.clone();
        let mut work = Work::default();
        work.start(ctx, move |_| {
            let outcome = delete_sound(
                &services,
                entry.id,
                &entry.path,
                sources.as_deref(),
                for_good,
            )?;
            match outcome {
                Outcome::Gone(left) => Ok(Done::SoundGone {
                    file: entry.path,
                    for_good,
                    left,
                }),
                Outcome::NoBin(why) => Ok(Done::SoundNoBin(Box::new(entry), why)),
                Outcome::NoTranscript => Err(Problem::new(
                    "There is no transcript to keep. The audio file stays.",
                    "no transcript",
                )),
            }
        });
        self.recycling.push(work);
    }
}
