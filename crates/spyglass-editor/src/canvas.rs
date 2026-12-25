//! The picture with its handles, and what the pointer does on it.
use crate::{
    editor::{Editor, Grab},
    icons::{self, Icon},
    session::{as_box, Aim},
    tools::Tool,
    view::View,
    widgets::{colors, ink, tint},
};
use egui::{
    pos2, vec2, Align2, Color32, CursorIcon, Event, EventFilter, FocusDirection, FontId, Id, Key,
    Painter, PointerButton, Popup, Pos2, Rect, Response, Role, Sense, Shape as Paint, Stroke,
    StrokeKind, Ui, Vec2, WidgetInfo,
};
use spyglass_core::{document::Cover, Point, Rect as Area};
use spyglass_render::edit::{self, Handle};

/// Spoken after the name. Its own text, so that it is not repeated with every change.
const HELP: &str = "Enter places a shape. Page Down selects the next shape. Arrow keys move it. \
                    Ctrl with arrow keys resizes it.";

/// How near the pointer must be to a shape, in points.
const REACH: f32 = 6.0;

/// Between image pixels and points on screen.
#[derive(Clone, Copy)]
pub(crate) struct Screen {
    pub canvas: Rect,
    view: View,
    ppp: f32,
}

impl Default for Screen {
    fn default() -> Self {
        Self {
            canvas: Rect::ZERO,
            view: View::default(),
            ppp: 1.0,
        }
    }
}

impl Screen {
    pub fn pos(&self, at: Point) -> Pos2 {
        let at = self.view.to_canvas(at);
        self.canvas.min + vec2(at.x, at.y) / self.ppp
    }
    pub fn image(&self, at: Pos2) -> Point {
        let at = (at - self.canvas.min) * self.ppp;
        self.view.to_image(Point { x: at.x, y: at.y })
    }
    /// Points per image pixel.
    pub fn points(&self) -> f32 {
        self.view.scale() / self.ppp
    }
    fn area(&self, area: Area) -> Rect {
        let corner = |x: i32, y: i32| {
            self.pos(Point {
                x: x as f32,
                y: y as f32,
            })
        };
        Rect::from_min_max(corner(area.x, area.y), corner(area.right(), area.bottom()))
    }
}

impl Editor {
    pub(crate) fn canvas(&mut self, ui: &mut Ui, id: Id) {
        let canvas = ui.available_rect_before_wrap();
        let response = ui.interact(canvas, id, Sense::click_and_drag());
        let ready = self.picture.is_ready();
        response.widget_info(|| WidgetInfo::labeled(Role::Canvas, ready, self.describe()));
        ui.ctx().accesskit_node_builder(id, |node| {
            node.set_description(HELP);
        });
        let ppp = ui.pixels_per_point();
        self.layout(canvas, ppp);
        if ready {
            ui.memory_mut(|m| {
                let filter = EventFilter {
                    tab: false,
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    escape: true,
                };
                m.set_focus_lock_filter(id, filter);
            });
            self.pointer(ui, &response);
            self.wheel(ui, &response);
            // The crop may have changed.
            self.layout(canvas, ppp);
        }
        self.sync_text(ui, id);
        self.update_picture(ui);
        let painter = ui.painter_at(canvas);
        if !self.picture.is_ready() {
            return self.placeholder(ui, &painter);
        }
        let screen = self.screen(canvas, ppp);
        self.screen = screen;
        self.paint(ui, &painter, &screen);
        self.text_box(ui, &screen);
        self.context_menu(&response);
        let by_key = [FocusDirection::Next, FocusDirection::Previous];
        let via = ui.memory(|m| m.focused_via());
        if response.has_focus() && via.is_some_and(|v| by_key.contains(&v)) {
            let line = Stroke::new(2.0, tint(colors(ui).accent));
            painter.rect_stroke(canvas, 0.0, line, StrokeKind::Inside);
        }
    }

    fn describe(&self) -> String {
        let count = self.document().annotations.len();
        let shapes = if count == 1 { "shape" } else { "shapes" };
        let chosen = self.session.kind();
        match chosen.filter(|_| self.session.selected().is_some()) {
            // First, because it is what changed.
            Some(kind) => format!("Selected: {}. Picture with {count} {shapes}.", kind.noun()),
            None => format!(
                "Picture with {count} {shapes}. {} tool.",
                self.tool().label()
            ),
        }
    }

