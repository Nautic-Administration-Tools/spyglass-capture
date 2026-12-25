//! Converts between physical pixels of the virtual desktop and points of one overlay window.
use spyglass_core::Rect;

/// One overlay window. The scale follows from the real window size, so a monitor that reports
/// another scale than the window uses still lines up exactly.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScreenMap {
    pub area: Rect,
    pub scale: f32,
}

impl ScreenMap {
    pub fn new(area: Rect, width_in_points: f32) -> Self {
        let scale = if width_in_points > 0.0 {
            area.width as f32 / width_in_points
        } else {
            1.0
        };
        Self { area, scale }
    }

    /// The pixel under a point. Points outside the window give pixels on a neighbour monitor.
    pub fn to_pixel(&self, x: f32, y: f32) -> (i32, i32) {
        // The small addition keeps a point on a pixel edge from falling to the pixel before it.
        let axis = |v: f32| (v * self.scale + 0.01).floor() as i32;
        (self.area.x + axis(x), self.area.y + axis(y))
    }

    /// The top left corner of a pixel, in points of this window.
    pub fn to_points(&self, x: i32, y: i32) -> (f32, f32) {
        (
            (x - self.area.x) as f32 / self.scale,
            (y - self.area.y) as f32 / self.scale,
        )
    }
}
