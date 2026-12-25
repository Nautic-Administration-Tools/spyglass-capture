//! Enlarged pixels around the pointer, with the colour and the position.
use super::{Overlay, View, CHIP, CHIP_MUTED, CHIP_TEXT, MARK};
use crate::{
    blit::Sprite,
    canvas::{Area, Canvas},
    text::Weight,
};
use spyglass_core::Rect;
use spyglass_ui_model::selection::Mode;
use tiny_skia::PremultipliedColorU8;

/// Pixels across. Odd, so one pixel is in the middle.
const PIXELS: i32 = 15;
const ZOOM: f32 = 8.0;
const WORDS: f32 = 40.0;
const EDGE: f32 = 2.0;

/// The pointer, when this monitor must show the magnifier.
pub fn wanted(overlay: &Overlay, monitor: usize) -> Option<(i32, i32)> {
    let s = &overlay.selector;
    let draws = matches!(s.mode(), Mode::Region | Mode::Text);
    let waiting = s.is_adjusting() && !s.is_dragging();
    let (x, y) = s.pointer()?;
    let here = overlay.views[monitor].area.contains(x, y);
    (draws && !waiting && here && !overlay.over_bar()).then_some((x, y))
}

/// One zoomed pixel in screen pixels. Whole, so all are equally large.
fn zoom(view: &View) -> i32 {
    (ZOOM * view.scale).round().max(1.0) as i32
}

/// Width and height in screen pixels.
fn size(view: &View) -> (i32, i32) {
    let across = PIXELS * zoom(view) + 2 * (EDGE * view.scale).round() as i32;
    (across, across + (WORDS * view.scale).round() as i32)
}

/// Beside the pointer, inside the screen, and off the selection when there is room.
pub fn place(view: &View, pointer: (i32, i32), bright: Option<Rect>) -> (i32, i32) {
    let (w, h) = size(view);
    let away = (22.0 * view.scale).round() as i32;
    let (x, y) = (pointer.0 - view.area.x, pointer.1 - view.area.y);
    let at = |right: bool, below: bool| {
        (
            if right { x + away } else { x - away - w },
            if below { y + away } else { y - away - h },
        )
    };
    let places = [
        at(true, true),
        at(false, true),
        at(true, false),
        at(false, false),
    ];
    let room = (view.area.width as i32 - 4, view.area.height as i32 - 4);
    let fits = |p: &&(i32, i32)| p.0 >= 4 && p.1 >= 4 && p.0 + w <= room.0 && p.1 + h <= room.1;
    let free = |p: &&(i32, i32)| {
        let area = Rect::new(p.0, p.1, w as u32, h as u32);
        bright.is_none_or(|b| b.intersect(&area).is_none())
    };
    places
        .iter()
        .find(|p| fits(p) && free(p))
        .or_else(|| places.iter().find(fits))
        .copied()
        .unwrap_or(places[0])
}

pub fn draw(overlay: &Overlay, view: &View, (x, y): (i32, i32), place: (i32, i32)) -> Sprite {
    let ((w, h), zoom) = (size(view), zoom(view));
    let scale = view.scale;
    let mut c = Canvas::new(w as f32 / scale, h as f32 / scale, scale, &overlay.fonts);
    let whole = Area::new(0.0, 0.0, w as f32 / scale, h as f32 / scale);
    c.fill(whole, 6.0, CHIP);

    let edge = (EDGE * scale).round() as i32;
    let half = PIXELS / 2;
    let width = c.pixmap.width() as i32;
    let pixels = c.pixmap.pixels_mut();
    let mut set = |px: i32, py: i32, [r, g, b]: [u8; 3]| {
        if let Some(color) = PremultipliedColorU8::from_rgba(r, g, b, 255) {
            pixels[(py * width + px) as usize] = color;
        }
    };
    for row in 0..PIXELS {
        for column in 0..PIXELS {
            // Outside the desktop there is nothing to show.
            let at = (x - half + column, y - half + row);
            let mut color = overlay.colour_at(at.0, at.1).unwrap_or(CHIP);
            if (row == half) != (column == half) {
                color = spyglass_ui_model::palette::mix(color, MARK, 0.4);
            }
            for dy in 0..zoom {
                for dx in 0..zoom {
                    set(edge + column * zoom + dx, edge + row * zoom + dy, color);
                }
            }
        }
    }
    // The middle pixel gets a white and a black line, so it shows on every picture.
    let line = (scale.round() as i32).max(1);
    for (grow, color) in [(2 * line, [0; 3]), (line, [255; 3])] {
        let from = edge + half * zoom - grow;
        let to = edge + (half + 1) * zoom + grow;
        for a in from..to {
            for b in from..to {
                let inner = grow - line;
                let (low, high) = (edge + half * zoom - inner, edge + (half + 1) * zoom + inner);
                if a < low || a >= high || b < low || b >= high {
                    set(a, b, color);
                }
            }
        }
    }

    let color = overlay.colour_at(x, y).unwrap_or_default();
    let base = (PIXELS * zoom + 2 * edge) as f32 / scale;
    let swatch = Area::new(8.0, base + 5.0, 12.0, 12.0);
    c.fill(swatch, 2.0, color);
    c.outline(swatch, 2.0, 1.0, CHIP_MUTED);
    let hex = format!("#{:02X}{:02X}{:02X}", color[0], color[1], color[2]);
    c.text(
        &hex,
        26.0,
        swatch.middle(),
        12.5,
        Weight::Semibold,
        CHIP_TEXT,
    );
    let position = format!("X {x}   Y {y}");
    c.text(
        &position,
        8.0,
        base + 27.0,
        11.5,
        Weight::Regular,
        CHIP_MUTED,
    );
    Sprite {
        x: place.0,
        y: place.1,
        pixmap: c.pixmap,
    }
}