    fn layout(&mut self, canvas: Rect, ppp: f32) {
        // While cropping, all of the picture is visible.
        let target = match self.tool() {
            Tool::Crop => self.session.whole(),
            _ => self.session.frame(),
        };
        let size = canvas.size() * ppp;
        self.view.layout(size.x, size.y, target);
    }

    fn screen(&self, canvas: Rect, ppp: f32) -> Screen {
        Screen {
            canvas,
            view: self.view,
            ppp,
        }
    }

    fn update_picture(&mut self, ui: &Ui) {
        let scale = self.view.scale();
        let foreign = self.text.as_ref().is_some_and(|t| t.foreign);
        let typing = self.session.typing().filter(|_| !foreign);
        let cover = self.session.dragged_cover().map(|c| c.0);
        match typing.map(|a| a.id).or(cover) {
            // The text field or `paint` draws this one.
            Some(id) => {
                let mut rest = self.document().clone();
                rest.annotations.retain(|a| a.id != id);
                self.picture.update(ui.ctx(), &rest, scale);
            }
            None => self
                .picture
                .update(ui.ctx(), self.session.document(), scale),
        }
    }

    fn placeholder(&self, ui: &Ui, painter: &Painter) {
        let p = colors(ui);
        let middle = painter.clip_rect().center();
        let (icon, text) = if self.picture.has_failed() {
            let text = "The picture could not be shown. Your capture is safe.";
            (Icon::Shared(spyglass_ui_model::icons::Icon::Warning), text)
        } else {
            let icon = Icon::Shared(spyglass_ui_model::icons::Icon::Working);
            (icon, "Opening the picture")
        };
        let area = Rect::from_center_size(middle - vec2(0.0, 18.0), Vec2::splat(24.0));
        icons::paint(painter, area, icon, p);
        let font = FontId::proportional(14.0);
        painter.text(
            middle + vec2(0.0, 4.0),
            Align2::CENTER_TOP,
            text,
            font,
            tint(p.muted),
        );
    }

    /// Reads every event, because a fast pen stroke has several positions per frame.
    fn pointer(&mut self, ui: &Ui, response: &Response) {
        let canvas = response.rect;
        let ppp = ui.pixels_per_point();
        let over = response.contains_pointer() && !Popup::is_any_open(ui.ctx());
        let space = response.has_focus() && ui.input(|i| i.key_down(Key::Space));
        let events = ui.input(|i| i.events.clone());
        for event in events {
            let screen = self.screen(canvas, ppp);
            let reach = REACH / screen.points();
            match event {
                Event::PointerButton {
                    pos,
                    button,
                    pressed: true,
                    ..
                } if over => {
                    let on_text = self.text.as_ref().is_some_and(|t| t.area.contains(pos));
                    match button {
                        PointerButton::Middle => self.grab = Some(Grab::Pan(pos)),
                        _ if on_text => {}
                        PointerButton::Primary if space => self.grab = Some(Grab::Pan(pos)),
                        PointerButton::Primary => self.press(pos, &screen, reach),
                        PointerButton::Secondary => {
                            self.session.pick(screen.image(pos), reach);
                        }
                        _ => {}
                    }
                }
                Event::PointerButton { pressed: false, .. } | Event::WindowFocused(false) => {
                    if self.grab.take() == Some(Grab::Session) {
                        self.session.release();
                    }
                }
                Event::PointerMoved(pos) => match self.grab {
                    Some(Grab::Session) => {
                        let straight = ui.input(|i| i.modifiers.shift);
                        self.session.drag(screen.image(pos), straight);
                    }
                    Some(Grab::Pan(from)) => {
                        let by = (pos - from) * ppp;
                        self.view.pan(by.x, by.y);
                        self.grab = Some(Grab::Pan(pos));
                    }
                    None => {}
                },
                _ => continue,
            }
            ui.ctx().request_repaint();
        }
        let screen = self.screen(canvas, ppp);
        let reach = REACH / screen.points();
        if response.double_clicked() && self.text.is_none() {
            if let Some(pos) = response.interact_pointer_pos() {
                self.session.edit_text_at(screen.image(pos), reach);
            }
        }
        if let Some(pos) = response.hover_pos().filter(|_| over) {
            ui.set_cursor_icon(self.cursor(screen.image(pos), reach, space));
        }
    }

