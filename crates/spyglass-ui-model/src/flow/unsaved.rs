//! Captures that are on no disk yet. They stay in memory and get another chance, so a full disk or a
//! missing drive costs nothing as long as the program runs.
use super::{
    panel_state::{Content, PanelState, Step, STILL_SAVING},
    work::sentence,
    Effect, Flow,
};
use crate::hooks::Capture;
use spyglass_core::library::Saved;
use std::path::PathBuf;

#[derive(Debug)]
pub(super) struct Unsaved {
    pub capture: Capture,
    /// The user was told. Another attempt says nothing when it fails too.
    pub failed: bool,
    /// Another attempt is on its way. Two at once would give two files.
    pub trying: bool,
}

impl Flow {
    /// Captures that could not be saved and are only in memory now.
    pub fn has_unsaved(&self) -> bool {
        self.unsaved.iter().any(|u| u.failed)
    }

    /// Asks once when quitting would lose a capture, and gives another attempt to save it.
    pub fn may_quit(&mut self) -> Result<(), Vec<Effect>> {
        let others = self.unsaved.iter().filter(|u| u.failed).count().max(1) - 1;
        let last = self.unsaved.iter().rfind(|u| u.failed);
        let Some(capture) = last
            .map(|u| u.capture.clone())
            .filter(|_| !self.quit_warned)
        else {
            return Ok(());
        };
        self.quit_warned = true;
        let why = "it is only in memory".to_owned();
        let more = match others {
            0 => String::new(),
            1 => " There is one more after this one.".into(),
            n => format!(" There are {n} more after this one."),
        };
        self.show(PanelState {
            message: Some(Err(format!(
                "This capture is only in memory. Choose Save as to keep it, or quit again to \
                 leave without it.{more}"
            ))),
            ..PanelState::image(capture, Step::Failed(why), Step::Off)
        });
        Err(self.save_again())
    }

    pub(super) fn save_again(&mut self) -> Vec<Effect> {
        let waiting = self.unsaved.iter_mut().filter(|u| u.failed && !u.trying);
        waiting
            .map(|u| {
                u.trying = true;
                Effect::Save(u.capture.clone())
            })
            .collect()
    }

    /// Remembers a failed attempt. True when the user already knows.
    fn failed_before(&mut self, id: u64) -> bool {
        let unsaved = self.unsaved.iter_mut().find(|u| u.capture.id == id);
        // Without an entry the user saved it by hand in the meantime.
        let Some(unsaved) = unsaved else { return true };
        unsaved.trying = false;
        let known = std::mem::replace(&mut unsaved.failed, true);
        // An earlier warning was not about this one.
        self.quit_warned &= known;
        known
    }

    /// The next warning is about what is left.
    fn forget_unsaved(&mut self, id: u64) {
        let before = self.unsaved.len();
        self.unsaved.retain(|u| u.capture.id != id);
        self.quit_warned &= self.unsaved.len() == before;
    }

    pub(super) fn saved(&mut self, id: u64, result: Result<Saved, String>) {
        if result.is_ok() {
            self.forget_unsaved(id);
        } else if self.failed_before(id) {
            return;
        }
        if let Some(panel) = self.panel_for(id) {
            let outdated = match &panel.message {
                Some(Err(_)) => true,
                Some(Ok(text)) => text == STILL_SAVING,
                None => false,
            };
            if result.is_ok() && outdated {
                panel.message = None;
            }
            if let (Ok(saved), Content::Image(capture)) = (&result, &mut panel.content) {
                capture.file = Some(saved.path.clone());
                panel.rescued = saved.problem.as_ref().map(|p| p.message.clone());
            }
            panel.save = result.map(drop).into();
            if panel.save.failed().is_some() || panel.rescued.is_some() {
                self.show_panel();
            } else if !self.panel_visible {
                self.free_pixels();
            }
        } else if let Some(why) = match result {
            Ok(saved) => saved.problem.map(|p| sentence(p.message)),
            Err(why) => Some(why),
        } {
            // The panel already shows a newer capture, but a lost file must not go unnoticed.
            self.notice(
                "An earlier capture was not saved normally",
                format!("{why}."),
            );
        }
    }

    /// One dialog for each capture. A second one would write the same picture twice.
    pub(super) fn save_as(&mut self) -> Vec<Effect> {
        match self.current().cloned() {
            Some(capture) if !self.asking.contains(&capture.id) => {
                self.asking.push(capture.id);
                vec![Effect::SaveAs(capture)]
            }
            _ => Vec::new(),
        }
    }

    pub(super) fn saved_as(&mut self, id: u64, result: Result<Option<PathBuf>, String>) {
        self.asking.retain(|a| *a != id);
        if matches!(result, Ok(Some(_))) {
            self.forget_unsaved(id);
        }
        let Some(panel) = self.panel_for(id) else {
            // The panel already shows a newer capture.
            if let Err(why) = result {
                self.notice("An earlier capture was not saved", format!("{why}."));
            }
            return;
        };
        match result {
            Ok(None) => return,
            Ok(Some(path)) => {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                panel.message = Some(Ok(format!("Saved as {name}")));
                // The capture is safe now, whatever happened to the original.
                panel.save = Step::Done;
                panel.rescued = None;
                if let Content::Image(capture) = &mut panel.content {
                    capture.file.get_or_insert(path);
                }
            }
            Err(why) => {
                panel.message = Some(Err(format!(
                    "Not saved: {why}. The capture is still here. Choose Save as to try again."
                )));
            }
        }
        self.show_panel();
    }
}
