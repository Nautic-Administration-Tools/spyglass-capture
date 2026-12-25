//! Draws the settings that plugins and effects declare. They never bring their own controls.
use crate::theme::{
    controls::{self, dropdown, field, hidden_field, switch},
    widgets::{show_focus, Action},
};
use eframe::egui::{self, vec2, Slider, Ui, WidgetInfo};
use spyglass_core::registry::{SettingKind, SettingSpec, Value, Values};
use spyglass_ui_model::icons::Icon;
use std::collections::{BTreeMap, BTreeSet};

/// The keys that belong to one plugin.
#[derive(Clone, Debug, Default)]
pub struct Keys {
    /// Stored already. Their values never come to the window.
    pub stored: BTreeSet<String>,
    typed: BTreeMap<String, String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Edited {
    Value,
    StoreKey { field: String, value: String },
    RemoveKey { field: String },
}

/// The label in a column of its own when there is room, and above the control when there is not.
pub fn row(ui: &mut Ui, label: &str, help: &str, control: impl FnOnce(&mut Ui)) {
    let width = ui.available_width();
    let texts = |ui: &mut Ui| {
        ui.spacing_mut().item_spacing.y = 1.0;
        controls::text(ui, label);
        if !help.is_empty() {
            controls::muted(ui, help);
        }
    };
    if width < 460.0 {
        ui.vertical(|ui| {
            texts(ui);
            control(ui);
        });
        return;
    }
    ui.horizontal_top(|ui| {
        let column = (width * 0.42).min(300.0);
        ui.allocate_ui_with_layout(
            vec2(column, 24.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.set_width(column);
                // The label stands beside the middle of the control.
                ui.add_space(5.0);
                texts(ui);
            },
        );
        ui.add_space(8.0);
        ui.vertical(control);
    });
}

pub fn show(
    ui: &mut Ui,
    specs: &[SettingSpec],
    values: &mut Values,
    keys: &mut Keys,
) -> Vec<Edited> {
    let mut edited = Vec::new();
    for spec in specs {
        ui.push_id(&spec.id, |ui| {
            row(ui, &spec.label, "", |ui| match &spec.kind {
                SettingKind::Secret => edited.extend(key(ui, spec, keys)),
                _ => {
                    if value(ui, spec, values) {
                        edited.push(Edited::Value);
                    }
                }
            });
        });
    }
    edited
}

fn value(ui: &mut Ui, spec: &SettingSpec, values: &mut Values) -> bool {
    let (name, id) = (spec.label.as_str(), &spec.id);
    let width = ui.available_width().min(300.0);
    let (new, changed) = match &spec.kind {
        SettingKind::Text { default } => {
            let mut text = match values.get(id) {
                Some(Value::Text(text)) => text.clone(),
                _ => default.clone(),
            };
            let changed = field(ui, name, &mut text, "", width).changed();
            (Value::Text(text), changed)
        }
        SettingKind::Toggle { default } => {
            let mut on = match values.get(id) {
                Some(Value::Toggle(on)) => *on,
                _ => *default,
            };
            let changed = switch(ui, &mut on, name).changed();
            (Value::Toggle(on), changed)
        }
        SettingKind::Choice { options, default } => {
            let mut choice = match values.get(id) {
                Some(Value::Text(text)) if options.contains(text) => text.clone(),
                _ => default.clone(),
            };
            let options: Vec<_> = options.iter().map(|o| (o.clone(), o.clone())).collect();
            let changed = dropdown(ui, name, width.min(200.0), &mut choice, &options);
            (Value::Text(choice), changed)
        }
        SettingKind::Slider { min, max, default } => {
            let mut number = match values.get(id) {
                Some(Value::Number(number)) if number.is_finite() => number.clamp(*min, *max),
                _ => *default,
            };
            let step = if max - min > 5.0 { 1.0 } else { 0.0 };
            let changed = slider(ui, name, &mut number, *min, *max, step);
            (Value::Number(number), changed)
        }
        SettingKind::Color { default } => {
            let mut colour = match values.get(id) {
                Some(Value::Color(colour)) => *colour,
                _ => *default,
            };
            let button = ui.color_edit_button_srgba_unmultiplied(&mut colour);
            let [r, g, b, _] = colour;
            let spoken = format!("{name}: #{r:02X}{g:02X}{b:02X}");
            button.widget_info(|| {
                WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), spoken.as_str())
            });
            show_focus(ui, &button, button.rect);
            (Value::Color(colour), button.changed())
        }
        SettingKind::Secret => return false,
    };
    if changed {
        values.insert(id.clone(), new);
    }
    changed
}

pub fn slider(ui: &mut Ui, name: &str, number: &mut f64, min: f64, max: f64, step: f64) -> bool {
    ui.spacing_mut().slider_width = (ui.available_width() - 70.0).clamp(80.0, 180.0);
    // The line itself must be visible, also when the knob is at the end.
    let line = crate::theme::color(crate::theme::edge(crate::theme::current(ui.ctx())));
    ui.visuals_mut().widgets.inactive.bg_fill = line;
    let slider = Slider::new(number, min..=max)
        .step_by(step)
        .max_decimals(if step >= 1.0 { 0 } else { 2 });
    let response = ui.add(slider);
    response.widget_info(|| WidgetInfo::slider(ui.is_enabled(), *number, name));
    show_focus(ui, &response, response.rect);
    response.changed()
}

fn key(ui: &mut Ui, spec: &SettingSpec, keys: &mut Keys) -> Option<Edited> {
    let mut edited = None;
    let id = &spec.id;
    let stored = keys.stored.contains(id);
    let typed = keys.typed.entry(id.clone()).or_default();
    let hint = if stored {
        "Saved. Type to replace it."
    } else {
        "Not filled in yet"
    };
    let width = ui.available_width().min(300.0);
    let line = hidden_field(ui, &spec.label, typed, hint, width);
    let enter = line.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
    if !typed.trim().is_empty() {
        let name = format!("Save {}", spec.label);
        let save = Action::new(Icon::Check, "Save").name(&name);
        if save.show(ui).clicked() || enter {
            edited = Some(Edited::StoreKey {
                field: id.clone(),
                value: typed.trim().to_owned(),
            });
            typed.clear();
        }
    } else if stored {
        let name = format!("Remove the saved {}", spec.label);
        let remove = Action::new(Icon::Delete, "Remove").name(&name);
        if remove.show(ui).clicked() {
            edited = Some(Edited::RemoveKey { field: id.clone() });
        }
    }
    edited
}
