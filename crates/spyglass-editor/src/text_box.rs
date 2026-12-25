//! Typing in place. The text looks as it will in the finished picture.
use crate::{
    canvas::Screen,
    editor::Editor,
    widgets::{colors, ink, semibold, tint},
};
use egui::{
    epaint::TextShape,
    text::{LayoutJob, TextFormat},
    vec2, Color32, Id, Rect, Shape as Paint, Stroke, StrokeKind, TextBuffer, TextEdit, Ui,
    UiBuilder,
};
use spyglass_core::document::{Color, Shape};
use spyglass_ui_model::palette::palette;

/// The line height of the renderer.
const LINE: f32 = 1.25;
const HINT: &str = "Type here";

pub struct TextBox {
    pub id: Id,
    shape: u64,
    text: String,
    typed_at: f64,
    /// The interface font lacks some of the letters, so the renderer shows them instead.
    pub foreign: bool,
    /// On screen, to know which clicks belong to it.
    pub area: Rect,
}

impl Editor {
    /// Follows the session: opens and closes the field.
    pub(crate) fn sync_text(&mut self, ui: &Ui, canvas: Id) {
        let typing = self.session.typing();
        let Some((id, text)) = typing.and_then(|a| match &a.shape {
            Shape::Text { text, .. } => Some((a.id, text)),
            _ => None,
        }) else {
            self.text = None;
            return;
        };
        if self.text.as_ref().is_some_and(|t| t.shape == id) {
            return;
        }
        let field = canvas.with(("text", id));
        // The caret starts at the end.
        let mut state = egui::text_edit::TextEditState::default();
        let end = egui::text::CCursor::new(text.chars().count());
        state
            .cursor
            .set_char_range(Some(egui::text::CCursorRange::one(end)));
        state.store(ui.ctx(), field);
        ui.memory_mut(|m| m.request_focus(field));
        self.text = Some(TextBox {
            id: field,
            shape: id,
            text: text.clone(),
            typed_at: f64::NEG_INFINITY,
            foreign: false,
            area: Rect::NOTHING,
        });
    }

    pub(crate) fn text_box(&mut self, ui: &mut Ui, screen: &Screen) {
        let Some(field) = &mut self.text else { return };
        let Some(a) = self.session.typing() else {
            return;
        };
        let Shape::Text { at, size, .. } = &a.shape else {
            return;
        };
        let size = size * screen.points();
        let color = ink(a.style.color);
        let p = colors(ui);
        let font = semibold(ui, size);
        let known = |f: &mut egui::epaint::text::FontsView<'_>| {
            let mut letters = field.text.chars().filter(|c| !c.is_control());
            letters.all(|c| f.has_glyph(&font, c))
        };
        let foreign = !ui.fonts_mut(known);
        if field.foreign != foreign {
            field.foreign = foreign;
            ui.ctx().request_repaint();
        }
        let color = if foreign { Color32::TRANSPARENT } else { color };
        let mut layouter = |ui: &Ui, text: &dyn TextBuffer, _wrap: f32| {
            let format = TextFormat {
                font_id: font.clone(),
                color,
                line_height: Some(size * LINE),
                ..TextFormat::default()
            };
            let mut job = LayoutJob::single_section(text.as_str().to_owned(), format);
            job.wrap.max_width = f32::INFINITY;
            job.keep_trailing_whitespace = true;
            ui.fonts_mut(|f| f.layout_job(job))
        };
        let shown = if field.text.is_empty() {
            HINT
        } else {
            &field.text
        };
        let width = layouter(ui, &shown, 0.0).size().x + size * 0.6;
        let min = screen.pos(*at);
        let room = Rect::from_min_size(min, vec2(width, size * LINE));
        let mut inner = ui.new_child(
            UiBuilder::new().max_rect(Rect::from_min_size(min, room.size() + vec2(1.0, 10_000.0))),
        );
        inner.set_clip_rect(screen.canvas);
        // Added now, so they lie below the letters, and filled in when the text is known.
        let back = inner.painter().add(Paint::Noop);
        let edge = inner.painter().add(Paint::Noop);
        // On the veil, so for its colour and not for the theme.
        let on_veil = palette(is_light(a.style.color));
        let visuals = inner.visuals_mut();
        visuals.text_cursor.stroke = Stroke::new(2.0, tint(on_veil.accent));
        visuals.weak_text_color = Some(tint(on_veil.muted));
        let output = TextEdit::multiline(&mut field.text)
            .id(field.id)
            .frame(egui::Frame::NONE)
            .desired_width(room.width())
            .desired_rows(1)
            .hint_text(egui::RichText::new(HINT).font(font.clone()))
            .layouter(&mut layouter)
            .show(&mut inner);
        output.response.widget_info(|| {
            egui::WidgetInfo::text_edit(true, "", &field.text, "Text on the picture")
        });

