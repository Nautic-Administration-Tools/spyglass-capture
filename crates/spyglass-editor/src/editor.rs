//! The editor as a whole: what the host sees, the keyboard, and the order of drawing.
use crate::{
    canvas::Screen,
    picture::Picture,
    session::Session,
    text_box::TextBox,
    tools::Tool,
    view::View,
    widgets::{colors, tint},
};
use egui::{Context, Event, Id, Key, Modifiers, Popup, Ui};
use spyglass_core::{document::Document, Bitmap, Point};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

/// Below this width the properties open with a button.
const NARROW: f32 = 900.0;
/// Then there is no side bar, and a button opens the properties.
pub fn is_narrow(ctx: &Context) -> bool {
    ctx.content_rect().width() < NARROW
}

const PROPERTIES: f32 = 240.0;
/// How long "Copied" and similar messages stay.
const NOTICE: f64 = 4.0;

/// What the host must do. Render [`Editor::document`] on a job for the first five.
#[derive(Clone, Debug, PartialEq)]
pub enum EditorAction {
    /// Put the finished picture on the clipboard.
    Copy,
    SaveAs,
    /// Put the finished picture in the place of the capture.
    Overwrite,
    Share,
    /// Keep the finished picture on top of other windows.
    Pin,
    /// A button that the host put in the tool row, by its place.
    Host(usize),
    /// The user pasted and no shape was copied here. The host may open a copied picture.
    PasteImage,
    /// Open the effect with this id. It works on the finished picture.
    Effect(String),
    /// Something changed. Save this document.
    Autosave(Document),
    /// Close the window. Never ask: everything was handed over with `Autosave`.
    Close,
}

/// The actions that the host can carry out. Others have no button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Offers {
    pub save_as: bool,
    pub overwrite: bool,
    pub share: bool,
    pub pin: bool,
}

impl Default for Offers {
    fn default() -> Self {
        Self {
            save_as: true,
            overwrite: true,
            share: true,
            pin: true,
        }
    }
}

