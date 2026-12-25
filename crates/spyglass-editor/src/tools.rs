//! The tools, and the settings that each kind of shape has.
use spyglass_core::document::{Color, Shape};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tool {
    Select,
    Arrow,
    Box,
    Text,
    Step,
    Highlight,
    Hide,
    Pen,
    Crop,
    Line,
    Ellipse,
}

impl Tool {
    /// In the order of the tool row.
    pub const MAIN: [Tool; 9] = [
        Tool::Select,
        Tool::Arrow,
        Tool::Box,
        Tool::Text,
        Tool::Step,
        Tool::Highlight,
        Tool::Hide,
        Tool::Pen,
        Tool::Crop,
    ];
    /// Under "More shapes".
    pub const MORE: [Tool; 2] = [Tool::Line, Tool::Ellipse];

    pub fn all() -> impl Iterator<Item = Tool> {
        Self::MAIN.into_iter().chain(Self::MORE)
    }

    pub fn label(self) -> &'static str {
        match self {
            Tool::Select => "Select",
            Tool::Arrow => "Arrow",
            Tool::Box => "Box",
            Tool::Text => "Text",
            Tool::Step => "Step",
            Tool::Highlight => "Highlight",
            Tool::Hide => "Hide",
            Tool::Pen => "Pen",
            Tool::Crop => "Crop",
            Tool::Line => "Line",
            Tool::Ellipse => "Ellipse",
        }
    }

    pub fn key(self) -> char {
        match self {
            Tool::Select => 'V',
            Tool::Arrow => 'A',
            Tool::Box => 'B',
            Tool::Text => 'T',
            Tool::Step => 'S',
            Tool::Highlight => 'H',
            Tool::Hide => 'X',
            Tool::Pen => 'P',
            Tool::Crop => 'C',
            Tool::Line => 'L',
            Tool::Ellipse => 'E',
        }
    }

    /// What to do with the tool, for the tooltip and the empty options bar.
    pub fn hint(self) -> &'static str {
        match self {
            Tool::Select => "Click a shape to change it, or choose a tool to draw.",
            Tool::Arrow => "Drag to point at something.",
            Tool::Box => "Drag to draw a box around something.",
            Tool::Text => "Click where the text must start, then type.",
            Tool::Step => "Click to place numbers 1, 2, 3.",
            Tool::Highlight => "Drag over words to mark them.",
            Tool::Hide => "Drag over anything that others must not see.",
            Tool::Pen => "Drag to draw freely.",
            Tool::Crop => "Drag the edges, or drag a new area.",
            Tool::Line => "Drag to draw a line.",
            Tool::Ellipse => "Drag to draw an ellipse around something.",
        }
    }

    /// The kind of shape that the tool makes.
    pub fn kind(self) -> Option<Kind> {
        Some(match self {
            Tool::Select | Tool::Crop => return None,
            Tool::Arrow => Kind::Arrow,
            Tool::Box => Kind::Box,
            Tool::Text => Kind::Text,
            Tool::Step => Kind::Step,
            Tool::Highlight => Kind::Highlight,
            Tool::Hide => Kind::Hide,
            Tool::Pen => Kind::Pen,
            Tool::Line => Kind::Line,
            Tool::Ellipse => Kind::Ellipse,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Arrow,
    Line,
    Box,
    Ellipse,
    Pen,
    Highlight,
    Text,
    Step,
    Hide,
}

impl Kind {
    pub fn of(shape: &Shape) -> Self {
        match shape {
            Shape::Arrow { .. } => Kind::Arrow,
            Shape::Line { .. } => Kind::Line,
            Shape::Box { .. } => Kind::Box,
            Shape::Ellipse { .. } => Kind::Ellipse,
            Shape::Pen { .. } => Kind::Pen,
            Shape::Highlight { .. } => Kind::Highlight,
            Shape::Text { .. } => Kind::Text,
            Shape::Step { .. } => Kind::Step,
            Shape::Redact { .. } => Kind::Hide,
        }
    }

    /// As in "Delete arrow".
    pub fn noun(self) -> &'static str {
        match self {
            Kind::Arrow => "arrow",
            Kind::Line => "line",
            Kind::Box => "box",
            Kind::Ellipse => "ellipse",
            Kind::Pen => "drawing",
            Kind::Highlight => "highlight",
            Kind::Text => "text",
            Kind::Step => "step",
            Kind::Hide => "hidden area",
        }
    }

    pub fn has_width(self) -> bool {
        matches!(
            self,
            Kind::Arrow | Kind::Line | Kind::Box | Kind::Ellipse | Kind::Pen
        )
    }

    pub fn has_fill(self) -> bool {
        matches!(self, Kind::Box | Kind::Ellipse)
    }

    pub fn colors(self) -> &'static [(&'static str, Color)] {
        match self {
            Kind::Highlight => &MARKERS,
            Kind::Hide => &COVERS,
            _ => &COLORS,
        }
    }
}