    fn press(&mut self, pos: Pos2, screen: &Screen, reach: f32) {
        // This click only ends the typing. The next one starts a new text.
        if self.session.typing().is_some() {
            self.session.finish_text();
            if self.tool() == Tool::Text {
                return;
            }
        }
        self.grab = Some(if self.session.press(screen.image(pos), reach) {
            Grab::Session
        } else {
            Grab::Pan(pos)
        });
    }

    fn wheel(&mut self, ui: &Ui, response: &Response) {
        if !response.contains_pointer() || Popup::is_any_open(ui.ctx()) {
            return;
        }
        let ppp = ui.pixels_per_point();
        let (zoom, scroll, pos) = ui.input(|i| {
            (
                i.zoom_delta(),
                i.smooth_scroll_delta(),
                i.pointer.hover_pos(),
            )
        });
        if zoom != 1.0 {
            let anchor = pos.map(|pos| {
                let at = (pos - response.rect.min) * ppp;
                Point { x: at.x, y: at.y }
            });
            self.view.zoom_to(self.view.scale() * zoom, anchor);
        } else if scroll != Vec2::ZERO {
            self.view.pan(scroll.x * ppp, scroll.y * ppp);
        }
    }

    fn cursor(&self, at: Point, reach: f32, space: bool) -> CursorIcon {
        match self.grab {
            Some(Grab::Pan(_)) => return CursorIcon::Grabbing,
            None if space => return CursorIcon::Grab,
            _ => {}
        }
        match self.session.aim(at, reach) {
            Aim::Draw => CursorIcon::Crosshair,
            Aim::Write => CursorIcon::Text,
            Aim::Move => CursorIcon::Move,
            Aim::Pick => CursorIcon::PointingHand,
            Aim::Nothing if !self.view.is_fit() => CursorIcon::Grab,
            Aim::Nothing => CursorIcon::Default,
            Aim::Resize(handle) => match handle {
                Handle::Start | Handle::End => CursorIcon::Crosshair,
                Handle::TopLeft | Handle::BottomRight => CursorIcon::ResizeNwSe,
                Handle::TopRight | Handle::BottomLeft => CursorIcon::ResizeNeSw,
                Handle::Top | Handle::Bottom => CursorIcon::ResizeVertical,
                Handle::Left | Handle::Right => CursorIcon::ResizeHorizontal,
            },
        }
    }

    fn paint(&self, ui: &Ui, painter: &Painter, screen: &Screen) {
        let cropping = self.tool() == Tool::Crop;
        let frame = screen.area(self.session.frame());
        let ppp = screen.ppp;
        let origin = self.view.origin();
        let clip = if cropping {
            screen.canvas
        } else {
            frame.intersect(screen.canvas)
        };
        self.picture.paint(
            &painter.with_clip_rect(clip),
            screen.canvas.min.x * ppp + origin.x,
            screen.canvas.min.y * ppp + origin.y,
            self.view.scale(),
        );
        if let Some((_, area, cover, color)) = self.session.dragged_cover() {
            let fill = match cover {
                Cover::Solid => ink([color[0], color[1], color[2], 255]),
                _ => Color32::from_rgba_unmultiplied(128, 137, 150, 200),
            };
            let clipped = painter.with_clip_rect(clip);
            clipped.rect_filled(screen.area(area), 0.0, fill);
        }
        let p = colors(ui);
        if cropping {
            return self.paint_crop(painter, screen, frame);
        }
        let line = Stroke::new(1.0, tint(p.border));
        painter.rect_stroke(frame, 0.0, line, StrokeKind::Outside);
        if self.text.is_some() {
            return;
        }
        let reach = REACH / screen.points();
        if let Some((min, max)) = self.session.outline(reach) {
            let r = Rect::from_min_max(screen.pos(min), screen.pos(max));
            let corners = [
                r.left_top(),
                r.right_top(),
                r.right_bottom(),
                r.left_bottom(),
                r.left_top(),
            ];
            // White below the dashes, so they show on every picture.
            painter.add(Paint::line(
                corners.to_vec(),
                Stroke::new(1.5, Color32::WHITE),
            ));
            let accent = Stroke::new(1.5, HANDLE);
            painter.extend(Paint::dashed_line(&corners, accent, 5.0, 4.0));
        }
        let radius = if self.session.is_small(reach) {
            4.0
        } else {
            5.0
        };
        for (_, at) in self.session.handles(reach) {
            let at = screen.pos(at);
            painter.circle_filled(at, radius + 1.5, Color32::from_black_alpha(50));
            painter.circle(at, radius, Color32::WHITE, Stroke::new(2.0, HANDLE));
        }
    }

