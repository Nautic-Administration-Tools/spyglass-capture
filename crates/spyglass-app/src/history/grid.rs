//! The grid of captures. It draws only the rows on screen, so 10,000 captures cost no more.
use super::{dates, details, thumbs::Thumb, Act, HistoryPage};
use crate::{
    services::Services,
    theme::{
        self, color, icons, semibold,
        widgets::{chosen_mark, show_focus},
        RADIUS,
    },
};
use eframe::egui::{
    self, pos2, vec2, Align2, Color32, CornerRadius, EventFilter, FontId, Id, Key, Modifiers, Rect,
    Role, ScrollArea, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo,
};
use spyglass_core::history::{Entry, Kind};
use spyglass_ui_model::{icons::Icon, palette::Palette};
use std::sync::Arc;

const TILE: Vec2 = vec2(186.0, 158.0);
const GAP: f32 = 8.0;
const CAPTION: f32 = 40.0;

/// Where the view is, and what the keyboard does to it.
#[derive(Default)]
pub struct Grid {
    pub has_focus: bool,
    offset: f32,
    height: f32,
    columns: usize,
    scroll_to: Option<f32>,
    /// Gets the keyboard when it is drawn next.
    focus: Option<usize>,
    focus_selected: bool,
}

impl Grid {
    pub fn go_to_top(&mut self) {
        self.scroll_to = Some(0.0);
    }
    pub fn focus_again(&mut self) {
        self.focus_selected = true;
    }

    /// Scrolls as little as possible.
    fn reveal(&mut self, index: usize) {
        let row = (index / self.columns.max(1)) as f32;
        let top = row * (TILE.y + GAP);
        let bottom = top + TILE.y;
        if top < self.offset {
            self.scroll_to = Some(top);
        } else if bottom > self.offset + self.height {
            self.scroll_to = Some(bottom - self.height);
        }
    }

    /// The place that a key leads to.
    fn step(&self, ctx: &egui::Context, from: usize, total: usize) -> Option<usize> {
        let columns = self.columns.max(1);
        let rows = ((self.height / (TILE.y + GAP)) as usize).max(1);
        let pressed = |key| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, key));
        let to = match () {
            _ if pressed(Key::ArrowLeft) => from.saturating_sub(1),
            _ if pressed(Key::ArrowRight) => from + 1,
            _ if pressed(Key::ArrowUp) => from.checked_sub(columns).unwrap_or(from),
            _ if pressed(Key::ArrowDown) => from + columns,
            _ if pressed(Key::PageUp) => from.saturating_sub(columns * rows),
            _ if pressed(Key::PageDown) => from + columns * rows,
            _ if pressed(Key::Home) => 0,
            _ if pressed(Key::End) => total,
            _ => return None,
        };
        Some(to.min(total.saturating_sub(1)))
    }
}

impl HistoryPage {
    pub(super) fn show_grid(
        &mut self,
        ui: &mut Ui,
        services: &Arc<Services>,
        total: usize,
    ) -> Option<Act> {
        let width = ui.available_width() - 10.0;
        let columns = (((width + GAP) / (TILE.x + GAP)) as usize).max(1);
        let tile = (width - GAP * (columns - 1) as f32) / columns as f32;
        self.grid.columns = columns;
        self.grid.height = ui.available_height();
        if self.grid.has_focus && self.deleting.is_none() {
            let from = self.selected.map_or(0, |(index, _)| index);
            if let Some(to) = self.grid.step(ui.ctx(), from, total) {
                self.grid.reveal(to);
                self.grid.focus = Some(to);
            }
        }
        if std::mem::take(&mut self.grid.focus_selected) {
            self.grid.focus = self.selected.map(|(index, _)| index.min(total - 1));
        }

        let mut area = ScrollArea::vertical()
            .id_salt("captures")
            .auto_shrink(false);
        if let Some(offset) = self.grid.scroll_to.take() {
            area = area.vertical_scroll_offset(offset);
        }
        ui.spacing_mut().item_spacing = Vec2::splat(GAP);
        let mut act = None;
        let mut has_focus = false;
        let rows = total.div_ceil(columns);
        let output = area.show_rows(ui, TILE.y, rows, |ui, rows| {
            let places = rows.start * columns..(rows.end * columns).min(total);
            self.need(places.clone(), services);
            for row in rows {
                ui.horizontal(|ui| {
                    let end = ((row + 1) * columns).min(total);
                    for index in row * columns..end {
                        let (rect, _) = ui.allocate_exact_size(vec2(tile, TILE.y), Sense::hover());
                        let Some(entry) = self.entry(index).cloned() else {
                            empty_tile(ui, rect);
                            continue;
                        };
                        let place = Place { index, total };
                        let clicked = self.tile(ui, services, rect, &entry, place, &mut has_focus);
                        act = clicked.or(act);
                    }
                });
            }
        });
        self.grid.offset = output.state.clamped_offset().y;
        self.grid.has_focus = has_focus;
        act
    }

