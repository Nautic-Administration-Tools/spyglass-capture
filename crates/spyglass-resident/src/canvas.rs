//! Draws shapes, icons and text into a transparent picture. Positions are points; the canvas
//! turns them into pixels of its monitor.
use crate::text::{Fonts, Weight};
use spyglass_ui_model::{
    icons::{self, Icon, Shape},
    palette::{Palette, Rgb},
};
use tiny_skia::{FillRule, LineCap, LineJoin, Paint, Path, PathBuilder, Pixmap, Stroke, Transform};

/// x, y, width and height in points.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Area {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Area {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }
    pub fn right(&self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
    pub fn middle(&self) -> f32 {
        self.y + self.h / 2.0
    }
    pub fn shrink(&self, by: f32) -> Self {
        Self::new(
            self.x + by,
            self.y + by,
            self.w - 2.0 * by,
            self.h - 2.0 * by,
        )
    }
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && y >= self.y && x < self.right() && y < self.bottom()
    }
}

pub struct Canvas<'a> {
    pub pixmap: Pixmap,
    pub scale: f32,
    pub fonts: &'a Fonts,
}

impl<'a> Canvas<'a> {
    pub fn new(width: f32, height: f32, scale: f32, fonts: &'a Fonts) -> Self {
        let pixels = |v: f32| ((v * scale).round() as u32).max(1);
        let pixmap = Pixmap::new(pixels(width), pixels(height)).expect("a small, positive size");
        Self {
            pixmap,
            scale,
            fonts,
        }
    }

    /// Whole pixels keep straight edges sharp at 125% and 150%.
    fn snap(&self, v: f32) -> f32 {
        (v * self.scale).round()
    }

    pub fn fill(&mut self, area: Area, radius: f32, color: Rgb) {
        self.fill_alpha(area, radius, color, 255);
    }

    pub fn fill_alpha(&mut self, area: Area, radius: f32, color: Rgb, alpha: u8) {
        let (l, t) = (self.snap(area.x), self.snap(area.y));
        let (r, b) = (self.snap(area.right()), self.snap(area.bottom()));
        if let Some(path) = rounded(l, t, r - l, b - t, radius * self.scale) {
            let rule = FillRule::Winding;
            self.pixmap.fill_path(
                &path,
                &paint(color, alpha),
                rule,
                Transform::identity(),
                None,
            );
        }
    }

    /// A line inside the edge.
    pub fn outline(&mut self, area: Area, radius: f32, width: f32, color: Rgb) {
        let width = (width * self.scale).round().max(1.0);
        let (l, t) = (self.snap(area.x), self.snap(area.y));
        let (r, b) = (self.snap(area.right()), self.snap(area.bottom()));
        let half = width / 2.0;
        let radius = (radius * self.scale - half).max(0.0);
        if let Some(path) = rounded(l + half, t + half, r - l - width, b - t - width, radius) {
            self.stroke(&path, width, color);
        }
    }

    fn stroke(&mut self, path: &Path, width: f32, color: Rgb) {
        let stroke = Stroke {
            width,
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            ..Stroke::default()
        };
        self.pixmap.stroke_path(
            path,
            &paint(color, 255),
            &stroke,
            Transform::identity(),
            None,
        );
    }

    pub fn polygon(&mut self, points: &[(f32, f32)], color: Rgb) {
        if let Some(path) = self.path(points, true) {
            let (paint, rule) = (paint(color, 255), FillRule::Winding);
            self.pixmap
                .fill_path(&path, &paint, rule, Transform::identity(), None);
        }
    }

    pub fn polyline(&mut self, points: &[(f32, f32)], width: f32, color: Rgb) {
        if let Some(path) = self.path(points, false) {
            self.stroke(&path, width * self.scale, color);
        }
    }

    fn path(&self, points: &[(f32, f32)], closed: bool) -> Option<Path> {
        let mut path = PathBuilder::new();
        for (i, (x, y)) in points.iter().enumerate() {
            match i {
                0 => path.move_to(x * self.scale, y * self.scale),
                _ => path.line_to(x * self.scale, y * self.scale),
            }
        }
        if closed {
            path.close();
        }
        path.finish()
    }

    /// In the icon's own colour.
    pub fn icon(&mut self, area: Area, icon: Icon, palette: &Palette) {
        self.icon_in(area, icon, icons::colour(icon, palette));
    }

