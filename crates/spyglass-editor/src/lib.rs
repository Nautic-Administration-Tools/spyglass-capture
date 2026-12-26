//! The annotation editor of Spyglass Capture.
//!
//! [`Editor`] draws itself in a `Ui` and returns [`EditorAction`]s. It touches no files, no
//! clipboard and no network: the studio does that.
//!
//! ```no_run
//! # use spyglass_core::{Bitmap, library::{Autosaver, Edit}};
//! # use spyglass_editor::{Editor, EditorAction, SaveState};
//! # fn host(ui: &mut egui::Ui, editor: &mut Editor, edit: &mut Edit, saver: &Autosaver) {
//! for action in editor.ui(ui) {
//!     match action {
//!         EditorAction::Autosave(document) => {
//!             edit.document = document;
//!             saver.changed(edit.clone());
//!         }
//!         // On a job: `spyglass_render::render(editor.original(), editor.document())`.
//!         EditorAction::Copy => {}
//!         _ => {}
//!     }
//! }
//! if let Some(problem) = saver.take_problem(&edit) {
//!     editor.set_save_state(SaveState::Failed(problem.message));
//! } else if saver.is_saved(&edit) {
//!     editor.set_save_state(SaveState::Saved);
//! }
//! # }
//! ```
//!
//! `session`, `history`, `tools` and `view` hold the logic and know nothing about egui.
mod bars;
mod canvas;
mod colours;
mod editor;
mod history;
mod icons;
mod panel;
mod picture;
mod session;
mod status;
mod text_box;
mod tools;
mod view;
mod widgets;

pub use bars::host_row;
pub use editor::{is_narrow, Editor, EditorAction, HostButton, Offers, SaveState};
pub use tools::Tool;
pub use widgets::edge;
