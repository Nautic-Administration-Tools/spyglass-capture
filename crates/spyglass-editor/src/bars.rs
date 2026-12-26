//! The tool row, and the actions on a selected shape.
use crate::{
    editor::{Editor, EditorAction, HostButton},
    icons::Icon,
    tools::{Kind, Tool},
    widgets::{colors, tall_width, text_width, tint, Button, Look, ROW},
};
use egui::{vec2, Align, Label, Layout, Popup, Response, RichText, Sense, Stroke, Ui};
use spyglass_ui_model::icons::Icon as Shared;

pub(crate) const GAP: f32 = 2.0;
/// Between the main actions.
const ACTION_GAP: f32 = 6.0;

struct Main {
    action: EditorAction,
    button: Button<'static>,
}

impl Editor {
    /// Copy first.
    fn main_actions(&self) -> Vec<Main> {
        let main = |on: bool, action, icon, label, name, tip| {
            on.then(|| Main {
                action,
                button: Button::new(Icon::Shared(icon), label)
                    .look(Look::Outlined)
                    .name(name)
                    .tip(tip),
            })
        };
        let o = self.offers;
        let copy = Main {
            action: EditorAction::Copy,
            button: Button::new(Icon::Shared(Shared::Copy), "Copy")
                .look(Look::Main)
                .name("Copy the picture")
                .key("Ctrl+C")
                .tip("Then paste it in an email, chat or document."),
        };
        let mut save = main(
            o.save_as,
            EditorAction::SaveAs,
            Shared::SaveAs,
            "Save as",
            "Save as a new file",
            "Your capture itself stays unchanged.",
        );
        let over = main(
            o.overwrite,
            EditorAction::Overwrite,
            Shared::Save,
            "Overwrite",
            "Overwrite the capture",
            "Your changes become a fixed part of it. The version before goes to the recycle bin.",
        );
        if let Some(save) = &mut save {
            save.button.key = "Ctrl+S";
        }
        let share = main(
            o.share,
            EditorAction::Share,
            Shared::Share,
            "Share",
            "Share",
            "Asks before anything leaves this computer.",
        );
        let pin = main(
            o.pin,
            EditorAction::Pin,
            Shared::Pin,
            "Pin",
            "Pin on top",
            "Keeps the picture above other windows.",
        );
        // The order of the panel after a capture.
        let more = [save, over, share, pin].into_iter().flatten();
        std::iter::once(copy).chain(more).collect()
    }

    pub(crate) fn main_width(&self, ui: &Ui) -> f32 {
        let all = self.main_actions();
        all.iter()
            .map(|m| m.button.width(ui) + ACTION_GAP)
            .sum::<f32>()
    }

    /// Whether the main actions fit beside the tools. Otherwise they go to the bottom.
    pub(crate) fn is_wide(&self, ui: &Ui) -> bool {
        self.tools_width(ui, "More") + self.tall_main_width(ui) <= ui.available_width()
    }

    fn tall_main_width(&self, ui: &Ui) -> f32 {
        let all = self.main_actions();
        all.iter()
            .map(|m| tall_width(ui, m.button.label) + GAP)
            .sum::<f32>()
    }

    fn tools_width(&self, ui: &Ui, more: &str) -> f32 {
        let labels = Tool::MAIN.map(Tool::label);
        let lead = self.lead.iter().map(|b| b.label);
        let toggle = self.is_narrow(ui.ctx()).then_some("Properties");
        let labels = labels.into_iter().chain([more, "Undo", "Redo"]);
        let tools: f32 = labels
            .chain(lead)
            .chain(toggle)
            .map(|l| tall_width(ui, l) + GAP)
            .sum();
        // The lines between the groups, and the margins.
        tools + 9.0 * if self.lead.is_empty() { 1.0 } else { 2.0 } + 20.0
    }

    pub(crate) fn show_main(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing.x = ACTION_GAP;
        for main in self.main_actions() {
            if main.button.show(ui).clicked() {
                self.ask(main.action);
            }
        }
    }