    pub fn icon_in(&mut self, area: Area, icon: Icon, color: Rgb) {
        let unit = area.w * self.scale / 16.0;
        let (ox, oy) = (self.snap(area.x), self.snap(area.y));
        let line = |points: &[(f32, f32)], closed: bool| {
            let mut path = PathBuilder::new();
            for (i, (x, y)) in points.iter().enumerate() {
                let (x, y) = (ox + x * unit, oy + y * unit);
                match i {
                    0 => path.move_to(x, y),
                    _ => path.line_to(x, y),
                }
            }
            if closed {
                path.close();
            }
            path.finish()
        };
        for shape in icons::shapes(icon) {
            let (path, width) = match shape {
                Shape::Line {
                    points,
                    width,
                    closed,
                } => (line(&points, closed), Some(width)),
                Shape::Fill { points } => (line(&points, true), None),
                Shape::Block {
                    area: [x, y, w, h],
                    radius,
                } => {
                    let (x, y) = (ox + x * unit, oy + y * unit);
                    (rounded(x, y, w * unit, h * unit, radius * unit), None)
                }
                Shape::Frame {
                    area: [x, y, w, h],
                    radius,
                    width,
                } => {
                    let (x, y) = (ox + x * unit, oy + y * unit);
                    (
                        rounded(x, y, w * unit, h * unit, radius * unit),
                        Some(width),
                    )
                }
                Shape::Dot { at: (x, y), radius } => (
                    PathBuilder::from_circle(ox + x * unit, oy + y * unit, radius * unit),
                    None,
                ),
                Shape::Ring {
                    at: (x, y),
                    radius,
                    width,
                } => {
                    let path =
                        PathBuilder::from_circle(ox + x * unit, oy + y * unit, radius * unit);
                    (path, Some(width))
                }
            };
            let Some(path) = path else { continue };
            match width {
                Some(width) => self.stroke(&path, width * unit, color),
                None => {
                    let (paint, rule) = (paint(color, 255), FillRule::Winding);
                    self.pixmap
                        .fill_path(&path, &paint, rule, Transform::identity(), None);
                }
            }
        }
    }

    pub fn text_width(&self, text: &str, size: f32, weight: Weight) -> f32 {
        self.fonts.width(text, size * self.scale, weight) / self.scale
    }

    pub fn text(&mut self, text: &str, x: f32, middle: f32, size: f32, weight: Weight, color: Rgb) {
        let s = self.scale;
        self.fonts.draw(
            &mut self.pixmap,
            text,
            x * s,
            middle * s,
            size * s,
            weight,
            color,
        );
    }

    pub fn text_centred(&mut self, text: &str, area: Area, size: f32, weight: Weight, color: Rgb) {
        let x = area.x + (area.w - self.text_width(text, size, weight)) / 2.0;
        self.text(text, x, area.middle(), size, weight, color);
    }

    /// A soft edge around a card. The caller leaves room for it.
    pub fn shadow(&mut self, card: Area, radius: f32, dark: bool) {
        let strength = if dark { 16 } else { 8 };
        for i in (1..=6).rev() {
            let grow = i as f32 * 1.4;
            let around = card.shrink(-grow);
            let around = Area {
                y: around.y + 1.5,
                ..around
            };
            self.fill_alpha(around, radius + grow, [0, 0, 0], strength);
        }
    }
}

fn paint(color: Rgb, alpha: u8) -> Paint<'static> {
    let mut paint = Paint {
        anti_alias: true,
        ..Paint::default()
    };
    paint.set_color_rgba8(color[0], color[1], color[2], alpha);
    paint
}

fn rounded(x: f32, y: f32, w: f32, h: f32, radius: f32) -> Option<Path> {
    if w <= 0.0 || h <= 0.0 {
        return None;
    }
    let r = radius.min(w / 2.0).min(h / 2.0);
    if r <= 0.0 {
        return Some(PathBuilder::from_rect(tiny_skia::Rect::from_xywh(
            x, y, w, h,
        )?));
    }
    // Distance of the control points that makes a cubic curve follow a quarter circle.
    let k = r * (1.0 - 0.552_285);
    let (right, bottom) = (x + w, y + h);
    let mut p = PathBuilder::new();
    p.move_to(x + r, y);
    p.line_to(right - r, y);
    p.cubic_to(right - k, y, right, y + k, right, y + r);
    p.line_to(right, bottom - r);
    p.cubic_to(right, bottom - k, right - k, bottom, right - r, bottom);
    p.line_to(x + r, bottom);
    p.cubic_to(x + k, bottom, x, bottom - k, x, bottom - r);
    p.line_to(x, y + r);
    p.cubic_to(x, y + k, x + k, y, x + r, y);
    p.close();
    p.finish()
}
