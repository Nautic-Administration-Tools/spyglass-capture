//! The whole history as a strip under the editor. It draws only the tiles in view and reads the
//! list in parts while scrolling.
use super::{
    dates, delete::Deleting, details, grid, librarian::Order, thumbs::Thumb, Act, HistoryPage,
};
use crate::{
    recovery::is_same,
    services::Services,
    theme::{
        self, color, controls,
        widgets::{chosen_mark, show_focus, Action, Look},
        RADIUS,
    },
};
use eframe::egui::{
    self, pos2, vec2, Align2, Context, EventFilter, FontId, Id, Key, Modifiers, Popup, Rect, Role,
    ScrollArea, Sense, SetOpenCommand, Stroke, StrokeKind, Ui, Vec2, WidgetInfo,
};
use spyglass_core::history::{Entry, Kind};
use spyglass_ui_model::{commands::CommandId, icons::Icon};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

const TILE: Vec2 = vec2(108.0, 80.0);
/// In a low window, without the name.
const SMALL: Vec2 = vec2(84.0, 50.0);
/// Windows lower than this get the small strip, so that the picture keeps its room.
const LOW: f32 = 480.0;
const GAP: f32 = 6.0;

fn tile_size(low: bool) -> Vec2 {
    if low {
        SMALL
    } else {
        TILE
    }
}

/// What the card of a sound recording offers.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CardAction {
    Play,
    ShowInFolder,
    CopyFile,
}

/// What the editor window does with a tile.
pub enum Picked {
    Open(Entry),
    Hide,
    /// The file of this capture went to the recycle bin, or was deleted.
    Gone(PathBuf),
}

#[derive(Default)]
pub struct Strip {
    offset: f32,
    width: f32,
    low: bool,
    /// New captures that came in since the last drawing.
    pub(super) added: u64,
    /// The capture that is marked, and whether it still has to be brought into view.
    current: Option<PathBuf>,
    seek: bool,
    /// The place to show in the next drawing.
    reveal: Option<usize>,
    /// Gets the keyboard when it is drawn next.
    focus: Option<usize>,
    menu_by_key: Option<i64>,
    /// Its first item still has to get the keyboard.
    menu_start: bool,
    /// Where the marked capture was drawn last.
    marked: Option<usize>,
    /// The file that a question about deleting is about.
    deleted: Option<PathBuf>,
}

impl Strip {
    pub(super) fn located(&mut self, file: &Path, place: Option<u64>) {
        if self.seek && self.current.as_deref() == Some(file) {
            if let Some(place) = place {
                self.seek = false;
                self.reveal = Some(place as usize);
            }
        }
    }

    pub(super) fn changed(&mut self) {
        // A new capture was perhaps not in the history a moment ago.
        if self.seek {
            self.current = None;
        }
    }
}

impl HistoryPage {
    /// True when it is known that there is no capture at all.
    pub fn is_without_captures(&self) -> bool {
        self.unusable.is_none() && self.total == Some(0)
    }

    /// A question about deleting is in front.
    pub fn is_asking(&self) -> bool {
        self.deleting.is_some()
    }

    /// What an action of the strip has to say, once.
    pub fn message(&mut self, ctx: &Context) -> Option<String> {
        let trouble = self.trouble.take();
        trouble.or_else(|| {
            let text = self.notice.text(ctx);
            self.notice = Default::default();
            text
        })
    }

    pub fn card_action(
        &mut self,
        ctx: &Context,
        services: &Arc<Services>,
        entry: &Entry,
        action: CardAction,
    ) {
        let act = match action {
            CardAction::Play => Act::Play,
            CardAction::ShowInFolder => Act::ShowInFolder,
            CardAction::CopyFile => Act::CopyFile,
        };
        self.act_on(ctx, services, entry.clone(), act);
    }