    fn tile(
        &mut self,
        ui: &mut Ui,
        services: &Services,
        rect: Rect,
        entry: &Entry,
        place: Place,
        has_focus: &mut bool,
    ) -> Option<Act> {
        let id = Id::unique(("capture", entry.id));
        // One stop for Tab, and arrow keys for the rest.
        let stop = self.selected.map_or(0, |(index, _)| index) == place.index;
        let sense = match stop || self.grid.focus == Some(place.index) {
            true => Sense::click(),
            false => Sense::CLICK,
        };
        let response = ui.interact(rect, id, sense);
        if self.grid.focus == Some(place.index) {
            self.grid.focus = None;
            response.request_focus();
        }
        let is_selected = self.selected.is_some_and(|(_, chosen)| chosen == entry.id);
        let thumbs = &mut self.helpers.as_mut()?.thumbs;
        let thumb = thumbs.get(entry.id, &entry.path);
        let when = dates::text(entry.time_ms, (services.now_ms)(), services.local_minutes);
        let name = details::name(entry);
        response.widget_info(|| {
            let mut spoken = format!("{name}, {when}");
            if entry.pinned {
                spoken += ", favourite";
            }
            match thumb {
                Thumb::Missing => spoken += ", file not found",
                Thumb::Edited(_) => spoken += ", edited",
                _ => {}
            }
            spoken += &format!(", {} of {}", place.index + 1, place.total);
            let mut info = WidgetInfo::labeled(Role::Button, true, spoken);
            info.selected = Some(is_selected);
            info
        });
        let focused = response.has_focus();
        if focused {
            *has_focus = true;
            let arrows = EventFilter {
                horizontal_arrows: true,
                vertical_arrows: true,
                ..EventFilter::default()
            };
            ui.memory_mut(|m| m.set_focus_lock_filter(id, arrows));
        }
        if response.clicked() || response.secondary_clicked() {
            response.request_focus();
        }
        if focused || response.clicked() || response.secondary_clicked() {
            self.selected = Some((place.index, entry.id));
        }
        let look = Tile {
            name: &name,
            when: &when,
            pinned: entry.pinned,
            selected: is_selected,
            hovered: response.hovered(),
            kind: entry.kind,
        };
        look.paint(ui, rect, &thumb);
        if is_selected {
            chosen_mark(ui, rect, theme::current(ui.ctx()));
        }
        show_focus(ui, &response, rect);
        let mut act = None;
        let missing = matches!(thumb, Thumb::Missing);
        let edited = matches!(thumb, Thumb::Edited(_));
        response.context_menu(|ui| {
            ui.set_min_width(170.0);
            act = details::menu(ui, entry, missing, edited);
        });
        if response.double_clicked() && !missing {
            act = Some(Act::Edit);
        }
        act
    }
}

#[derive(Clone, Copy)]
struct Place {
    index: usize,
    total: usize,
}

/// Shown for the moment in which its entry is still being read.
fn empty_tile(ui: &Ui, rect: Rect) {
    let p = theme::current(ui.ctx());
    ui.painter().rect_filled(rect, RADIUS, color(p.surface));
}

struct Tile<'a> {
    name: &'a str,
    when: &'a str,
    pinned: bool,
    selected: bool,
    hovered: bool,
    kind: Kind,
}

