//! The values that the rules of a folder asked for: a row with a name and a value for each, and a
//! small table for a table.
use super::Draft;
use crate::theme::{
    controls,
    widgets::{Action, Look},
};
use eframe::egui::{vec2, ScrollArea, Ui};
use serde_json::{Map, Number, Value};
use spyglass_core::ai::rules::{Field as Asked, FieldKind};
use spyglass_ui_model::icons::Icon;

/// How one value is typed.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Typed {
    /// The text, and whether it is a number.
    Line(String, bool),
    /// One on each line.
    Lines(String),
    YesNo(Option<bool>),
    /// Its columns. The cells are typed in the value itself.
    Table(Vec<String>),
}

fn text_of(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

fn columns_of(rows: &[Value], asked: Option<&Asked>) -> Vec<String> {
    let mut columns = asked.map_or_else(Vec::new, |a| a.columns.clone());
    for name in rows.iter().filter_map(Value::as_object).flat_map(Map::keys) {
        if !columns.contains(name) {
            columns.push(name.clone());
        }
    }
    columns
}

impl Typed {
    /// `asked` is the field in the rules, when they are known. An empty value does not say itself
    /// what belongs there.
    pub fn new(value: &Value, asked: Option<&Asked>) -> Self {
        let kind = asked.map(|a| a.kind);
        match value {
            Value::Bool(on) => Self::YesNo(Some(*on)),
            Value::Number(_) => Self::Line(text_of(value), true),
            Value::Null if kind == Some(FieldKind::YesNo) => Self::YesNo(None),
            Value::Null if kind == Some(FieldKind::List) => Self::Lines(String::new()),
            Value::Null if kind == Some(FieldKind::Table) => Self::Table(columns_of(&[], asked)),
            Value::Array(rows) => {
                let table = match rows.is_empty() {
                    true => kind == Some(FieldKind::Table),
                    false => rows.iter().all(Value::is_object),
                };
                if table {
                    return Self::Table(columns_of(rows, asked));
                }
                if rows.iter().any(|r| r.is_array() || r.is_object()) {
                    return Self::Line(text_of(value), false);
                }
                let lines: Vec<_> = rows.iter().map(text_of).collect();
                Self::Lines(lines.join("\n"))
            }
            _ => Self::Line(text_of(value), kind == Some(FieldKind::Number)),
        }
    }
}

/// What was typed on one line. A number may have a decimal comma.
fn value_of(text: &str, number: bool, before: &Value) -> Value {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Value::Null;
    }
    let plain = trimmed.replacen(',', ".", 1);
    if let Some(number) = number
        .then(|| serde_json::from_str::<Number>(&plain).ok())
        .flatten()
    {
        return Value::Number(number);
    }
    // Something in several layers, which only people who know JSON will change.
    if before.is_array() || before.is_object() {
        if let Ok(value) = serde_json::from_str(trimmed) {
            return value;
        }
    }
    Value::String(text.to_owned())
}

pub(super) fn show(ui: &mut Ui, draft: &mut Draft) -> bool {
    if draft.shown.fields.is_empty() {
        return false;
    }
    let mut changed = false;
    ui.add_space(8.0);
    controls::heading(ui, "Values");
    let all = draft.shown.fields.iter_mut().zip(&mut draft.fields);
    for (i, (field, typed)) in all.enumerate() {
        ui.push_id(("value", i), |ui| {
            changed |= row(ui, &field.name, &mut field.value, typed);
        });
    }
    changed
}

fn row(ui: &mut Ui, name: &str, value: &mut Value, typed: &mut Typed) -> bool {
    // A field of the rules can be called "Title" too.
    let spoken = format!("Value: {name}");
    match typed {
        Typed::Line(text, number) => beside(ui, name, |ui| {
            let width = ui.available_width();
            let changed = controls::field(ui, &spoken, text, "Not found", width).changed();
            if changed {
                *value = value_of(text, *number, value);
            }
            changed
        }),
        Typed::YesNo(on) => beside(ui, name, |ui| {
            let options = [(Some(true), "Yes"), (Some(false), "No"), (None, "Unknown")];
            let changed = controls::choices(ui, &spoken, on, &options);
            if changed {
                *value = on.map_or(Value::Null, Value::Bool);
            }
            changed
        }),
        Typed::Lines(text) => {
            controls::muted(ui, &format!("{name}, one on each line"));
            let rows = text.lines().count().clamp(2, 8);
            let changed = super::area(ui, &spoken, text, rows).changed();
            if changed {
                let lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
                *value = lines.map(|l| Value::String(l.into())).collect();
            }
            changed
        }
        Typed::Table(columns) => {
            controls::muted(ui, name);
            table(ui, &spoken, columns, value)
        }
    }
}

