//! A video or sound recording that was chosen in the strip. It takes the place of the canvas. Sound
//! is edited here; a video is played by the program of the system. Below either stands what was said.
//! When the sound was deleted, what was said is all that the page has.
mod controls_bar;
mod editor;
mod save;
#[cfg(test)]
mod tests;
mod wave;

use crate::{
    history::{self, HistoryPage, RecordingAction},
    page::Leave,
    services::Services,
    theme::{
        controls::{self, announce, muted},
        widgets::{Action, Look},
    },
    transcript::{Around, Transcript},
    work::Work,
};
use editor::Editor;
use eframe::egui::{vec2, Context, ScrollArea, Sense, Ui};
use spyglass_core::history::{Entry, Kind};
use spyglass_ui_model::icons::Icon;
use std::{path::PathBuf, sync::Arc};

pub struct Recording {
    pub entry: Entry,
    said: Option<String>,
    editor: Option<Editor>,
    transcript: Transcript,
    /// Gives the file its earlier name back, and ends with that.
    undoing: Work<PathBuf>,
}

/// A window lower than this scrolls as a whole, so that nothing is squeezed.
const TALL: f32 = 430.0;

impl Recording {
    pub fn new(entry: Entry) -> Self {
        let transcript = Transcript::new(&entry.path, entry.time_ms);
        Self {
            editor: (entry.kind == Kind::Audio).then(|| Editor::new(&entry)),
            transcript: match entry.kind {
                Kind::Transcript => transcript.without_sound(),
                _ => transcript,
            },
            entry,
            said: None,
            undoing: Work::default(),
        }
    }

    /// What the last action had to say.
    pub fn hear(&mut self, said: Option<String>) {
        self.said = said.or(self.said.take());
    }

    /// Ctrl+V is for the sound here, not for a new picture.
    pub fn takes_paste(&self) -> bool {
        self.editor.is_some()
    }

    /// Asks about edits that were not saved.
    pub fn may_leave(&mut self, ctx: &Context) -> Leave {
        self.transcript.flush();
        // The history must hear of the name.
        if self.undoing.is_running() {
            ctx.request_repaint_after_secs(0.03);
            return Leave::Wait;
        }
        match &mut self.editor {
            Some(editor) => editor.may_leave(ctx),
            None => Leave::Yes,
        }
    }

    /// The window stays after all.
    pub fn stays(&mut self) {
        if let Some(editor) = &mut self.editor {
            editor.stays();
        }
    }

    pub fn show(&mut self, ui: &mut Ui, services: &Arc<Services>, history: &mut HistoryPage) {
        self.hear_undo(history);
        self.hear_deleted();
        let pressed = match self.entry.kind {
            Kind::Audio => self.sound(ui, services),
            Kind::Transcript => {
                self.left(ui, services);
                None
            }
            _ => self.video(ui, services),
        };
        if let Some(action) = pressed {
            self.said = None;
            history.recording_action(ui.ctx(), services, &self.entry, action);
        }
        if let Some(new) = self.transcript.take_moved() {
            self.follow(new);
        }
        if let Some(over) = self.editor.as_mut().and_then(Editor::take_wanted) {
            // The transcript is cut along, so a correction that is still typed must be in it.
            self.transcript.flush();
            if let Some(editor) = &mut self.editor {
                editor.start_saving(ui.ctx(), services, over);
            }
        }
        // What was saved takes the place of this one, also when it is the same file.
        if let Some((saved, said)) = self.editor.as_mut().and_then(Editor::take_saved) {
            *self = Self::new(saved);
            self.said = Some(said);
        }
    }

    /// The file has another name. What is edited stays.
    fn follow(&mut self, new: PathBuf) {
        if let Some(editor) = &mut self.editor {
            editor.follow(&new);
        }
        self.entry.path = new;
    }

    fn hear_undo(&mut self, history: &mut HistoryPage) {
        match self.undoing.take() {
            Some(Ok(earlier)) => {
                self.transcript.follow(earlier.clone());
                self.follow(earlier);
                // Says that it is back, and takes the name into the history.
                history.after_renaming();
            }
            Some(Err(problem)) => self.said = Some(problem.message),
            None => {}
        }
    }

    /// Only for a name that Spyglass gave.
    fn undo_button(&mut self, ui: &mut Ui, services: &Arc<Services>) {
        let Some(id) = self.transcript.renamed().map(String::from) else {
            return;
        };
        let undo = Action::new(Icon::TryAgain, "Undo name").show(ui);
        let undo = undo.on_hover_text("Gives the file the name back that it had before.");
        if !undo.clicked() || self.undoing.is_running() {
            return;
        }
        self.said = None;
        // A file that is being played cannot get another name.
        self.follow(self.entry.path.clone());
        let services = services.clone();
        self.undoing
            .start(ui.ctx(), move |_| history::undo_name(&services, &id));
    }

    fn title_lines(&self, ui: &mut Ui, services: &Arc<Services>) {
        controls::heading(ui, &history::name(&self.entry));
        muted(ui, &history::facts(&self.entry, services));
        if let Some(said) = &self.said {
            announce(&muted(ui, said));
        }
    }

    fn file_buttons(ui: &mut Ui) -> Option<RecordingAction> {
        let mut pressed = None;
        if Action::new(Icon::Folder, "Show in folder")
            .show(ui)
            .clicked()
        {
            pressed = Some(RecordingAction::ShowInFolder);
        }
        if Action::new(Icon::Copy, "Copy file").show(ui).clicked() {
            pressed = Some(RecordingAction::CopyFile);
        }
        pressed
    }