    pub(crate) fn tool_row(&mut self, ui: &mut Ui, wide: bool, narrow: bool) {
        let wraps = self.tools_width(ui, "More") > ui.available_width();
        let long =
            self.tools_width(ui, "More shapes") + self.tall_main_width(ui) <= ui.available_width();
        let row = |ui: &mut Ui| {
            ui.spacing_mut().item_spacing = vec2(GAP, GAP);
            if !self.lead.is_empty() {
                if let Some(at) = host_buttons(ui, &self.lead) {
                    self.ask(EditorAction::Host(at));
                }
                tall_divider(ui);
            }
            for tool in Tool::MAIN {
                let key = tool.key().to_string();
                let button = Button::new(Icon::Tool(tool), tool.label())
                    .key(&key)
                    .tip(tool.hint())
                    .selected(self.tool() == tool);
                if button.show_tall(ui).clicked() {
                    self.session.set_tool(tool);
                    // Also when it was the tool already.
                    self.wants_properties |= tool != Tool::Select;
                }
            }
            self.more_shapes(ui, long);
            tall_divider(ui);
            for (icon, label, key, on) in [
                (Icon::Undo, "Undo", "Ctrl+Z", self.session.can_undo()),
                (Icon::Redo, "Redo", "Ctrl+Y", self.session.can_redo()),
            ] {
                let button = |ui: &mut Ui| Button::new(icon, label).key(key).show_tall(ui);
                make_room(ui, tall_width(ui, label));
                if ui.add_enabled_ui(on, button).inner.clicked() {
                    if icon == Icon::Undo {
                        self.session.undo();
                    } else {
                        self.session.redo();
                    }
                }
            }
            if narrow {
                let toggle = Button::new(Icon::Menu, "Properties")
                    .tip("Colour, thickness and effects.")
                    .selected(self.properties_open);
                if toggle.show_tall(ui).clicked() {
                    self.properties_open = !self.properties_open;
                    self.wants_properties |= self.properties_open;
                }
            }
            if wide {
                let room = ui.available_width() - self.tall_main_width(ui);
                ui.add_space(room.max(0.0));
                for main in self.main_actions() {
                    if main.button.show_tall(ui).clicked() {
                        self.ask(main.action);
                    }
                }
            }
        };
        match wraps {
            true => ui.horizontal_wrapped(row),
            false => ui.horizontal(row),
        };
    }

    fn more_shapes(&mut self, ui: &mut Ui, wide: bool) {
        let current = self.tool();
        let on = Tool::MORE.contains(&current);
        let icon = if on {
            Icon::Tool(current)
        } else {
            Icon::MoreShapes
        };
        let button = Button::new(icon, if wide { "More shapes" } else { "More" })
            .name("More shapes")
            .tip("Line and ellipse.")
            .selected(on)
            .show_tall(ui);
        Popup::menu(&button).gap(4.0).show(|ui| {
            ui.set_min_width(130.0);
            for tool in Tool::MORE {
                let key = tool.key().to_string();
                let item = Button::new(Icon::Tool(tool), tool.label())
                    .key(&key)
                    .tip(tool.hint())
                    .selected(tool == current);
                if item.show(ui).clicked() {
                    self.session.set_tool(tool);
                    ui.close();
                }
            }
        });
    }

    pub(crate) fn order_buttons(&self) -> Vec<(ShapeAction, Button<'static>, bool)> {
        use ShapeAction::*;
        let s = &self.session;
        let mut all = Vec::new();
        // A cover is always below the other shapes.
        if s.kind() != Some(Kind::Hide) {
            let front = Button::new(Icon::Front, "To front").key("Ctrl+]");
            let back = Button::new(Icon::Back, "To back").key("Ctrl+[");
            all.push((Front, front, s.can_order(true)));
            all.push((Back, back, s.can_order(false)));
        }
        let twice = Button::new(Icon::Duplicate, "Duplicate").key("Ctrl+D");
        all.push((Duplicate, twice, true));
        all.push((Delete, Button::new(Icon::Delete, "Delete").key("Del"), true));
        all
    }