impl Tile<'_> {
    fn paint(&self, ui: &Ui, rect: Rect, thumb: &Thumb) {
        let p = theme::current(ui.ctx());
        let painter = ui.painter_at(rect);
        let (fill, line) = match (self.selected, self.hovered) {
            (true, _) => (p.hover, Stroke::new(2.0, color(p.accent))),
            (_, true) => (p.hover, Stroke::new(1.0, color(p.border))),
            _ => (p.window, Stroke::new(1.0, color(p.border))),
        };
        painter.rect(rect, RADIUS, color(fill), line, StrokeKind::Inside);
        let mut picture = rect.shrink(6.0);
        picture.set_bottom(rect.bottom() - CAPTION);
        match self.kind {
            Kind::Video if !matches!(thumb, Thumb::Missing) => paint_play(ui, picture, p),
            Kind::Audio if !matches!(thumb, Thumb::Missing) => paint_audio(ui, picture, p),
            _ => paint_thumb(ui, picture, thumb, p),
        }

        let line = |text: &str, font: FontId, ink: Color32| {
            let mut job = egui::text::LayoutJob::simple_singleline(text.into(), font, ink);
            job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width() - 16.0);
            painter.layout_job(job)
        };
        let left = rect.left() + 8.0;
        let name = line(self.name, semibold(12.5), color(p.text));
        painter.galley(pos2(left, rect.bottom() - 37.0), name, color(p.text));
        let when = line(self.when, FontId::proportional(11.5), color(p.muted));
        painter.galley(pos2(left, rect.bottom() - 20.0), when, color(p.muted));
        if self.pinned {
            let badge = Rect::from_min_size(rect.min + vec2(8.0, 8.0), Vec2::splat(22.0));
            let line = Stroke::new(1.0, color(p.border));
            painter.rect(badge, RADIUS, color(p.window), line, StrokeKind::Inside);
            icons::paint(&painter, badge.shrink(4.0), Icon::Pin, p);
        }
    }
}

/// A neutral tile with a play mark, for a video.
pub(super) fn paint_play(ui: &Ui, area: Rect, p: &Palette) {
    let painter = ui.painter_at(area);
    painter.rect_filled(area, CornerRadius::same(3), color(p.base));
    let (at, size) = (area.center(), (area.height() * 0.22).min(18.0));
    painter.circle_stroke(at, size, Stroke::new(1.5, color(p.muted)));
    let mark = vec![
        at + vec2(-0.3, -0.5) * size,
        at + vec2(0.55, 0.0) * size,
        at + vec2(-0.3, 0.5) * size,
    ];
    painter.add(egui::Shape::convex_polygon(
        mark,
        color(p.muted),
        Stroke::NONE,
    ));
}

/// A microphone on a round mark, for a sound recording.
pub(super) fn paint_audio(ui: &Ui, area: Rect, p: &Palette) {
    let painter = ui.painter_at(area);
    painter.rect_filled(area, CornerRadius::same(3), color(p.base));
    let size = (area.height() * 0.7).min(52.0);
    let round = Stroke::new(1.0, color(p.border));
    painter.circle(area.center(), size / 2.0, color(p.window), round);
    let mark = Rect::from_center_size(area.center(), Vec2::splat(size * 0.6));
    icons::paint(&painter, mark, Icon::RecordAudio, p);
}

pub(super) fn paint_thumb(ui: &Ui, area: Rect, thumb: &Thumb, p: &Palette) {
    let painter = ui.painter_at(area);
    let back = CornerRadius::same(3);
    painter.rect_filled(area, back, color(p.base));
    let say = |icon: Icon, text: &str| {
        let at = Rect::from_center_size(area.center() - vec2(0.0, 10.0), Vec2::splat(22.0));
        icons::paint(&painter, at, icon, p);
        painter.text(
            area.center() + vec2(0.0, 8.0),
            Align2::CENTER_TOP,
            text,
            FontId::proportional(12.0),
            color(p.muted),
        );
    };
    match thumb {
        Thumb::Loading => {}
        Thumb::Missing => say(Icon::Missing, "File not found"),
        Thumb::NoPicture => say(Icon::Missing, "No preview"),
        Thumb::Ready(texture) | Thumb::Edited(texture) => {
            let size = texture.resolution_vec2();
            let scale = (area.width() / size.x).min(area.height() / size.y).min(1.0);
            let at = Rect::from_center_size(area.center(), size * scale);
            let all = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            painter.image(texture.id(), at, all, Color32::WHITE);
        }
    }
}
