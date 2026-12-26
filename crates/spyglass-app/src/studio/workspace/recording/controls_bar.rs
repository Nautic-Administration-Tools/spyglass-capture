//! The buttons, the two times of the selection, and the keys of the sound editor.
use super::{
    editor::{Asked, Editor},
    wave::{exact, parse},
};
use crate::theme::{
    controls::{self, announce, muted},
    widgets::{Action, Look},
};
use eframe::egui::{Color32, Context, Event, FontId, Key, Modifiers, Ui};
use spyglass_ui_model::icons::Icon;

/// Its button and its words are the same in the bar and in the question.
fn overwrite_button(ui: &mut Ui, enabled: bool) -> bool {
    let button = Action::new(Icon::Save, "Overwrite").name("Overwrite the recording");
    let shown = ui.add_enabled_ui(enabled, |ui| button.show(ui)).inner;
    let tip = "The version before goes to the recycle bin.";
    shown.on_hover_text(tip).clicked()
}

pub fn question(ui: &mut Ui, can_overwrite: bool) -> Option<Asked> {
    controls::text(
        ui,
        "Save your changes as a new recording, or overwrite this one. Then the version before goes \
         to the recycle bin.",
    );
    ui.add_space(8.0);
    let mut answer = None;
    ui.horizontal_wrapped(|ui| {
        let save = Action::new(Icon::SaveAs, "Save as a new recording").look(Look::Main);
        let save = save.show(ui);
        controls::start_here(&save);
        if save.clicked() {
            answer = Some(Asked::Saving);
        }
        if overwrite_button(ui, can_overwrite) {
            answer = Some(Asked::Overwriting);
        }
        if Action::new(Icon::Delete, "Discard changes")
            .show(ui)
            .clicked()
        {
            answer = Some(Asked::Discard);
        }
        if Action::new(Icon::Close, "Keep editing").show(ui).clicked() {
            answer = Some(Asked::Keep);
        }
    });
    answer
}

/// A button with words only, greyed out when it has nothing to do.
fn button(ui: &mut Ui, label: &str, key: Option<&str>, enabled: bool) -> bool {
    // A greyed out button sits in a part of its own, which does not go to the next line by itself.
    let font = FontId::proportional(13.0);
    let text = ui
        .painter()
        .layout_no_wrap(label.into(), font, Color32::WHITE);
    if ui.available_size_before_wrap().x < text.size().x + 20.0 {
        ui.end_row();
    }
    let response = ui.add_enabled_ui(enabled, |ui| {
        let name = match key {
            Some(key) => format!("{label} ({key})"),
            None => label.to_owned(),
        };
        controls::chip(ui, label, label, false).on_hover_text(name)
    });
    response.inner.clicked()
}

impl Editor {
    pub(super) fn toolbar(&mut self, ui: &mut Ui) {
        let ready = self.length() > 0 && !self.saving.is_running();
        let selected = ready && self.selection.is_some();
        ui.horizontal_wrapped(|ui| {
            let playing = self.is_playing();
            let (icon, label) = match playing {
                true => (Icon::PauseRecording, "Pause"),
                false => (Icon::Play, "Play"),
            };
            let play = Action::new(icon, label).look(Look::Main);
            let can_play = self.length() > 0;
            if ui
                .add_enabled_ui(can_play, |ui| play.show(ui))
                .inner
                .clicked()
            {
                self.play_or_pause();
            }
            muted(
                ui,
                &format!("{} / {}", exact(self.at()), exact(self.length())),
            );
            ui.add_space(6.0);
            if button(ui, "Delete", Some("Delete"), selected) {
                self.delete();
            }
            if button(ui, "Keep only this", None, selected) {
                self.keep();
            }
            let undo = ready && self.history.can_undo();
            if button(ui, "Undo", Some("Ctrl+Z"), undo) {
                self.undo();
            }
            let redo = ready && self.history.can_redo();
            if button(ui, "Redo", Some("Ctrl+Y"), redo) {
                self.redo();
            }
            if controls::chip(ui, "More", "More ways to edit", self.more).clicked() {
                self.more = !self.more;
            }
            ui.add_space(6.0);
            if button(ui, "Zoom out", Some("-"), ready && self.view.1 > 0.0) {
                self.zoom(2.0, self.at());
            }
            if button(ui, "Zoom in", Some("+"), ready) {
                self.zoom(0.5, self.at());
            }
        });
        if self.more {
            ui.horizontal_wrapped(|ui| {
                if button(ui, "Cut", Some("Ctrl+X"), selected) {
                    self.cut();
                }
                if button(ui, "Copy", Some("Ctrl+C"), selected) {
                    self.copy();
                }
                let paste = ready && !self.clipboard.is_empty();
                if button(ui, "Paste", Some("Ctrl+V"), paste) {
                    self.paste();
                }
                ui.add_space(6.0);
                if button(ui, "Silence", None, selected) {
                    self.on_selection(|e, a, b| e.silence(a, b));
                }
                if button(ui, "Louder", None, selected) {
                    self.on_selection(|e, a, b| e.gain(a, b, 1.4125));
                }
                if button(ui, "Softer", None, selected) {
                    self.on_selection(|e, a, b| e.gain(a, b, 0.7079));
                }
                if button(ui, "Fade in", None, selected) {
                    self.on_selection(|e, a, b| e.fade_in(a, b));
                }
                if button(ui, "Fade out", None, selected) {
                    self.on_selection(|e, a, b| e.fade_out(a, b));
                }
            });
        }
        if self.saving.is_running() {
            ui.horizontal(|ui| {
                announce(&muted(ui, "Saving the recording…"));
                controls::progress(ui, "Saving", self.saving.percent().max(1));
                if button(ui, "Cancel", None, true) {
                    self.saving.cancel();
                }
            });
        } else if self.is_changed() {
            ui.horizontal_wrapped(|ui| {
                let save = Action::new(Icon::SaveAs, "Save as a new recording").look(Look::Main);
                if save.show(ui).clicked() {
                    self.save(false);
                }
                if overwrite_button(ui, self.can_overwrite()) {
                    self.save(true);
                }
            });
        }
        if let Some(notice) = &self.notice {
            announce(&muted(ui, notice));
        }
    }

