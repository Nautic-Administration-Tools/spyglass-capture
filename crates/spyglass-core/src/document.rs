//! An editable capture: the original image plus annotations. The original is never changed.
use crate::{Point, Rect};
use serde::{Deserialize, Serialize};

pub type Color = [u8; 4];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Style {
    pub color: Color,
    pub width: f32,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            color: [226, 48, 62, 255],
            width: 4.0,
        }
    }
}

/// How a redaction hides pixels. `Solid` is the default: the others can sometimes be reversed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Cover {
    #[default]
    Solid,
    Pixelate,
    Blur,
}

/// Coordinates are image pixels.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Shape {
    Arrow { from: Point, to: Point },
    Line { from: Point, to: Point },
    Box { area: Rect, filled: bool },
    Ellipse { area: Rect, filled: bool },
    Pen { points: Vec<Point> },
    Highlight { area: Rect },
    Text { at: Point, text: String, size: f32 },
    Step { at: Point, number: u32, radius: f32 },
    Redact { area: Rect, cover: Cover },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Annotation {
    pub id: u64,
    pub shape: Shape,
    pub style: Style,
}

/// Saved as JSON beside the original image.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Document {
    pub annotations: Vec<Annotation>,
    pub crop: Option<Rect>,
    pub next_id: u64,
}