    fn paint_crop(&self, painter: &Painter, screen: &Screen, frame: Rect) {
        let all = screen.area(self.session.whole());
        let dim = Color32::from_black_alpha(165);
        for part in [
            Rect::from_min_max(all.min, pos2(all.right(), frame.top())),
            Rect::from_min_max(pos2(all.left(), frame.bottom()), all.max),
            Rect::from_min_max(
                pos2(all.left(), frame.top()),
                pos2(frame.left(), frame.bottom()),
            ),
            Rect::from_min_max(
                pos2(frame.right(), frame.top()),
                pos2(all.right(), frame.bottom()),
            ),
        ] {
            if part.is_positive() {
                painter.rect_filled(part, 0.0, dim);
            }
        }
        painter.rect_stroke(
            frame,
            0.0,
            Stroke::new(3.0, Color32::from_black_alpha(110)),
            StrokeKind::Middle,
        );
        let white = Stroke::new(1.5, Color32::WHITE);
        painter.rect_stroke(frame, 0.0, white, StrokeKind::Middle);
        if self.grab == Some(Grab::Session) {
            let thin = Stroke::new(1.0, Color32::from_white_alpha(130));
            for part in [1.0 / 3.0, 2.0 / 3.0] {
                painter.vline(frame.left() + frame.width() * part, frame.y_range(), thin);
                painter.hline(frame.x_range(), frame.top() + frame.height() * part, thin);
            }
        }
        for (handle, _) in edit::handles(&as_box(self.session.frame())) {
            for (width, color) in [(6.5, HANDLE), (3.5, Color32::WHITE)] {
                bracket(painter, frame, handle, Stroke::new(width, color));
            }
        }
    }

    fn context_menu(&mut self, response: &Response) {
        let useful = self.session.selected().is_some() || self.session.can_paste();
        if useful {
            response.context_menu(|ui| self.shape_menu(ui));
        }
    }
}

/// The same in light and dark, because it lies on the picture.
const HANDLE: Color32 = Color32::from_rgb(0, 125, 137);

/// The thick marks at the corners and sides of the crop.
fn bracket(painter: &Painter, r: Rect, handle: Handle, pen: Stroke) {
    let long = 18.0f32.min(r.width() / 3.0).min(r.height() / 3.0).max(4.0);
    let grow = (pen.width - 3.5) / 2.0;
    let (along, half) = (long + grow, long / 2.0 + grow);
    let corner = |at: Pos2, x: f32, y: f32| {
        let from = at - vec2(pen.width / 2.0 * x, 0.0);
        painter.line_segment([from, at + vec2(along * x, 0.0)], pen);
        painter.line_segment([at, at + vec2(0.0, along * y)], pen);
    };
    match handle {
        Handle::TopLeft => corner(r.left_top(), 1.0, 1.0),
        Handle::TopRight => corner(r.right_top(), -1.0, 1.0),
        Handle::BottomRight => corner(r.right_bottom(), -1.0, -1.0),
        Handle::BottomLeft => corner(r.left_bottom(), 1.0, -1.0),
        Handle::Top | Handle::Bottom => {
            let at = if handle == Handle::Top {
                r.center_top()
            } else {
                r.center_bottom()
            };
            painter.line_segment([at - vec2(half, 0.0), at + vec2(half, 0.0)], pen);
        }
        Handle::Left | Handle::Right => {
            let at = if handle == Handle::Left {
                r.left_center()
            } else {
                r.right_center()
            };
            painter.line_segment([at - vec2(0.0, half), at + vec2(0.0, half)], pen);
        }
        Handle::Start | Handle::End => {}
    }
}
