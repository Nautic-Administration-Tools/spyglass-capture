//! What every window of the studio has in common.
use crate::{picture::Finished, services::Services};
use eframe::egui::{Context, Ui, Vec2};
use spyglass_ui_model::studio::View;
use std::{path::PathBuf, sync::Arc};

/// What a window wants from the others.
#[derive(Clone)]
pub enum Wish {
    Open(View),
    /// The picture as it is in the editor now.
    Share(Finished),
    /// Open the capture that an effect just made, and say this about it.
    Made {
        file: PathBuf,
        welcome: String,
    },
    /// A button of the window itself in the tool row of the editor, by its place.
    Host(usize),
    /// The user pasted in the editor without a copied shape.
    PastePicture,
    /// The keys in the settings.
    Keys,
    /// This capture is now in an editor, so it needs no offer to continue.
    Opened(PathBuf),
    /// This window has nothing more to show.
    Close,
    /// Every window closes.
    Quit,
}

/// The answer of a window that the user wants to close.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Leave {
    Yes,
    /// Something is being saved. Ask again in the next pass.
    Wait,
    /// The window stays, because the user must know something first.
    No,
}

pub trait Page: Send {
    fn title(&self) -> String;
    fn size(&self) -> Vec2;
    /// True when this window already shows the view, so it only has to come to the front.
    fn shows(&self, view: &View) -> bool;
    /// Switches this window to the view, when it can do that without losing anything.
    fn take(&mut self, _view: &View) -> bool {
        false
    }
    /// Fills the window.
    fn show(&mut self, ui: &mut Ui, services: &Arc<Services>) -> Vec<Wish>;
    /// The user wants to close the window.
    fn may_close(&mut self, _ctx: &Context, _services: &Arc<Services>) -> Leave {
        Leave::Yes
    }
    /// The window is minimized or out of sight, so nothing needs to be measured for it.
    fn unseen(&mut self) {}
    /// Brings the keys into view, in the settings.
    fn show_keys(&mut self) {}
    /// The user wanted this window again after `may_close` answered `Wait`.
    fn stays(&mut self) {}
}

/// A short message at the bottom of a window, such as "Copied".
#[derive(Default)]
pub struct Notice(Option<(String, Option<f64>)>);

impl Notice {
    const SECONDS: f64 = 5.0;

    pub fn set(&mut self, text: impl Into<String>) {
        self.0 = Some((text.into(), None));
    }

    pub fn text(&mut self, ctx: &Context) -> Option<String> {
        let now = ctx.input(|i| i.time);
        let (text, since) = self.0.as_mut()?;
        let left = Self::SECONDS - (now - *since.get_or_insert(now));
        if left <= 0.0 {
            self.0 = None;
            return None;
        }
        ctx.request_repaint_after_secs(left as f32);
        Some(text.clone())
    }
}