/// A button of the host, drawn like the tools. It comes before them in the tool row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HostButton {
    pub icon: spyglass_ui_model::icons::Icon,
    pub label: &'static str,
    pub tip: &'static str,
    pub selected: bool,
    pub enabled: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum SaveState {
    /// Nothing changed since the picture was opened.
    #[default]
    Unchanged,
    Saving,
    Saved,
    /// The sentence to show.
    Failed(String),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Grab {
    /// The session handles the drag.
    Session,
    Pan(egui::Pos2),
}

pub struct Editor {
    pub(crate) session: Session,
    pub(crate) picture: Picture,
    pub(crate) view: View,
    pub(crate) grab: Option<Grab>,
    pub(crate) text: Option<TextBox>,
    pub(crate) path: PathBuf,
    pub(crate) save: SaveState,
    pub(crate) offers: Offers,
    /// Id and label of each effect in the menu.
    pub(crate) effects: Vec<(String, String)>,
    /// With the time at which it was first shown.
    pub(crate) notice: Option<(String, Option<f64>)>,
    pub(crate) actions: Vec<EditorAction>,
    /// What is typed in the field for a colour code.
    pub(crate) code: String,
    canvas: Id,
    /// As it was drawn last.
    pub(crate) screen: Screen,
    pasted: bool,
    pub(crate) lead: Vec<HostButton>,
    /// The properties in a window that is too narrow to show them by itself.
    pub(crate) properties_open: bool,
    /// A panel of the host stands in the place of the properties.
    pub(crate) beside: bool,
    /// A panel of the host that shares its place with the properties, as a tab: which button of
    /// the host it is, and its name.
    pub(crate) tab: Option<(usize, &'static str)>,
    /// The tool and the shape at the end of the last pass.
    chosen: (Tool, Option<u64>),
    /// The user chose something that has properties, and the host did not hear of it yet.
    pub(crate) wants_properties: bool,
}

impl Editor {
    /// Opens at once. The picture itself is prepared on a job when it is first shown. `path`
    /// is only for display.
    pub fn open(original: Arc<Bitmap>, path: impl Into<PathBuf>, document: Document) -> Self {
        let path = path.into();
        let session = Session::new(document, original.width(), original.height());
        Self {
            chosen: (session.tool(), None),
            session,
            canvas: Id::unique(("spyglass editor canvas", &path)),
            picture: Picture::new(original),
            view: View::default(),
            grab: None,
            text: None,
            path,
            save: SaveState::default(),
            offers: Offers::default(),
            effects: Vec::new(),
            notice: None,
            actions: Vec::new(),
            code: String::new(),
            screen: Screen::default(),
            pasted: false,
            lead: Vec::new(),
            properties_open: false,
            beside: false,
            tab: None,
            wants_properties: false,
        }
    }

    pub fn original(&self) -> &Arc<Bitmap> {
        self.picture.original()
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn document(&self) -> &Document {
        self.session.document()
    }

    /// False while the picture is prepared.
    pub fn is_ready(&self) -> bool {
        self.picture.is_ready()
    }

    /// False while a sharper picture is prepared, just after a zoom.
    pub fn is_settled(&self) -> bool {
        self.picture.is_settled()
    }

    /// Where a position in the picture is on screen, in points. For guides and tests.
    pub fn position_on_screen(&self, at: Point) -> egui::Pos2 {
        self.screen.pos(at)
    }

    pub fn tool(&self) -> Tool {
        self.session.tool()
    }

    pub fn set_tool(&mut self, tool: Tool) {
        self.session.set_tool(tool);
    }

    pub fn set_offers(&mut self, offers: Offers) {
        self.offers = offers;
    }

    /// Id and label of the effects that the host can run. Without them there is no menu.
    pub fn set_effects(&mut self, effects: Vec<(String, String)>) {
        self.effects = effects;
    }

    /// The buttons of the host at the start of the tool row.
    pub fn set_lead(&mut self, lead: Vec<HostButton>) {
        self.lead = lead;
    }

    /// A panel of the host takes the place of the properties. They open again with their button.
    pub fn set_beside(&mut self, beside: bool) {
        if beside && !self.beside {
            self.properties_open = false;
            self.wants_properties = false;
        }
        self.beside = beside;
    }

    /// Shows a tab beside "Properties". A click on it is `EditorAction::Host` with this number.
    pub fn set_tab(&mut self, tab: Option<(usize, &'static str)>) {
        self.tab = tab;
    }

    /// True once after the user chose a drawing tool, a shape or the properties themselves, so
    /// that the host can give the place back.
    pub fn take_wants_properties(&mut self) -> bool {
        std::mem::take(&mut self.wants_properties)
    }

    /// Whether the properties have to be opened with a button.
    pub(crate) fn is_narrow(&self, ctx: &Context) -> bool {
        self.beside && self.tab.is_none() || is_narrow(ctx)
    }

    /// The host reports how saving goes.
    pub fn set_save_state(&mut self, state: SaveState) {
        // Without edits there is nothing to be proud of.
        if state != SaveState::Saved || self.save != SaveState::Unchanged {
            self.save = state;
        }
    }

    /// A short message, such as "Copied".
    pub fn notify(&mut self, text: impl Into<String>) {
        self.notice = Some((text.into(), None));
    }

    /// Call it when the window closes by itself. Ends a text or a drag that is in progress, and
    /// returns the document when it still must be saved.
    pub fn finish(&mut self) -> Option<Document> {
        self.session.finish_action();
        self.session.take_change()
    }

    /// Fills the `Ui`. Handle the actions in order. In a disabled `Ui` it takes no keys.
    pub fn ui(&mut self, ui: &mut Ui) -> Vec<EditorAction> {
        let ctx = ui.ctx().clone();
        // Ctrl with plus, minus and zero zoom the picture here, not the whole window.
        ctx.options_mut(|o| o.zoom_with_keyboard = false);
        // A question of the host in front of the editor has the keyboard.
        let in_front = ui.is_enabled();
        if in_front {
            self.keyboard(&ctx);
        }

        let p = colors(ui);
        let bar = |x, y| {
            egui::Frame::new()
                .fill(tint(p.window))
                .inner_margin(egui::Margin::symmetric(x, y))
        };
        let narrow = self.is_narrow(&ctx);
        let wide = self.is_wide(ui);
        egui::Panel::top("editor tools")
            .frame(bar(8, 4))
            .show(ui, |ui| self.tool_row(ui, wide, narrow));
        if !narrow && !self.beside || self.properties_open {
            let width = PROPERTIES.min(ui.available_width() / 2.0);
            egui::Panel::right("editor properties")
                .resizable(false)
                .exact_size(width)
                .frame(bar(8, 6))
                .show(ui, |ui| self.properties(ui));
        }
        egui::Panel::bottom("editor status")
            .frame(bar(8, 3))
            .show(ui, |ui| self.status_bar(ui, wide));
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(tint(p.base)))
            .show(ui, |ui| self.canvas(ui, self.canvas));

        if in_front {
            self.keep_focus(&ctx);
        }
        let now = (self.session.tool(), self.session.selected().map(|a| a.id));
        let before = std::mem::replace(&mut self.chosen, now);
        let tool = now.0 != before.0 && now.0 != Tool::Select;
        self.wants_properties |= tool || now.1.is_some() && now.1 != before.1;
        if let Some(document) = self.session.take_change() {
            self.save = SaveState::Saving;
            // Before Copy and the others, so the saved edits are never behind.
            self.actions.insert(0, EditorAction::Autosave(document));
            ctx.request_repaint();
        }
        if self.save == SaveState::Saving {
            // The host learns between frames that the file was written.
            ctx.request_repaint_after_secs(0.5);
        }
        std::mem::take(&mut self.actions)
    }

    /// For Copy, Save as, Overwrite, Share and Pin.
    pub(crate) fn ask(&mut self, action: EditorAction) {
        self.session.finish_action();
        self.actions.push(action);
    }

    /// Keys work on the picture unless the user moved to a button with Tab.
    fn keep_focus(&self, ctx: &Context) {
        let free = ctx.memory(|m| m.focused().is_none());
        if !free || Popup::is_any_open(ctx) || !self.picture.is_ready() {
            return;
        }
        let id = match &self.text {
            Some(text) => text.id,
            None => self.canvas,
        };
        ctx.memory_mut(|m| m.request_focus(id));
    }

    fn keyboard(&mut self, ctx: &Context) {
        if Popup::is_any_open(ctx) || !self.picture.is_ready() {
            return;
        }
        let ctrl = Modifiers::COMMAND;
        let pressed = |m: Modifiers, key: Key| ctx.input_mut(|i| i.consume_key(m, key));
        if self.session.typing().is_some() {
            if pressed(ctrl, Key::Enter) || ctx.input(|i| i.key_pressed(Key::Escape)) {
                self.session.finish_text();
            }
            return;
        }
        if ctx.text_edit_focused() {
            return;
        }
        if pressed(Modifiers::NONE, Key::Escape) {
            self.session.escape();
            self.grab = None;
        }
        // The longer shortcut first: the shorter one also accepts it.
        if pressed(ctrl | Modifiers::SHIFT, Key::Z) || pressed(ctrl, Key::Y) {
            self.session.redo();
        } else if pressed(ctrl, Key::Z) {
            self.session.undo();
        }
        if pressed(Modifiers::NONE, Key::Delete) || pressed(Modifiers::NONE, Key::Backspace) {
            self.session.delete();
        }
        if pressed(ctrl, Key::D) {
            self.session.duplicate();
        }
        if pressed(ctrl, Key::CloseBracket) {
            self.session.order(true);
        }
        if pressed(ctrl, Key::OpenBracket) {
            self.session.order(false);
        }
        if pressed(ctrl, Key::S) && self.offers.save_as {
            self.ask(EditorAction::SaveAs);
        }
        if pressed(ctrl, Key::W) {
            self.ask(EditorAction::Close);
        }
        if pressed(ctrl, Key::Num0) {
            self.view.zoom_to_fit();
        }
        if pressed(ctrl, Key::Num1) {
            self.view.zoom_to(1.0, None);
        }
        if pressed(ctrl, Key::Plus) || pressed(ctrl, Key::Equals) {
            self.view.step(true);
        }
        if pressed(ctrl, Key::Minus) {
            self.view.step(false);
        }
        if pressed(Modifiers::NONE, Key::PageDown) {
            self.session.select_next(true);
        }
        if pressed(Modifiers::NONE, Key::PageUp) {
            self.session.select_next(false);
        }
        for event in ctx.input(|i| i.events.clone()) {
            self.other_key(ctx, &event);
        }
    }

    fn other_key(&mut self, ctx: &Context, event: &Event) {
        match event {
            Event::Copy => self.copy(),
            Event::Cut => {
                if self.session.copy_shape() {
                    self.session.delete();
                }
            }
            Event::Paste(_) | Event::PasteImage(_) => {
                self.pasted = true;
                self.paste();
            }
            // Without anything readable on the clipboard there is no paste event, only the
            // release of the key.
            Event::Key {
                key: Key::V,
                pressed: false,
                modifiers,
                ..
            } if modifiers.command => {
                if !std::mem::take(&mut self.pasted) {
                    self.paste();
                }
            }
            Event::Key {
                key,
                pressed: true,
                modifiers,
                repeat,
                ..
            } => {
                let on_canvas = ctx.memory(|m| m.has_focus(self.canvas));
                if on_canvas && self.canvas_key(*key, *modifiers) {
                    return;
                }
                if !repeat && !modifiers.command && !modifiers.alt {
                    let tool = Tool::all().find(|t| key.name() == t.key().to_string());
                    if let Some(tool) = tool {
                        self.session.set_tool(tool);
                    }
                }
            }
            _ => {}
        }
    }

    /// A copied shape goes first. Otherwise the host looks for a picture.
    fn paste(&mut self) {
        if self.session.can_paste() {
            self.session.paste();
        } else {
            self.ask(EditorAction::PasteImage);
        }
    }

    /// Copies the picture. A selected shape is remembered as well, because people press Ctrl+C
    /// for both, and a picture that is not copied would be a nasty surprise.
    fn copy(&mut self) {
        self.session.copy_shape();
        self.ask(EditorAction::Copy);
    }

    fn canvas_key(&mut self, key: Key, modifiers: Modifiers) -> bool {
        let (x, y) = match key {
            Key::ArrowLeft => (-1.0, 0.0),
            Key::ArrowRight => (1.0, 0.0),
            Key::ArrowUp => (0.0, -1.0),
            Key::ArrowDown => (0.0, 1.0),
            Key::Enter => {
                self.enter();
                return true;
            }
            _ => return false,
        };
        // At least one pixel on screen, or nothing seems to happen.
        let far = if modifiers.shift { 10.0 } else { 1.0 };
        let by = far * (1.0 / self.view.scale()).max(1.0).round();
        if modifiers.command {
            self.session.stretch(x * by, y * by);
        } else {
            self.session.nudge(x * by, y * by);
        }
        true
    }

    /// Edits the selected text, ends the crop, or places a shape in the middle of the view.
    fn enter(&mut self) {
        if self.session.tool() == Tool::Crop {
            return self.session.set_tool(Tool::Select);
        }
        match self.session.selected().map(|a| a.id) {
            Some(id) => {
                self.session.edit_text(id);
            }
            None => {
                let Point { x, y } = self.view.center();
                self.session.place(Point {
                    x: x.round(),
                    y: y.round(),
                });
            }
        }
    }

    pub(crate) fn notice(&mut self, ctx: &Context) -> Option<String> {
        let now = ctx.input(|i| i.time);
        let (text, since) = self.notice.as_mut()?;
        let left = NOTICE - (now - *since.get_or_insert(now));
        if left <= 0.0 {
            self.notice = None;
            return None;
        }
        ctx.request_repaint_after_secs(left as f32);
        Some(text.clone())
    }
}