    /// The two times of the selection, to read and to type.
    pub(super) fn selection_line(&mut self, ui: &mut Ui) {
        if self.length() == 0 {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            let (from, to) = self.selection.unwrap_or((self.cursor, self.cursor));
            let mut done = false;
            let names = ["Selection from", "Selection to"];
            for (i, (name, value)) in names.iter().zip([from, to]).enumerate() {
                muted(ui, if i == 0 { "Selected from" } else { "to" });
                let id = ui.make_persistent_id(("time", i));
                if !ui.memory(|m| m.has_focus(id)) {
                    self.typed[i] = exact(value);
                }
                let field = eframe::egui::TextEdit::singleline(&mut self.typed[i])
                    .id(id)
                    .desired_width(62.0)
                    .margin(eframe::egui::Margin::symmetric(8, 5));
                let response = ui.add(field);
                let typed = self.typed[i].clone();
                response.widget_info(|| {
                    let mut info = eframe::egui::WidgetInfo::labeled(
                        eframe::egui::Role::TextInput,
                        true,
                        *name,
                    );
                    info.current_text_value = Some(typed.clone());
                    info
                });
                done |= response.lost_focus() && typed != exact(value);
            }
            if done {
                let from = parse(&self.typed[0]).unwrap_or(from);
                let to = parse(&self.typed[1]).unwrap_or(to);
                self.select(from, to);
                self.anchor = Some(from);
                self.cursor = from.min(self.length());
                self.reveal(self.cursor);
            }
            match self.selection {
                Some((a, b)) => muted(ui, &format!("{} long", exact(b - a))),
                None => muted(ui, "Drag over the waveform to select."),
            };
        });
    }

    /// Keys work when the waveform or nothing has the keyboard. Ctrl keys also work elsewhere,
    /// except while somebody types.
    pub(super) fn keys(&mut self, ctx: &Context) {
        if ctx.text_edit_focused() || ctx.memory(|m| m.top_modal_layer().is_some()) {
            return;
        }
        if self.length() == 0 || self.saving.is_running() {
            return;
        }
        let focused = ctx.memory(|m| m.focused());
        let ui_free = focused.is_none();
        let on_wave = focused.is_some_and(|id| self.wave_id == Some(id));
        self.edit_keys(ctx);
        if !(ui_free || on_wave) {
            return;
        }
        let press =
            |modifiers: Modifiers, key: Key| ctx.input_mut(|i| i.consume_key(modifiers, key));
        if press(Modifiers::NONE, Key::Space) {
            self.play_or_pause();
        }
        if press(Modifiers::NONE, Key::Delete) || press(Modifiers::NONE, Key::Backspace) {
            self.delete();
        }
        if press(Modifiers::NONE, Key::Plus) || press(Modifiers::NONE, Key::Equals) {
            self.zoom(0.5, self.at());
        }
        if press(Modifiers::NONE, Key::Minus) {
            self.zoom(2.0, self.at());
        }
        if press(Modifiers::NONE, Key::Escape) {
            self.clear_selection();
        }
        let length = self.length();
        let (_, long) = self.view;
        let shown = if long > 0.0 { long as u64 } else { length };
        let small = (shown / 100).max(10);
        for shift in [true, false] {
            let held = if shift {
                Modifiers::SHIFT
            } else {
                Modifiers::NONE
            };
            let to = if press(held, Key::ArrowLeft) {
                Some(self.cursor.saturating_sub(small))
            } else if press(held, Key::ArrowRight) {
                Some((self.cursor + small).min(length))
            } else if press(held, Key::Home) {
                Some(0)
            } else if press(held, Key::End) {
                Some(length)
            } else {
                None
            };
            let Some(to) = to else { continue };
            if shift {
                let from = self.anchor.unwrap_or(self.cursor);
                self.anchor = Some(from);
                self.select(from, to);
            } else {
                self.clear_selection();
            }
            let was_playing = self.is_playing();
            self.cursor = to;
            if was_playing && !shift {
                self.play_from(to);
            }
            self.reveal(to);
        }
    }

    fn edit_keys(&mut self, ctx: &Context) {
        let press =
            |modifiers: Modifiers, key: Key| ctx.input_mut(|i| i.consume_key(modifiers, key));
        let shift_command = Modifiers::COMMAND | Modifiers::SHIFT;
        if press(shift_command, Key::Z) || press(Modifiers::COMMAND, Key::Y) {
            self.redo();
        }
        if press(Modifiers::COMMAND, Key::Z) {
            self.undo();
        }
        // The system turns Ctrl+C, X and V into these events; the release of V comes as a key,
        // also when the clipboard of the system is empty.
        let (mut copy, mut cut, mut paste) = (false, false, false);
        ctx.input(|i| {
            for event in &i.events {
                match event {
                    Event::Copy => copy = true,
                    Event::Cut => cut = true,
                    Event::Key {
                        key,
                        pressed,
                        modifiers,
                        ..
                    } if modifiers.command => match (key, pressed) {
                        (Key::C, true) => copy = true,
                        (Key::X, true) => cut = true,
                        (Key::V, false) => paste = true,
                        _ => {}
                    },
                    _ => {}
                }
            }
        });
        if cut {
            self.cut();
        } else if copy {
            self.copy();
        }
        if paste {
            self.paste();
        }
    }
}