    /// `current` is marked and brought into view. `hear` comes before it and `end` after.
    pub fn strip(
        &mut self,
        ui: &mut Ui,
        services: &Arc<Services>,
        current: Option<&Path>,
    ) -> Option<Picked> {
        let ctx = ui.ctx().clone();
        let mut picked = None;
        self.strip.low = ctx.content_rect().height() < LOW;
        let low = self.strip.low;
        let hide = |ui: &mut Ui, picked: &mut Option<Picked>| {
            let label = if low { "" } else { "Hide" };
            let button = Action::new(Icon::Close, label).name("Hide recent captures");
            if button.look(Look::Quiet).show(ui).clicked() {
                *picked = Some(Picked::Hide);
            }
        };
        if !low {
            ui.horizontal(|ui| {
                controls::muted(ui, "Recent captures");
                ui.add_space((ui.available_width() - 70.0).max(0.0));
                hide(ui, &mut picked);
            });
        }
        if self.strip.current.as_deref() != current {
            self.strip.current = current.map(Path::to_path_buf);
            self.strip.seek = current.is_some();
            if let Some(file) = current {
                self.ask(Order::Locate(file.to_path_buf()));
            }
        }
        if self.unusable.is_some() {
            controls::muted(
                ui,
                "The history cannot be opened. Open History to repair it.",
            );
            self.need(0..1, services);
            return picked;
        }
        let total = self.total.unwrap_or(0) as usize;
        if total == 0 {
            let text = match self.total {
                None => "Opening the history...",
                Some(_) => "No captures yet",
            };
            controls::muted(ui, text);
            self.need(0..1, services);
            return picked;
        }
        let act = if low {
            ui.horizontal(|ui| {
                hide(ui, &mut picked);
                ui.vertical(|ui| self.tiles(ui, services, total, &mut picked))
                    .inner
            })
            .inner
        } else {
            self.tiles(ui, services, total, &mut picked)
        };
        match act {
            Some(Act::Delete) => {
                self.strip.deleted = self.selected_entry().map(|e| e.path.clone());
                self.deleting = self.selected_entry().cloned().map(Deleting::new);
            }
            Some(act) => {
                self.act(&ctx, services, act);
            }
            None => {}
        }
        self.ask_delete(&ctx, services);
        if self.deleting.is_none() {
            if let Some(file) = self.strip.deleted.take_if(|file| !file.exists()) {
                picked = Some(Picked::Gone(file));
            }
        }
        picked
    }