    pub(crate) fn shape_menu(&mut self, ui: &mut Ui) {
        ui.set_min_width(150.0);
        let mut chosen = None;
        let mut items = Vec::new();
        if self.session.selected().is_some() {
            items = self.order_buttons();
        }
        if self.session.can_paste() {
            let paste = Button::new(Icon::Duplicate, "Paste shape").key("Ctrl+V");
            items.insert(0, (ShapeAction::Paste, paste, true));
        }
        for (action, button, on) in items {
            if ui.add_enabled_ui(on, |ui| button.show(ui)).inner.clicked() {
                chosen = Some(action);
            }
        }
        if let Some(action) = chosen {
            self.run(action);
            ui.close();
        }
    }

    pub(crate) fn run(&mut self, action: ShapeAction) {
        match action {
            ShapeAction::Front => self.session.order(true),
            ShapeAction::Back => self.session.order(false),
            ShapeAction::Duplicate => {
                self.session.duplicate();
            }
            ShapeAction::Delete => {
                self.session.delete();
            }
            ShapeAction::Paste => {
                self.session.paste();
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ShapeAction {
    Front,
    Back,
    Duplicate,
    Delete,
    Paste,
}

/// The buttons of a host, drawn like the tools. Gives the place of the one that was clicked.
pub fn host_row(ui: &mut Ui, buttons: &[HostButton]) -> Option<usize> {
    let row = ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(GAP, GAP);
        host_buttons(ui, buttons)
    });
    row.inner
}

fn host_buttons(ui: &mut Ui, buttons: &[HostButton]) -> Option<usize> {
    let mut clicked = None;
    for (at, host) in buttons.iter().enumerate() {
        let mut button = Button::new(Icon::Shared(host.icon), host.label).tip(host.tip);
        if host.selected {
            button = button.selected(true);
        }
        let show = |ui: &mut Ui| button.show_tall(ui);
        make_room(ui, tall_width(ui, host.label));
        if ui.add_enabled_ui(host.enabled, show).inner.clicked() {
            clicked = Some(at);
        }
    }
    clicked
}

pub(crate) fn done_button() -> Button<'static> {
    Button::new(Icon::Shared(Shared::Check), "Done")
        .look(Look::Outlined)
        .key("Esc")
        .tip("Keeps the text. A click beside it does the same.")
}

/// Goes to the next line of a row that wraps, when this does not fit. egui does that by itself only
/// for a control that is not in a `Ui` of its own, as one that can be disabled is.
fn make_room(ui: &mut Ui, width: f32) {
    if ui.layout().main_wrap && ui.available_size_before_wrap().x < width {
        ui.end_row();
    }
}

fn tall_divider(ui: &mut Ui) {
    // At the end of a line that wraps, the new line divides already.
    if ui.layout().main_wrap && ui.available_size_before_wrap().x < 80.0 {
        return ui.end_row();
    }
    let (rect, _) = ui.allocate_exact_size(vec2(9.0, 44.0), Sense::hover());
    let line = Stroke::new(1.0, tint(colors(ui).border));
    ui.painter()
        .vline(rect.center().x, rect.shrink(6.0).y_range(), line);
}

pub(crate) fn note(ui: &mut Ui, text: RichText, right: f32) -> Option<Response> {
    let width = ui.available_width() - right;
    if width < 24.0 {
        return None;
    }
    let whole = text.text().to_owned();
    let label = |ui: &mut Ui| {
        ui.set_max_width(width);
        ui.add(Label::new(text.size(13.0)).truncate().selectable(false))
    };
    let left = Layout::left_to_right(Align::Center);
    let response = ui
        .allocate_ui_with_layout(vec2(width, ROW), left, label)
        .inner;
    if text_width(ui, &whole, 13.0) > width {
        return Some(response.on_hover_text(whole));
    }
    Some(response)
}
