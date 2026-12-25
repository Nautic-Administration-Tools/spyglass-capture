//! Offers captures whose edits were still open when Spyglass stopped. Once, and never in the way.
use crate::{
    page::Wish,
    picture::stem,
    services::Services,
    theme::{
        self, color,
        widgets::{callout, Action, Look},
    },
};
use eframe::egui::{self, Panel, Ui};
use spyglass_core::{
    library::{Edit, OriginalState, Recovery},
    log,
};
use spyglass_ui_model::{icons::Icon, studio::View};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
};

/// More windows at once would not be calm.
const AT_ONCE: usize = 5;

#[derive(Default)]
pub struct Offer {
    edits: Vec<Edit>,
    /// Edits that cannot be read and that the user has not heard of.
    unreadable: Vec<PathBuf>,
    /// The folder with the edits cannot be read.
    failed: bool,
}

/// Names the unreadable edits that the user knows of. A message at every start would not help.
fn told_file(services: &Services) -> PathBuf {
    services.paths.data().join("unreadable-edits.txt")
}

fn name(file: &Path) -> String {
    let name = file.file_name().unwrap_or_default();
    name.to_string_lossy().into_owned()
}

impl Offer {
    /// Reads the disk. Call it before an editor opens. Edits without their original stay
    /// where they are: there is nothing to draw them on.
    pub fn find(services: &Services) -> Self {
        let mut failed = false;
        let mut found = services.library.unfinished().unwrap_or_else(|problem| {
            log::failed("Looking for unfinished edits", &problem.detail);
            failed = true;
            Recovery::default()
        });
        if !found.unreadable.is_empty() {
            let count = found.unreadable.len() as i64;
            log::note("Edits that cannot be read:", &[count]);
            let told = std::fs::read_to_string(told_file(services)).unwrap_or_default();
            let is_new = |file: &PathBuf| !told.lines().any(|line| line == name(file));
            found.unreadable.retain(is_new);
        }
        let is_there =
            |edit: &Edit| services.library.original_state(edit) == OriginalState::Present;
        Self {
            edits: found.edits.into_iter().filter(is_there).collect(),
            unreadable: found.unreadable,
            failed,
        }
    }

    /// The capture that is opened anyway needs no offer.
    pub fn without(mut self, view: &View) -> Self {
        if let View::Edit(file) = view {
            self.edits.retain(|edit| !is_same(edit.original(), file));
        }
        self
    }

    pub fn is_empty(&self) -> bool {
        self.edits.is_empty() && !self.has_trouble()
    }

    fn has_trouble(&self) -> bool {
        self.failed || !self.unreadable.is_empty()
    }

    /// Says calmly what is lost and what is not.
    fn trouble(&mut self, ui: &mut Ui, services: &Services) {
        let folder = services.paths.edits();
        let (title, body) = match self.unreadable.len() {
            0 => (
                "Your earlier edits cannot be read now".to_owned(),
                format!(
                    "Your captures are safe. Spyglass could not open {}. Check that you may open \
                     this folder, and start Spyglass again.",
                    folder.display()
                ),
            ),
            count => (
                match count {
                    1 => "The edits of one capture cannot be read".to_owned(),
                    n => format!("The edits of {n} captures cannot be read"),
                },
                format!(
                    "The captures themselves are safe. What you drew on them may be lost. \
                     Spyglass keeps the damaged files in {}.",
                    folder.display()
                ),
            ),
        };
        callout(ui, Icon::Warning, &title, &body, |ui| {
            if Action::new(Icon::Close, "Close").show(ui).clicked() {
                self.remember(services);
            }
        });
    }

    fn remember(&mut self, services: &Services) {
        self.failed = false;
        let mut told = std::fs::read_to_string(told_file(services)).unwrap_or_default();
        for file in self.unreadable.drain(..) {
            told.push_str(&name(&file));
            told.push('\n');
        }
        // At worst the user hears it once more.
        if let Err(e) = std::fs::write(told_file(services), told) {
            log::failed("Remembering a message", e);
        }
    }
}

#[derive(Default)]
struct Shown {
    offer: Offer,
    /// Captures that an editor opened. The offer holds their edits as they were at the start.
    opened: Vec<PathBuf>,
}

/// Shared by the windows; the first one that is drawn shows it.
#[derive(Default)]
pub struct Unfinished(Mutex<Shown>);

/// Also true when the same file is written in another way, such as with other capitals.
pub fn is_same(a: &Path, b: &Path) -> bool {
    a == b || matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b)
}

impl Unfinished {
    pub fn set(&self, mut offer: Offer) {
        let mut shown = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let is_open = |edit: &Edit| shown.opened.iter().any(|f| is_same(f, edit.original()));
        offer.edits.retain(|edit| !is_open(edit));
        shown.offer = offer;
    }

    /// An editor opens this capture. From now on only that editor may save its edits.
    pub fn opened(&self, file: &Path) {
        let mut shown = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let edits = &mut shown.offer.edits;
        edits.retain(|edit| !is_same(file, edit.original()));
        shown.opened.push(file.into());
    }

    /// A strip at the top of the window. Call it before the window draws itself.
    pub fn show(&self, ui: &mut Ui, services: &Arc<Services>) -> Vec<Wish> {
        let mut shown = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let offer = &mut shown.offer;
        if offer.is_empty() {
            return Vec::new();
        }
        let p = theme::current(ui.ctx());
        let mut wishes = Vec::new();
        let mut not_now = false;
        let frame = egui::Frame::new().fill(color(p.window)).inner_margin(8);
        Panel::top("unfinished edits").frame(frame).show(ui, |ui| {
            if offer.has_trouble() {
                offer.trouble(ui, services);
            }
            let count = offer.edits.len();
            if count == 0 {
                return;
            }
            let title = match count {
                1 => format!("You were editing “{}”", stem(offer.edits[0].original())),
                n => format!("You were editing {n} captures"),
            };
            let body = "Spyglass stopped before you closed it. Your edits are safe.";
            callout(ui, Icon::Edit, &title, body, |ui| {
                let open = Action::new(Icon::Edit, "Continue editing").look(Look::Main);
                if open.show(ui).clicked() {
                    // The others stay in the offer.
                    let edits = offer.edits.drain(..count.min(AT_ONCE));
                    wishes.extend(edits.map(|e| Wish::Open(View::Edit(e.original().into()))));
                }
                let later = Action::new(Icon::Close, "Not now").show(ui);
                let tip = "Your edits stay with the capture. Choose Edit to see them again.";
                if later.on_hover_text(tip).clicked() {
                    not_now = true;
                }
            });
        });
        if not_now {
            // Marked as finished, so that the next start does not ask again. An editor that opens
            // does the same when it closes.
            for edit in offer.edits.drain(..) {
                services.saver.finished(edit);
            }
        }
        wishes
    }
}