    /// Only beside a finished transcript, which is what stays.
    fn delete_button(&mut self, ui: &mut Ui) -> Option<RecordingAction> {
        if !self.transcript.is_ready() {
            return None;
        }
        let delete = Action::new(Icon::Delete, "Delete audio file").show(ui);
        let delete =
            delete.on_hover_text("Keeps the transcript. The audio file goes to the recycle bin.");
        if !delete.clicked() {
            return None;
        }
        if self.editor.as_ref().is_some_and(Editor::is_changed) {
            self.said = Some("Save or undo your changes to the sound first.".into());
            return None;
        }
        // A correction that is still typed must be in what stays.
        self.transcript.flush();
        // A file that is being played cannot go to the recycle bin.
        self.follow(self.entry.path.clone());
        Some(RecordingAction::DeleteSound)
    }

    /// The history window can do this too, and the strip that tells of it can be hidden.
    fn hear_deleted(&mut self) {
        if self.entry.kind == Kind::Audio && self.transcript.lost_sound() {
            let mut entry = self.entry.clone();
            entry.kind = Kind::Transcript;
            let said = self.said.take();
            *self = Self::new(entry);
            self.said = said;
        }
    }

    /// The sound was deleted: the names and what was said.
    fn left(&mut self, ui: &mut Ui, services: &Arc<Services>) {
        let tall = ui.available_height() >= TALL;
        let whole = |ui: &mut Ui, this: &mut Self| {
            this.title_lines(ui, services);
            muted(
                ui,
                "The audio file was deleted. The transcript is what is left.",
            );
            ui.add_space(8.0);
            let mut below = |ui: &mut Ui| {
                this.transcript.show(ui, services, Around::default());
            };
            if tall {
                ScrollArea::vertical()
                    .id_salt("transcript")
                    .auto_shrink(false)
                    .show(ui, below);
            } else {
                below(ui);
            }
        };
        if tall {
            whole(ui, self);
        } else {
            ScrollArea::vertical()
                .auto_shrink(false)
                .show(ui, |ui| whole(ui, self));
        }
    }

    fn sound(&mut self, ui: &mut Ui, services: &Arc<Services>) -> Option<RecordingAction> {
        let mut pressed = None;
        let tall = ui.available_height() >= TALL;
        let mut whole = |ui: &mut Ui, this: &mut Self| {
            this.title_lines(ui, services);
            ui.horizontal_wrapped(|ui| {
                pressed = Self::file_buttons(ui);
                pressed = this.delete_button(ui).or(pressed);
                this.undo_button(ui, services);
            });
            ui.add_space(4.0);
            let Some(editor) = &mut this.editor else {
                return;
            };
            editor.show(ui, services);
            ui.add_space(8.0);
            let transcript = &mut this.transcript;
            let mut below = |ui: &mut Ui| {
                let around = Around {
                    edit: editor.edit(),
                    playing_ms: editor.playing_ms(),
                };
                transcript.show(ui, services, around)
            };
            let from = match tall {
                true => {
                    ScrollArea::vertical()
                        .id_salt("transcript")
                        .auto_shrink(false)
                        .show(ui, below)
                        .inner
                }
                false => below(ui),
            };
            if let Some(from) = from {
                editor.play_from(from);
            }
        };
        if tall {
            whole(ui, self);
        } else {
            ScrollArea::vertical()
                .auto_shrink(false)
                .show(ui, |ui| whole(ui, self));
        }
        pressed
    }

    fn video(&mut self, ui: &mut Ui, services: &Arc<Services>) -> Option<RecordingAction> {
        let mut pressed = None;
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            // In a low window the buttons matter more than the mark.
            let room = ui.available_height();
            ui.add_space((room / 12.0).min(40.0));
            ui.vertical_centered(|ui| {
                if room >= 420.0 {
                    let (area, _) = ui.allocate_exact_size(vec2(200.0, 112.0), Sense::hover());
                    history::paint_mark(ui, area, self.entry.kind);
                    ui.add_space(8.0);
                }
                self.title_lines(ui, services);
                ui.add_space(10.0);
                let play = Action::new(Icon::Play, "Play").look(Look::Main);
                if play.show(ui).clicked() {
                    pressed = Some(RecordingAction::Play);
                }
                ui.add_space(6.0);
                let width = |ui: &Ui| {
                    Action::new(Icon::Folder, "Show in folder").width(ui)
                        + ui.spacing().item_spacing.x
                        + Action::new(Icon::Copy, "Copy file").width(ui)
                };
                let undo = self.transcript.renamed().is_some();
                let more = Action::new(Icon::TryAgain, "Undo name").width(ui) + 6.0;
                let width = width(ui) + if undo { more } else { 0.0 };
                let width = width.min(ui.available_width());
                ui.allocate_ui(vec2(width, 28.0), |ui| {
                    ui.horizontal_wrapped(|ui| {
                        pressed = Self::file_buttons(ui).or(pressed);
                        self.undo_button(ui, services);
                    });
                });
            });
            // An animation has no sound.
            if self.entry.kind == Kind::Video {
                ui.add_space(14.0);
                ui.separator();
                self.transcript.show(ui, services, Around::default());
            }
        });
        pressed
    }
}
