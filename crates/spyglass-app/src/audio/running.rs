//! What the audio window shows while a recording runs.
use super::picker::meter;
use crate::theme::{
    self, color,
    controls::{self, announce, muted},
    semibold,
    widgets::{callout, Action, Look},
};
use eframe::egui::{self, pos2, vec2, Rect, RichText, Sense, Ui};
use spyglass_core::{audio::AudioNow, recording::length_text};
use spyglass_ui_model::{
    commands::{self, key_text, CommandId},
    icons::Icon,
    studio::Status,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pressed {
    Run(CommandId),
    Keys,
}

pub fn state(audio: &AudioNow) -> &'static str {
    match audio {
        _ if audio.stopping => "Saving...",
        _ if !audio.started => "Starting...",
        _ if audio.paused => "Paused",
        _ => "Recording",
    }
}

pub fn show(ui: &mut Ui, status: &Status, audio: &AudioNow) -> Option<Pressed> {
    let p = theme::current(ui.ctx());
    let mut pressed = None;
    controls::card(ui, |ui| {
        ui.vertical_centered(|ui| {
            let ink = match audio.paused || !audio.started {
                true => p.muted,
                false => p.warn,
            };
            let text = RichText::new(state(audio))
                .font(semibold(15.0))
                .color(color(ink));
            announce(&ui.label(text));
            let time = RichText::new(length_text(audio.ms))
                .font(semibold(44.0))
                .color(color(p.text));
            ui.label(time);
        });
    });
    ui.add_space(6.0);
    for (at, source) in audio.sources.iter().enumerate() {
        let level = match audio.paused || audio.stopping {
            true => 0,
            false => audio.levels.get(at).copied().unwrap_or(0),
        };
        let width = ui.available_width();
        let (rect, _) = ui.allocate_exact_size(vec2(width, 24.0), Sense::hover());
        let name = Rect::from_min_max(rect.min, pos2(rect.right() - 170.0, rect.bottom()));
        let mut left = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(name)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        controls::one_line(&mut left, source.label(), false);
        let bar = Rect::from_center_size(
            pos2(rect.right() - 80.0, rect.center().y),
            vec2(160.0, 10.0),
        );
        let id = egui::Id::unique(("running level", ui.ctx().viewport_id(), at));
        meter(ui, id, bar, source.label(), level);
    }
    if let Some(notice) = &audio.notice {
        ui.add_space(6.0);
        callout(ui, Icon::Warning, "Something is missing", notice, |_| {});
    }
    ui.add_space(10.0);
    ui.add_enabled_ui(!audio.stopping, |ui| {
        let (id, label) = match audio.paused {
            true => (CommandId::ResumeAudio, "Resume"),
            false => (CommandId::PauseAudio, "Pause"),
        };
        let icon = commands::get(id).icon;
        if Action::new(icon, label).show_wide(ui, 34.0).clicked() {
            pressed = Some(Pressed::Run(id));
        }
        ui.add_space(4.0);
        let icon = commands::get(CommandId::StopAudio).icon;
        let stop = Action::new(icon, "Stop recording").look(Look::Main);
        if stop.show_wide(ui, 44.0).clicked() {
            pressed = Some(Pressed::Run(CommandId::StopAudio));
        }
    });
    ui.add_space(10.0);
    muted(ui, "You can close this window. The recording goes on.");
    let key = status
        .keys
        .iter()
        .find(|b| b.command == CommandId::ToggleAudio && b.problem.is_none());
    match key {
        Some(binding) => {
            let text = format!("{} stops it from any program.", key_text(&binding.keys));
            muted(ui, &text);
        }
        None => {
            ui.horizontal_wrapped(|ui| {
                muted(ui, "No key yet to start and stop it.");
                let set = Action::new(Icon::Keyboard, "Set a key");
                if set.show(ui).clicked() {
                    pressed = Some(Pressed::Keys);
                }
            });
        }
    }
    pressed
}
