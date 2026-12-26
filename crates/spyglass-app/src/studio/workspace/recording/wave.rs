//! The waveform: a time ruler, the sound, the selection, the playhead and a bar to scroll. The
//! wheel zooms; a drag selects, or moves what is selected.
use super::editor::{clamp_view, lock, Editor, CLOSEST_MS};
use crate::theme::{
    self, color,
    widgets::{describe, show_focus},
};
use eframe::egui::{
    self, pos2, vec2, Align2, CursorIcon, FontId, Key, Rect, Response, Role, Sense, Shape, Stroke,
    StrokeKind, Ui, WidgetInfo,
};

const RULER: f32 = 18.0;
const BAR: f32 = 12.0;
/// How near the edge of the selection a press takes the edge.
const EDGE: f32 = 6.0;
const WAVE_ID: &str = "waveform";

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Drag {
    /// From this time on.
    Select(u64),
    /// The selection goes to where the pointer is.
    Move(u64),
}

/// "0:12.3", "1:02:09.0"
pub fn exact(ms: u64) -> String {
    let (s, tenth) = (ms / 1000, ms / 100 % 10);
    match s / 3600 {
        0 => format!("{}:{:02}.{tenth}", s / 60, s % 60),
        h => format!("{h}:{:02}:{:02}.{tenth}", s / 60 % 60, s % 60),
    }
}

/// Reads "75", "1:15.5" or "1:02:03". `None` when it is not a time.
pub fn parse(text: &str) -> Option<u64> {
    let mut seconds = 0.0;
    let parts: Vec<_> = text.trim().split(':').collect();
    if parts.len() > 3 {
        return None;
    }
    for part in parts {
        let value: f64 = part.trim().replace(',', ".").parse().ok()?;
        if !(value.is_finite() && value >= 0.0) {
            return None;
        }
        seconds = seconds * 60.0 + value;
    }
    Some((seconds * 1000.0).round() as u64)
}

/// The step between the marks of the ruler, at least 80 points apart.
fn step(ms_per_point: f64) -> u64 {
    const STEPS: [u64; 15] = [
        100, 200, 500, 1_000, 2_000, 5_000, 10_000, 15_000, 30_000, 60_000, 120_000, 300_000,
        600_000, 1_800_000, 3_600_000,
    ];
    let wanted = ms_per_point * 80.0;
    let found = STEPS.iter().find(|s| **s as f64 >= wanted);
    *found.unwrap_or(&3_600_000)
}

/// Turns times into places and back.
#[derive(Clone, Copy)]
struct Scale {
    area: Rect,
    from: f64,
    long: f64,
}

impl Scale {
    fn x(&self, ms: f64) -> f32 {
        self.area.left() + ((ms - self.from) / self.long) as f32 * self.area.width()
    }
    fn ms(&self, x: f32) -> u64 {
        let part = f64::from((x - self.area.left()) / self.area.width().max(1.0));
        (self.from + part * self.long).max(0.0).round() as u64
    }
}

impl Editor {
    /// The stretch of the sound that the view shows.
    fn shown(&self) -> (f64, f64) {
        match self.view {
            (_, long) if long <= 0.0 => (0.0, self.length().max(1) as f64),
            view => view,
        }
    }

    /// Below 1 goes in. The time at `keep` stays in its place.
    pub fn zoom(&mut self, factor: f64, keep: u64) {
        let (from, long) = self.shown();
        let new = (long * factor).max(CLOSEST_MS);
        let place = ((keep as f64 - from) / long).clamp(0.0, 1.0);
        self.view = clamp_view((keep as f64 - place * new, new), self.length());
    }

    /// Scrolls just so far that this time is in view.
    pub fn reveal(&mut self, ms: u64) {
        let (from, long) = self.shown();
        let ms = ms as f64;
        if ms < from || ms > from + long {
            self.view = clamp_view((ms - long * 0.1, self.view.1), self.length());
        }
    }