    fn tiles(
        &mut self,
        ui: &mut Ui,
        services: &Arc<Services>,
        total: usize,
        picked: &mut Option<Picked>,
    ) -> Option<Act> {
        let tile = tile_size(self.strip.low);
        let step = tile.x + GAP;
        // At the start, new captures show themselves. Further on, the view stays where it was.
        let added = std::mem::take(&mut self.strip.added);
        let mut offset = None;
        if added > 0 && self.strip.offset > 1.0 {
            offset = Some(self.strip.offset + added as f32 * step);
        }
        let focused = self.selected.map(|(at, _)| at).filter(|_| {
            let id = self.selected.map(|(_, id)| tile_id(id));
            ui.memory(|m| m.focused()) == id && id.is_some()
        });
        if let Some(at) = focused {
            let pressed = |key| ui.input_mut(|i| i.consume_key(Modifiers::NONE, key));
            let to = match () {
                _ if pressed(Key::ArrowLeft) => Some(at.saturating_sub(1)),
                _ if pressed(Key::ArrowRight) => Some((at + 1).min(total - 1)),
                _ if pressed(Key::Home) => Some(0),
                _ if pressed(Key::End) => Some(total - 1),
                _ => None,
            };
            if let Some(to) = to {
                self.strip.focus = Some(to);
                let (left, width) = (to as f32 * step, self.strip.width);
                let now = offset.unwrap_or(self.strip.offset);
                if left < now {
                    offset = Some(left);
                } else if left + tile.x > now + width {
                    offset = Some(left + tile.x - width);
                }
            }
        }
        self.strip.width = ui.available_width();
        if let Some(at) = self.strip.reveal.take() {
            let (left, now) = (at as f32 * step, offset.unwrap_or(self.strip.offset));
            if left < now || left + tile.x > now + self.strip.width {
                offset = Some((left - (self.strip.width - tile.x) / 2.0).max(0.0));
            }
        }
        // Always there, to see how far the history goes and to drag.
        ui.spacing_mut().scroll = egui::style::ScrollStyle::solid();
        ui.spacing_mut().scroll.bar_width = 10.0;
        // The usual colours of a control are too faint for a bar on this background.
        let p = theme::current(ui.ctx());
        let widgets = &mut ui.visuals_mut().widgets;
        widgets.inactive.bg_fill = color(p.edge());
        widgets.hovered.bg_fill = color(p.accent);
        widgets.active.bg_fill = color(p.accent);
        // A wheel that only goes up and down scrolls the strip as well.
        ui.style_mut().always_scroll_the_only_direction = true;
        let mut area = ScrollArea::horizontal()
            .id_salt("recent captures")
            .auto_shrink([false, true])
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible);
        if let Some(offset) = offset {
            area = area.horizontal_scroll_offset(offset);
        }
        let mut act = None;
        let output = area.show_viewport(ui, |ui, view| {
            ui.set_height(tile.y);
            ui.set_width(total as f32 * step);
            let origin = ui.max_rect().min;
            let first = ((view.min.x / step).floor().max(0.0) as usize).min(total - 1);
            let end = ((view.max.x / step).ceil() as usize).clamp(first + 1, total);
            self.need(first..end, services);
            // Tab reaches the chosen one, or else the marked one, or else the first in view.
            let in_view = |at: &usize| (first..end).contains(at);
            let chosen = self.selected.map(|(at, _)| at).filter(in_view);
            let stop = chosen
                .or(self.strip.marked.filter(in_view))
                .unwrap_or(first);
            for index in first..end {
                let at = pos2(origin.x + index as f32 * step, origin.y);
                let rect = Rect::from_min_size(at, tile);
                let Some(entry) = self.entry(index).cloned() else {
                    ui.painter()
                        .rect_filled(rect, RADIUS, color(theme::current(ui.ctx()).surface));
                    continue;
                };
                let wish = self.strip_tile(ui, services, rect, &entry, index, index == stop);
                match wish {
                    Some(Act::Edit) => *picked = Some(Picked::Open(entry)),
                    other => act = other.or(act),
                }
            }
        });
        self.strip.offset = output.state.clamped_offset().x;
        act
    }

    fn strip_tile(
        &mut self,
        ui: &mut Ui,
        services: &Services,
        rect: Rect,
        entry: &Entry,
        index: usize,
        stop: bool,
    ) -> Option<Act> {
        let id = tile_id(entry.id);
        // One stop for Tab, and arrow keys for the rest.
        let sense = match stop || self.strip.focus == Some(index) {
            true => Sense::click(),
            false => Sense::CLICK,
        };
        let response = ui.interact(rect, id, sense);
        if self.strip.focus == Some(index) {
            self.strip.focus = None;
            response.request_focus();
            self.selected = Some((index, entry.id));
        }
        let current = self.strip.current.as_deref().is_some_and(|file| {
            // Only a file with this name is worth a look at the disk.
            entry.path == file
                || entry.path.file_name() == file.file_name() && is_same(&entry.path, file)
        });
        if current {
            self.strip.marked = Some(index);
        }
        let thumb = self.helpers.as_mut()?.thumbs.get(entry.id, &entry.path);
        let name = details::name(entry);
        let when = dates::text(entry.time_ms, (services.now_ms)(), services.local_minutes);
        let what = match entry.kind {
            Kind::Video => "video",
            Kind::Audio => "audio recording",
            _ => "capture",
        };
        let missing = matches!(thumb, Thumb::Missing);
        let gone = if missing { ", file not found" } else { "" };
        let spoken = format!("Recent {what}: {name}, {when}{gone}");
        response.widget_info(|| {
            let mut info = WidgetInfo::labeled(Role::Button, true, &spoken);
            info.selected = Some(current);
            info
        });
        if response.has_focus() {
            let arrows = EventFilter {
                horizontal_arrows: true,
                ..EventFilter::default()
            };
            ui.memory_mut(|m| m.set_focus_lock_filter(id, arrows));
        }
        // The menu key, and Shift+F10 as everywhere in Windows.
        let by_key = response.has_focus()
            && ui.input_mut(|i| {
                i.consume_key(Modifiers::SHIFT, Key::F10)
                    | i.consume_key(Modifiers::NONE, Key::Menu)
            });
        if response.clicked() || response.secondary_clicked() {
            response.request_focus();
        }
        if response.has_focus() || response.clicked() || response.secondary_clicked() {
            self.selected = Some((index, entry.id));
        }
        paint(ui, rect, &thumb, entry, &name, current, response.hovered());
        show_focus(ui, &response, rect);
        let mut act = response.clicked().then_some(Act::Edit);
        if by_key {
            self.strip.menu_by_key = Some(entry.id);
            self.strip.menu_start = true;
        } else if response.secondary_clicked() {
            self.strip.menu_by_key = None;
        }
        let mut popup = Popup::context_menu(&response);
        if by_key {
            popup = popup.open_memory(Some(SetOpenCommand::Bool(true)));
        }
        if self.strip.menu_by_key == Some(entry.id) {
            popup = popup.anchor(rect);
        }
        popup.show(|ui| act = menu(ui, entry, missing, &mut self.strip.menu_start).or(act));
        response.on_hover_text(spoken);
        act
    }
}