/// The name at the left and the value at the right, or below it when there is little room.
fn beside(ui: &mut Ui, name: &str, content: impl FnOnce(&mut Ui) -> bool) -> bool {
    let room = ui.available_width();
    if room < 240.0 {
        controls::muted(ui, name);
        return content(ui);
    }
    ui.horizontal_top(|ui| {
        let width = (room * 0.36).min(180.0);
        let down = eframe::egui::Layout::top_down(eframe::egui::Align::Min);
        ui.allocate_ui_with_layout(vec2(width, 28.0), down, |ui| {
            ui.set_width(width);
            // The name stands beside the middle of the field.
            ui.add_space(6.0);
            controls::muted(ui, name);
        });
        ui.vertical(content).inner
    })
    .inner
}

const REMOVE: f32 = 34.0;

fn table(ui: &mut Ui, spoken: &str, columns: &[String], value: &mut Value) -> bool {
    if columns.is_empty() {
        controls::muted(ui, "Not found");
        return false;
    }
    if !value.is_array() {
        *value = Value::Array(Vec::new());
    }
    let Value::Array(rows) = value else {
        return false;
    };
    let mut changed = false;
    let mut gone = None;
    let mut reached = None;
    let gap = ui.spacing().item_spacing.x;
    let count = columns.len() as f32;
    let width = ((ui.available_width() - REMOVE - gap * count) / count).max(84.0);
    // Many columns scroll sideways, so that every cell can be read.
    ScrollArea::horizontal().id_salt("table").show(ui, |ui| {
        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                for column in columns {
                    ui.allocate_ui(vec2(width, 18.0), |ui| {
                        ui.set_width(width);
                        controls::one_line(ui, column, false);
                    });
                }
            });
            for (i, row) in rows.iter_mut().enumerate() {
                let Value::Object(cells) = row else { continue };
                ui.horizontal(|ui| {
                    for column in columns {
                        let mut text = cells.get(column).map(text_of).unwrap_or_default();
                        let name = format!("{spoken}, row {}, {column}", i + 1);
                        let cell = controls::field(ui, &name, &mut text, "", width);
                        if cell.gained_focus() {
                            reached = Some(cell.rect);
                        }
                        if cell.changed() {
                            cells.insert(column.clone(), Value::String(text));
                            changed = true;
                        }
                    }
                    let name = format!("{spoken}, remove row {}", i + 1);
                    let remove = controls::chip(ui, "×", &name, false);
                    if remove.gained_focus() {
                        reached = Some(remove.rect);
                    }
                    if remove.on_hover_text("Remove this row").clicked() {
                        gone = Some(i);
                    }
                });
            }
        });
    });
    // The area that scrolls sideways keeps the wish to scroll down for itself.
    if let Some(cell) = reached {
        ui.scroll_to_rect(cell, None);
    }
    if let Some(i) = gone {
        rows.remove(i);
        changed = true;
    }
    let name = format!("{spoken}, add a row");
    let add = Action::new(Icon::Add, "Add a row")
        .name(&name)
        .look(Look::Quiet);
    if add.show(ui).clicked() {
        let empty = columns.iter().map(|c| (c.clone(), "".into()));
        rows.push(Value::Object(empty.collect()));
        changed = true;
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn asked(kind: FieldKind) -> Asked {
        Asked {
            kind,
            columns: vec!["what".into(), "count".into()],
            ..Asked::default()
        }
    }

    #[test]
    fn each_kind_of_value_gets_its_own_control() {
        let table = json!([{ "count": "2", "what": "rope", "more": "x" }]);
        assert_eq!(
            Typed::new(&table, Some(&asked(FieldKind::Table))),
            Typed::Table(vec!["what".into(), "count".into(), "more".into()])
        );
        // Also without the rules, and for a table that was not found.
        assert!(matches!(Typed::new(&table, None), Typed::Table(c) if c.len() == 3));
        for empty in [json!([]), Value::Null] {
            let typed = Typed::new(&empty, Some(&asked(FieldKind::Table)));
            assert!(matches!(typed, Typed::Table(c) if c.len() == 2));
        }
        assert_eq!(
            Typed::new(&json!(["a", "b"]), None),
            Typed::Lines("a\nb".into())
        );
        assert_eq!(Typed::new(&json!(true), None), Typed::YesNo(Some(true)));
        let empty = Typed::new(&Value::Null, Some(&asked(FieldKind::YesNo)));
        assert_eq!(empty, Typed::YesNo(None));
    }

    #[test]
    fn a_number_stays_a_number_and_a_code_stays_text() {
        assert_eq!(value_of("12,5", true, &Value::Null), json!(12.5));
        assert_eq!(value_of(" 7 ", true, &Value::Null), json!(7));
        assert_eq!(value_of("about 7", true, &json!(7)), json!("about 7"));
        assert_eq!(value_of("0012", false, &Value::Null), json!("0012"));
        assert_eq!(value_of("12", false, &json!("11")), json!("12"));
        assert_eq!(value_of("  ", false, &json!("11")), Value::Null);
    }
}