    pub(super) fn waveform(&mut self, ui: &mut Ui) {
        let height = (ui.available_height() * 0.45).clamp(90.0, 190.0);
        let width = ui.available_width();
        let (area, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
        let id = ui.make_persistent_id(WAVE_ID);
        self.wave_id = Some(id);
        let response = ui.interact(area, id, Sense::click_and_drag());
        if let Some(at) = self.playing_ms() {
            self.reveal(at);
        }
        let scale = |editor: &Self| {
            let (from, long) = editor.shown();
            let area = Rect::from_min_max(area.min + vec2(0.0, RULER), area.max);
            Scale { area, from, long }
        };
        self.pointer(ui, &response, scale(self));
        self.wheel(ui, &response, scale(self));
        self.paint(ui, area, &response, scale(self));
        let spoken = self.spoken();
        response.widget_info(|| WidgetInfo::labeled(Role::Canvas, ui.is_enabled(), "Waveform"));
        describe(&response, |node| node.set_value(spoken.as_str()));
        if response.has_focus() {
            // The arrows move in the sound, not to another control.
            ui.memory_mut(|m| {
                let filter = egui::EventFilter {
                    horizontal_arrows: true,
                    ..Default::default()
                };
                m.set_focus_lock_filter(id, filter);
            });
        }
        show_focus(ui, &response, area);
        self.scroll_bar(ui);
    }

    fn spoken(&self) -> String {
        let length = exact(self.length());
        match self.selection {
            Some((a, b)) => format!("Selected {} to {} of {length}", exact(a), exact(b)),
            None => format!("At {} of {length}", exact(self.cursor)),
        }
    }

    fn pointer(&mut self, ui: &Ui, response: &Response, scale: Scale) {
        if self.length() == 0 {
            return;
        }
        let shift = ui.input(|i| i.modifiers.shift);
        let (length, selection) = (self.length(), self.selection);
        let at = |x: f32| scale.ms(x).min(length);
        let near = |x: f32| {
            let (a, b) = selection?;
            if (scale.x(a as f64) - x).abs() <= EDGE {
                Some(Drag::Select(b))
            } else if (scale.x(b as f64) - x).abs() <= EDGE {
                Some(Drag::Select(a))
            } else {
                None
            }
        };
        let inside = |ms: u64| selection.is_some_and(|(a, b)| (a..b).contains(&ms));
        if let Some(pointer) = response.hover_pos() {
            if self.drag.is_none() {
                if near(pointer.x).is_some() {
                    ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
                } else if inside(at(pointer.x)) {
                    ui.ctx().set_cursor_icon(CursorIcon::Grab);
                } else {
                    ui.ctx().set_cursor_icon(CursorIcon::Text);
                }
            }
        }
        if response.drag_started() {
            response.request_focus();
            let origin = ui.input(|i| i.pointer.press_origin());
            if let Some(origin) = origin {
                let ms = at(origin.x);
                self.drag = Some(match near(origin.x) {
                    Some(edge) => edge,
                    None if inside(ms) && !shift => Drag::Move(ms),
                    None if shift => Drag::Select(self.anchor.unwrap_or(self.cursor)),
                    None => Drag::Select(ms),
                });
            }
        }
        let pointer = response.interact_pointer_pos();
        match (self.drag, pointer) {
            (Some(Drag::Select(from)), Some(pointer)) => {
                let to = at(pointer.x);
                self.select(from, to);
                (self.anchor, self.cursor) = (Some(from), from.min(to));
                // Past an edge the view goes along.
                let past =
                    f64::from(pointer.x - pointer.x.clamp(scale.area.left(), scale.area.right()));
                if past != 0.0 && self.view.1 > 0.0 {
                    let moved = past / f64::from(scale.area.width()) * scale.long * 0.2;
                    self.view = clamp_view((self.view.0 + moved, self.view.1), self.length());
                    ui.ctx().request_repaint();
                }
            }
            (Some(Drag::Move(_)), Some(_)) => ui.ctx().set_cursor_icon(CursorIcon::Grabbing),
            _ => {}
        }
        if response.drag_stopped() {
            if let (Some(Drag::Move(_)), Some(pointer)) = (self.drag.take(), pointer) {
                self.move_selection(at(pointer.x));
            }
        }
        if response.clicked() {
            response.request_focus();
            if let Some(pointer) = pointer {
                let ms = at(pointer.x);
                if shift {
                    let from = self.anchor.unwrap_or(self.cursor);
                    self.select(from, ms);
                    self.anchor = Some(from);
                    return;
                }
                if !inside(ms) {
                    self.clear_selection();
                }
                self.cursor = ms;
                if self.is_playing() {
                    self.play_from(ms);
                }
            }
        }
    }

    fn wheel(&mut self, ui: &Ui, response: &Response, scale: Scale) {
        if !response.hovered() || self.length() == 0 {
            return;
        }
        let Some(pointer) = ui.input(|i| i.pointer.hover_pos()) else {
            return;
        };
        let (scroll, zoom, shift) =
            ui.input(|i| (i.smooth_scroll_delta(), i.zoom_delta(), i.modifiers.shift));
        // The page must not scroll as well.
        ui.input_mut(|i| i.smooth_scroll_delta = egui::Vec2::ZERO);
        let sideways = match shift {
            true => scroll.x + scroll.y,
            false => scroll.x,
        };
        if zoom != 1.0 {
            self.zoom(1.0 / f64::from(zoom), scale.ms(pointer.x));
        } else if !shift && scroll.y != 0.0 {
            self.zoom(f64::from((-scroll.y / 200.0).exp()), scale.ms(pointer.x));
        }
        if sideways != 0.0 && self.view.1 > 0.0 {
            let moved = f64::from(-sideways / scale.area.width()) * self.view.1;
            self.view = clamp_view((self.view.0 + moved, self.view.1), self.length());
        }
    }

    fn paint(&self, ui: &Ui, area: Rect, response: &Response, scale: Scale) {
        let p = theme::current(ui.ctx());
        let painter = ui.painter_at(area.expand(1.0));
        let wave = scale.area;
        painter.rect_filled(wave, theme::RADIUS, color(p.surface));
        self.paint_ruler(&painter, area, scale);
        if let Some((a, b)) = self.selection {
            let (a, b) = (scale.x(a as f64), scale.x(b as f64));
            let part = Rect::from_x_y_ranges(a..=b.max(a + 1.0), wave.y_range());
            painter.rect_filled(part, 0.0, color(p.accent).gamma_multiply(0.22));
            for x in [a, b] {
                painter.vline(x, wave.y_range(), Stroke::new(1.5, color(p.accent)));
            }
        }
        self.paint_sound(ui, &painter, scale);
        painter.rect_stroke(
            wave,
            theme::RADIUS,
            Stroke::new(1.0, color(p.border)),
            StrokeKind::Inside,
        );
        // Where the selection goes when it is let go.
        if let (Some(Drag::Move(_)), Some(pointer)) = (self.drag, response.interact_pointer_pos()) {
            let x = pointer.x.clamp(wave.left(), wave.right());
            painter.vline(x, wave.y_range(), Stroke::new(3.0, color(p.warn)));
        }
        if self.length() > 0 {
            let x = scale.x(self.at() as f64);
            painter.vline(x, wave.y_range(), Stroke::new(1.5, color(p.text)));
            let tip = vec![
                pos2(x - 5.0, wave.top()),
                pos2(x + 5.0, wave.top()),
                pos2(x, wave.top() + 6.0),
            ];
            painter.add(Shape::convex_polygon(tip, color(p.text), Stroke::NONE));
        }
    }

    fn paint_ruler(&self, painter: &egui::Painter, area: Rect, scale: Scale) {
        let p = theme::current(painter.ctx());
        if self.length() == 0 {
            return;
        }
        let step = step(scale.long / f64::from(scale.area.width().max(1.0)));
        let mut mark = (scale.from / step as f64).ceil() as u64 * step;
        while (mark as f64) <= scale.from + scale.long {
            let x = scale.x(mark as f64);
            let line = x..=x;
            painter.line_segment(
                [
                    pos2(*line.start(), area.top() + 12.0),
                    pos2(x, area.top() + RULER),
                ],
                Stroke::new(1.0, color(p.muted)),
            );
            let text = match step < 1000 {
                true => exact(mark),
                false => crate::transcript::time(mark),
            };
            // The last mark has no room for its words.
            if x + 30.0 < area.right() {
                let at = pos2(x + 3.0, area.top() + 8.0);
                let font = FontId::proportional(11.0);
                painter.text(at, Align2::LEFT_CENTER, text, font, color(p.muted));
            }
            mark += step;
        }
    }

    fn paint_sound(&self, ui: &Ui, painter: &egui::Painter, scale: Scale) {
        let p = theme::current(ui.ctx());
        let wave = scale.area;
        let middle = wave.center().y;
        let half = wave.height() / 2.0 - 4.0;
        let reading = lock(&self.reading);
        if let Some(problem) = &reading.problem {
            let font = FontId::proportional(13.0);
            let galley = painter.layout(problem.clone(), font, color(p.warn), wave.width() - 16.0);
            painter.galley(wave.center() - galley.size() / 2.0, galley, color(p.warn));
            return;
        }
        painter.hline(wave.x_range(), middle, Stroke::new(1.0, color(p.border)));
        let edit = self.history.edit();
        let pieces: Vec<_> = edit.placed().collect();
        let points = ui.ctx().pixels_per_point();
        let columns = (wave.width() * points) as usize;
        let each = scale.long / columns.max(1) as f64;
        let mut piece = 0;
        let ink = Stroke::new(1.0 / points, color(p.accent));
        let quiet = Stroke::new(1.0 / points, color(p.muted));
        for column in 0..columns {
            let from = scale.from + column as f64 * each;
            let to = from + each;
            while piece + 1 < pieces.len()
                && from >= (pieces[piece].0 + pieces[piece].1.length()) as f64
            {
                piece += 1;
            }
            let (mut low, mut high, mut silent, mut known) = (0.0f32, 0.0f32, true, false);
            for (start, part) in pieces.iter().skip(piece) {
                if *start as f64 >= to {
                    break;
                }
                let end = start + part.length();
                if (end as f64) <= from {
                    continue;
                }
                let a = part.from_ms + (from - *start as f64).max(0.0) as u64;
                let b = part.from_ms + (to.min(end as f64) - *start as f64).ceil() as u64;
                let gain = part.loudness((a + b) as f64 / 2.0);
                if let Some(peak) = reading.peaks.range(a, b.max(a + 1)) {
                    low = low.min((f32::from(peak.low) / 32767.0 * gain).max(-1.0));
                    high = high.max((f32::from(peak.high) / 32767.0 * gain).min(1.0));
                    silent &= part.silent;
                    known = true;
                }
            }
            if known {
                let x = wave.left() + (column as f32 + 0.5) / points;
                let top = middle - high * half;
                let bottom = (middle - low * half).max(top + 1.0 / points);
                painter.vline(x, top..=bottom, if silent { quiet } else { ink });
            }
        }
        // Where two stretches of the original were joined.
        for pair in pieces.windows(2) {
            if pair[0].1.to_ms != pair[1].1.from_ms {
                let x = scale.x(pair[1].0 as f64);
                let dash = Shape::dashed_line(
                    &[pos2(x, wave.top()), pos2(x, wave.bottom())],
                    Stroke::new(1.0, color(p.muted)),
                    4.0,
                    3.0,
                );
                painter.extend(dash);
            }
        }
        if !reading.done {
            let at = wave.right_top() + vec2(-8.0, 6.0);
            let font = FontId::proportional(12.0);
            painter.text(
                at,
                Align2::RIGHT_TOP,
                "Reading the sound…",
                font,
                color(p.muted),
            );
        }
    }

    /// Shown while not everything is in view.
    fn scroll_bar(&mut self, ui: &mut Ui) {
        let (from, long) = self.view;
        if long <= 0.0 {
            ui.add_space(BAR);
            return;
        }
        let p = theme::current(ui.ctx());
        let width = ui.available_width();
        let (area, response) = ui.allocate_exact_size(vec2(width, BAR), Sense::click_and_drag());
        let length = self.length() as f64;
        let per_point = length / f64::from(area.width().max(1.0));
        let mut new = from;
        if response.dragged() {
            new += f64::from(response.drag_delta().x) * per_point;
        } else if response.clicked() {
            if let Some(pointer) = response.interact_pointer_pos() {
                new = f64::from(pointer.x - area.left()) * per_point - long / 2.0;
            }
        }
        if response.has_focus() {
            let pressed = |key| ui.input(|i| i.key_pressed(key));
            if pressed(Key::ArrowLeft) {
                new -= long / 4.0;
            }
            if pressed(Key::ArrowRight) {
                new += long / 4.0;
            }
        }
        self.view = clamp_view((new, long), self.length());
        response.widget_info(|| {
            WidgetInfo::slider(true, (self.view.0 / 1000.0).round(), "Scroll the waveform")
        });
        let track = area.shrink2(vec2(0.0, 3.0));
        ui.painter().rect_filled(track, 3.0, color(p.surface));
        let left = (self.view.0 / length) as f32 * track.width();
        let wide = ((long / length) as f32 * track.width()).max(24.0);
        let knob = Rect::from_min_size(
            pos2((track.left() + left).min(track.right() - wide), track.top()),
            vec2(wide, track.height()),
        );
        ui.painter().rect_filled(knob, 3.0, color(theme::edge(p)));
        show_focus(ui, &response, area);
    }
}