fn tile_id(entry: i64) -> Id {
    Id::unique(("recent capture", entry))
}

/// `start` gives the first item the keyboard, for a menu that a key opened.
fn menu(ui: &mut Ui, entry: &Entry, missing: bool, start: &mut bool) -> Option<Act> {
    ui.set_min_width(170.0);
    let mut all = Vec::new();
    if missing {
        all.push((Act::Find, Icon::Folder, "Show where it is now"));
    } else {
        if entry.kind == Kind::Image {
            let copy = spyglass_ui_model::commands::get(CommandId::Copy);
            all.push((Act::Copy, copy.icon, copy.label));
        }
        if entry.kind == Kind::Audio {
            all.push((Act::Play, Icon::Play, "Play"));
            all.push((Act::CopyFile, Icon::Copy, "Copy file"));
        }
        all.push((Act::ShowInFolder, Icon::Folder, "Show file"));
    }
    all.push((Act::Delete, Icon::Delete, "Delete"));
    let mut act = None;
    for (at, (offer, icon, label)) in all.into_iter().enumerate() {
        let item = Action::new(icon, label).look(Look::Quiet).show(ui);
        // The first pass of a menu only measures it.
        if at == 0 && *start && !ui.is_sizing_pass() {
            item.request_focus();
            *start = false;
        }
        if item.clicked() {
            act = Some(offer);
            ui.close();
        }
    }
    act
}

fn paint(
    ui: &Ui,
    rect: Rect,
    thumb: &Thumb,
    entry: &Entry,
    name: &str,
    current: bool,
    hovered: bool,
) {
    if !ui.is_rect_visible(rect) {
        return;
    }
    let p = theme::current(ui.ctx());
    let line = match (current, hovered) {
        (true, _) => Stroke::new(2.5, color(p.accent)),
        (_, true) => Stroke::new(1.0, color(p.accent)),
        _ => Stroke::new(1.0, color(p.border)),
    };
    let fill = if current { p.hover } else { p.surface };
    ui.painter()
        .rect(rect, RADIUS, color(fill), line, StrokeKind::Inside);
    // A low tile has no room for the name. It is still spoken and shown on hover.
    let named = rect.height() >= TILE.y;
    let mut inside = rect.shrink(4.0);
    if named {
        inside.set_bottom(rect.bottom() - 18.0);
    }
    match (entry.kind, thumb) {
        (_, Thumb::Missing) => missing(ui, inside),
        (Kind::Video, _) => grid::paint_play(ui, inside, p),
        (Kind::Audio, _) => grid::paint_audio(ui, inside, p),
        (_, Thumb::NoPicture) => missing(ui, inside),
        _ => grid::paint_thumb(ui, inside, thumb, p),
    }
    if current {
        chosen_mark(ui, rect, p);
    }
    if !named {
        return;
    }
    let mut job = egui::text::LayoutJob::simple_singleline(
        name.into(),
        FontId::proportional(11.0),
        color(p.text),
    );
    job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width() - 10.0);
    let text = ui.painter().layout_job(job);
    let at = pos2(rect.center().x, rect.bottom() - 9.0);
    let area = Align2::CENTER_CENTER.anchor_size(at, text.size());
    ui.painter().galley(area.min, text, color(p.text));
}

/// Words do not fit in a tile this small.
fn missing(ui: &Ui, area: Rect) {
    let at = Rect::from_center_size(area.center(), Vec2::splat(22.0));
    theme::icons::paint(ui.painter(), at, Icon::Missing, theme::current(ui.ctx()));
}
