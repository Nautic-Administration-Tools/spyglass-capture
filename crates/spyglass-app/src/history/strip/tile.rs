//! One tile of the strip: how it looks, and its menu.
use super::{Act, HistoryPage, RADIUS, TILE};
use crate::{
    history::{dates, details, grid, thumbs::Thumb},
    recovery::is_same,
    services::Services,
    theme::{
        self, color,
        widgets::{chosen_mark, show_focus, Action, Look},
    },
};
use eframe::egui::{
    self, pos2, Align2, EventFilter, FontId, Id, Key, Modifiers, Popup, Rect, Role, Sense,
    SetOpenCommand, Stroke, StrokeKind, Ui, Vec2, WidgetInfo,
};
use spyglass_core::history::{Entry, Kind};
use spyglass_ui_model::{commands::CommandId, icons::Icon};

impl HistoryPage {
    pub(super) fn strip_tile(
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
        let thumb = self.helpers.as_mut()?.thumbs.of(entry);
        let name = details::name(entry);
        let when = dates::text(entry.time_ms, (services.now_ms)(), services.local_minutes);
        let what = match entry.kind {
            Kind::Video => "video",
            Kind::Audio => "audio recording",
            Kind::Document => "document",
            Kind::Transcript => "transcript",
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

pub(super) fn tile_id(entry: i64) -> Id {
    Id::unique(("recent capture", entry))
}

/// `start` gives the first item the keyboard, for a menu that a key opened.
fn menu(ui: &mut Ui, entry: &Entry, missing: bool, start: &mut bool) -> Option<Act> {
    ui.set_min_width(170.0);
    let mut all = Vec::new();
    if missing {
        all.push((Act::Find, Icon::Folder, "Show where it is now"));
    } else if entry.kind == Kind::Transcript {
        all.push((Act::Edit, Icon::Edit, "Show in editor"));
    } else {
        if entry.kind == Kind::Image {
            let copy = spyglass_ui_model::commands::get(CommandId::Copy);
            all.push((Act::Copy, copy.icon, copy.label));
        }
        if entry.kind == Kind::Document {
            all.push((Act::Play, Icon::Play, "Open"));
        } else if entry.kind != Kind::Image {
            all.push((Act::Play, Icon::Play, "Play"));
            all.push((Act::CopyFile, Icon::Copy, "Copy file"));
        }
        all.push((Act::ShowInFolder, Icon::Folder, "Show file"));
        // What was read may have no lines. The deleting refuses that.
        if entry.kind == Kind::Audio && entry.read.is_some() {
            all.push((Act::DeleteSound, Icon::Delete, "Delete audio file"));
        }
    }
    match entry.kind {
        Kind::Document => all.push((Act::Delete, Icon::Close, "Remove from history")),
        _ => all.push((Act::Delete, Icon::Delete, "Delete")),
    }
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
        (Kind::Document, _) => grid::paint_document(ui, inside, p),
        (Kind::Transcript, _) => grid::paint_transcript(ui, inside, p),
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
