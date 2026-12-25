//! A sound recording that was chosen in the strip: it cannot be edited, so a card offers to play it.
use crate::{
    history::{self, CardAction, HistoryPage},
    services::Services,
    theme::{
        controls::{self, announce, muted},
        widgets::{Action, Look},
    },
};
use eframe::egui::Context;
use spyglass_core::history::Entry;
use spyglass_ui_model::icons::Icon;
use std::sync::Arc;

pub struct Card {
    entry: Entry,
    said: Option<String>,
}

impl Card {
    pub fn new(entry: Entry) -> Self {
        Self { entry, said: None }
    }

    /// What the last action had to say.
    pub fn hear(&mut self, said: Option<String>) {
        self.said = said.or(self.said.take());
    }

    /// False when it was closed.
    pub fn show(
        &mut self,
        ctx: &Context,
        services: &Arc<Services>,
        history: &mut HistoryPage,
    ) -> bool {
        let name = history::name(&self.entry);
        let facts = history::facts(&self.entry, services);
        let said = self.said.clone();
        let (pressed, closed) = controls::dialog(ctx, "recording card", "Audio recording", |ui| {
            controls::text(ui, &name);
            muted(ui, &facts);
            if let Some(said) = &said {
                announce(&muted(ui, said));
            }
            ui.add_space(10.0);
            let mut pressed = None;
            let play = Action::new(Icon::Play, "Play").look(Look::Main);
            let play = play.show_wide(ui, 40.0);
            controls::start_here(&play);
            if play.clicked() {
                pressed = Some(Some(CardAction::Play));
            }
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                if Action::new(Icon::Folder, "Show in folder")
                    .show(ui)
                    .clicked()
                {
                    pressed = Some(Some(CardAction::ShowInFolder));
                }
                if Action::new(Icon::Copy, "Copy file").show(ui).clicked() {
                    pressed = Some(Some(CardAction::CopyFile));
                }
                if Action::new(Icon::Close, "Close").show(ui).clicked() {
                    pressed = Some(None);
                }
            });
            pressed
        });
        match pressed {
            Some(Some(action)) => history.card_action(ctx, services, &self.entry, action),
            Some(None) => {}
            None => return !closed,
        }
        let stays = matches!(pressed, Some(Some(_)));
        if !stays {
            controls::keep_focus_here(ctx);
        }
        stays
    }
}