pub const COLORS: [(&str, Color); 8] = [
    ("Red", [226, 48, 62, 255]),
    ("Orange", [245, 130, 32, 255]),
    ("Yellow", [255, 212, 38, 255]),
    ("Green", [34, 160, 84, 255]),
    ("Blue", [37, 99, 235, 255]),
    ("Purple", [139, 63, 199, 255]),
    ("Black", [17, 24, 39, 255]),
    ("White", [255, 255, 255, 255]),
];

/// A marker needs light colours, or the words under it cannot be read.
pub const MARKERS: [(&str, Color); 6] = [
    ("Yellow", [255, 221, 51, 255]),
    ("Green", [134, 239, 120, 255]),
    ("Blue", [120, 210, 255, 255]),
    ("Pink", [255, 158, 205, 255]),
    ("Orange", [255, 184, 92, 255]),
    ("Purple", [206, 170, 255, 255]),
];

pub const COVERS: [(&str, Color); 4] = [
    ("Black", [0, 0, 0, 255]),
    ("Dark blue", [22, 37, 61, 255]),
    ("Grey", [128, 137, 150, 255]),
    ("White", [255, 255, 255, 255]),
];

/// Sizes in image pixels, thin to thick. They grow with the picture, so a line looks the same on
/// a small part of the screen and on a whole 4K screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sizes {
    pub widths: [f32; 3],
    pub steps: [f32; 3],
    pub texts: [f32; 4],
    /// The scale behind them, for other distances.
    pub unit: f32,
}

pub const WIDTH_NAMES: [&str; 3] = ["Thin", "Medium", "Thick"];
pub const STEP_NAMES: [&str; 3] = ["Small", "Medium", "Large"];
pub const TEXT_NAMES: [&str; 4] = ["Small", "Medium", "Large", "Very large"];

impl Sizes {
    pub fn new(width: u32, height: u32) -> Self {
        // The area, because a scrolling capture is very long but not wide.
        let unit = ((width as f32 * height as f32).sqrt() / 1200.0).clamp(0.75, 2.5);
        let scaled = |v: f32| (v * unit * 2.0).round() / 2.0;
        Self {
            widths: [2.5, 5.0, 10.0].map(scaled),
            steps: [14.0, 20.0, 30.0].map(scaled),
            texts: [16.0, 24.0, 36.0, 56.0].map(scaled),
            unit,
        }
    }
}

/// The offered size that is closest, for showing which one is chosen.
pub fn nearest(sizes: &[f32], size: f32) -> Option<usize> {
    (0..sizes.len()).min_by(|a, b| {
        (sizes[*a] - size)
            .abs()
            .total_cmp(&(sizes[*b] - size).abs())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_and_labels_are_unique() {
        let all: Vec<_> = Tool::all().collect();
        for (i, a) in all.iter().enumerate() {
            for b in &all[i + 1..] {
                assert_ne!(a.key(), b.key());
                assert_ne!(a.label(), b.label());
            }
        }
    }

    #[test]
    fn sizes_grow_with_the_picture_within_limits() {
        let sizes = |w, h| Sizes::new(w, h).widths[1];
        assert!(sizes(200, 100) >= 3.5);
        assert!(sizes(3840, 2160) > sizes(1200, 900));
        assert_eq!(sizes(20_000, 20_000), 12.5);
        assert_eq!(nearest(&[2.0, 5.0, 10.0], 6.0), Some(1));
        assert_eq!(nearest(&[], 6.0), None);
    }
}
