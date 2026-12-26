//! The parts of the panel that can be typed in.
use super::{Draft, TextPanel};
use crate::{
    services::Services,
    theme::{color, controls, current},
};
use eframe::egui::{self, Popup, Ui, WidgetInfo};
use spyglass_core::ai::output::markdown;

/// Several lines with a spoken name.
pub(crate) fn area(ui: &mut Ui, name: &str, text: &mut String, rows: usize) -> egui::Response {
    let response = ui.add(
        egui::TextEdit::multiline(text)
            .desired_rows(rows)
            .desired_width(f32::INFINITY)
            .margin(egui::Margin::symmetric(8, 5)),
    );
    let typed = text.clone();
    response.widget_info(|| {
        let mut info = WidgetInfo::labeled(egui::Role::TextInput, ui.is_enabled(), name);
        info.current_text_value = Some(typed.clone());
        info
    });
    if response.gained_focus() {
        response.scroll_to_me(None);
    }
    response
}

fn label(ui: &mut Ui, text: &str) {
    ui.add_space(6.0);
    controls::muted(ui, text);
}

/// Title, category, application and description.
pub(super) fn facts(ui: &mut Ui, draft: &mut Draft, services: &Services) -> bool {
    let mut changed = false;
    let width = ui.available_width();
    label(ui, "Title");
    changed |= controls::field(ui, "Title", &mut draft.shown.title, "", width).changed();
    label(ui, "Category");
    ui.horizontal(|ui| {
        let room = (ui.available_width() - 90.0).max(60.0);
        let field = controls::field(ui, "Category", &mut draft.shown.category, "", room);
        changed |= field.changed();
        let choose = controls::chip(ui, "Choose", "Choose a category", false);
        Popup::menu(&choose).show(|ui| {
            ui.set_min_width(150.0);
            for category in services.settings.get().ai.categories {
                let on = category == draft.shown.category;
                if controls::chip(ui, &category, &category, on).clicked() {
                    draft.shown.category = category;
                    changed = true;
                    ui.close();
                }
            }
        });
    });
    label(ui, "Program");
    changed |= controls::field(ui, "Program", &mut draft.shown.application, "", width).changed();
    label(ui, "Description");
    changed |= area(ui, "Description", &mut draft.shown.description, 2).changed();
    changed
}

/// Chips to remove, a field to add, and suggestions from other captures.
pub(super) fn tags(ui: &mut Ui, panel: &mut TextPanel, known: &[String]) -> bool {
    let Some(draft) = &mut panel.draft else {
        return false;
    };
    let mut changed = false;
    label(ui, "Tags");
    let mut gone = None;
    ui.horizontal_wrapped(|ui| {
        for (i, tag) in draft.shown.tags.iter().enumerate() {
            let name = format!("Remove the tag {tag}");
            let chip = controls::chip(ui, &format!("{tag}  ×"), &name, false);
            if chip.on_hover_text("Remove this tag").clicked() {
                gone = Some(i);
            }
        }
    });
    if let Some(i) = gone {
        draft.shown.tags.remove(i);
        changed = true;
    }
    let width = ui.available_width();
    let field = controls::field(ui, "Add a tag", &mut panel.new_tag, "Add a tag", width);
    let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
    let mut add = enter.then(|| std::mem::take(&mut panel.new_tag));
    if enter {
        field.request_focus();
    }
    let typed = panel.new_tag.trim().to_lowercase();
    let suggested: Vec<_> = known
        .iter()
        .filter(|t| !draft.shown.tags.contains(t) && t.contains(&typed))
        .take(5)
        .collect();
    if !suggested.is_empty() {
        ui.horizontal_wrapped(|ui| {
            for tag in suggested {
                let name = format!("Add the tag {tag}");
                if controls::chip(ui, &format!("+ {tag}"), &name, false).clicked() {
                    add = Some(tag.clone());
                    panel.new_tag.clear();
                }
            }
        });
    }
    if let Some(tag) = add {
        draft.shown.tags.push(tag);
        draft.shown.tidy_tags();
        changed = true;
    }
    changed
}

/// The text of each page as Markdown.
pub(super) fn pages(ui: &mut Ui, draft: &mut Draft) -> bool {
    let mut changed = false;
    let many = draft.shown.pages.len() > 1;
    let p = current(ui.ctx());
    for (page, text) in draft.shown.pages.iter_mut().zip(&mut draft.texts) {
        let name = match many {
            true => format!("Text of page {}", page.number),
            false => "Text".into(),
        };
        label(ui, &name);
        if let Some(check) = page.check.as_ref().filter(|_| !draft.result.reviewed) {
            let text = egui::RichText::new(check).size(12.0).color(color(p.warn));
            ui.add(egui::Label::new(text).wrap());
        }
        let rows = text.lines().count().clamp(3, 14);
        if area(ui, &name, text, rows).changed() {
            page.blocks = markdown::read(text);
            changed = true;
        }
    }
    changed
}