        let area = output.response.rect.union(room).expand(4.0);
        field.area = area;
        // A light veil keeps the caret and the hint readable on any picture.
        let line = Stroke::new(1.5, tint(p.accent));
        // It would also cover letters that come from the renderer.
        let fill = if foreign {
            Color32::TRANSPARENT
        } else {
            veil(a.style.color)
        };
        inner.painter().set(
            back,
            Paint::Vec(vec![
                Paint::rect_filled(area, 3.0, fill),
                Paint::rect_stroke(area, 3.0, line, StrokeKind::Outside),
            ]),
        );
        let reach = (size * 0.075).max(1.0);
        let around = (0..8).map(|i| {
            let angle = i as f32 * std::f32::consts::FRAC_PI_4;
            let at = output.galley_pos + vec2(angle.cos(), angle.sin()) * reach;
            let shape = TextShape::new(at, output.galley.clone(), color);
            Paint::Text(shape.with_override_text_color(contrast(a.style.color)))
        });
        if !foreign {
            inner.painter().set(edge, Paint::Vec(around.collect()));
        }

        let caret = output.cursor_range.map(|range| {
            let caret = output.galley.pos_from_cursor(range.primary);
            caret.translate(output.galley_pos.to_vec2())
        });
        let typed = output.response.changed();
        let text = field.text.clone();
        let now = ui.input(|i| i.time);
        if typed {
            field.typed_at = now;
        }
        // For a moment, because zooming may still be on its way.
        let recent = now - field.typed_at < 0.25;
        if typed {
            self.session.set_text(&text);
        }
        if let Some(caret) = caret.filter(|_| recent) {
            self.follow(ui, screen, caret);
        }
    }

    /// Keeps the caret in view while typing in a picture that is zoomed in.
    fn follow(&mut self, ui: &Ui, screen: &Screen, caret: Rect) {
        let c = screen.canvas.shrink(12.0);
        let push =
            |low: f32, high: f32, from: f32, to: f32| (from - low).max(0.0) - (high - to).max(0.0);
        let dx = push(caret.left(), caret.right(), c.left(), c.right());
        let dy = push(caret.top(), caret.bottom(), c.top(), c.bottom());
        if dx != 0.0 || dy != 0.0 {
            let ppp = ui.pixels_per_point();
            self.view.pan(dx * ppp, dy * ppp);
            ui.ctx().request_repaint();
        }
    }
}

fn is_light([r, g, b, _]: Color) -> bool {
    let l = |v: u8| (f32::from(v) / 255.0).powf(2.2);
    0.2126 * l(r) + 0.7152 * l(g) + 0.0722 * l(b) > 0.36
}

/// The edge that the renderer draws around letters: navy or white.
fn contrast(color: Color) -> Color32 {
    if is_light(color) {
        Color32::from_rgb(16, 28, 46)
    } else {
        Color32::WHITE
    }
}

fn veil(color: Color) -> Color32 {
    contrast(color).gamma_multiply(0.85)
}
