//! Zoom and pan. All positions are physical pixels inside the canvas; 100% shows one image pixel
//! on one screen pixel.
use spyglass_core::{Point, Rect};

const STEPS: [f32; 14] = [
    0.1, 0.25, 0.33, 0.5, 0.67, 0.75, 1.0, 1.5, 2.0, 3.0, 4.0, 6.0, 8.0, 16.0,
];
const SMALLEST: f32 = 0.02;
const LARGEST: f32 = 16.0;
/// Space around the picture, so handles at its edge can be reached.
const MARGIN: f32 = 18.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    /// Follows the size of the window until the user zooms.
    fit: bool,
    scale: f32,
    /// Where the top left corner of the image is, with fractions, so slow panning adds up.
    origin: Point,
    canvas: (f32, f32),
    /// The part of the image to show: all of it, or the crop.
    target: Rect,
}

impl Default for View {
    fn default() -> Self {
        Self {
            fit: true,
            scale: 1.0,
            origin: Point::default(),
            canvas: (1.0, 1.0),
            target: Rect::new(0, 0, 1, 1),
        }
    }
}

impl View {
    /// Call it for every frame, before anything else.
    pub fn layout(&mut self, width: f32, height: f32, target: Rect) {
        self.canvas = (width.max(1.0), height.max(1.0));
        self.target = target;
        if self.fit {
            let room = |space: f32, size: u32| (space - 2.0 * MARGIN).max(1.0) / size.max(1) as f32;
            let fit = room(self.canvas.0, target.width).min(room(self.canvas.1, target.height));
            self.scale = fit.clamp(SMALLEST, 1.0);
        }
        self.settle();
    }

    pub fn scale(&self) -> f32 {
        self.scale
    }

    pub fn is_fit(&self) -> bool {
        self.fit
    }

    /// On whole pixels, or text in the picture is blurred.
    pub fn origin(&self) -> Point {
        Point {
            x: self.origin.x.round(),
            y: self.origin.y.round(),
        }
    }

    pub fn to_image(self, at: Point) -> Point {
        Point {
            x: (at.x - self.origin().x) / self.scale,
            y: (at.y - self.origin().y) / self.scale,
        }
    }

    pub fn to_canvas(self, at: Point) -> Point {
        Point {
            x: self.origin().x + at.x * self.scale,
            y: self.origin().y + at.y * self.scale,
        }
    }

    /// The image position in the middle of the canvas.
    pub fn center(&self) -> Point {
        self.to_image(self.middle())
    }

    pub fn zoom_to_fit(&mut self) {
        self.fit = true;
        self.layout(self.canvas.0, self.canvas.1, self.target);
    }

    /// Keeps the image position under `anchor` in place.
    pub fn zoom_to(&mut self, scale: f32, anchor: Option<Point>) {
        let anchor = anchor.unwrap_or(self.middle());
        let held = self.to_image(anchor);
        self.fit = false;
        self.scale = if scale.is_finite() {
            scale.clamp(SMALLEST, LARGEST)
        } else {
            1.0
        };
        self.origin = Point {
            x: anchor.x - held.x * self.scale,
            y: anchor.y - held.y * self.scale,
        };
        self.settle();
    }

    /// To the next round percentage.
    pub fn step(&mut self, larger: bool) {
        let now = self.scale;
        let next = if larger {
            STEPS.into_iter().find(|s| *s > now * 1.01)
        } else {
            STEPS.into_iter().rev().find(|s| *s < now * 0.99)
        };
        if let Some(next) = next {
            self.zoom_to(next, None);
        }
    }

    pub fn pan(&mut self, dx: f32, dy: f32) {
        if self.fit {
            return; // Everything is visible.
        }
        self.origin.x += dx;
        self.origin.y += dy;
        self.settle();
    }

    fn middle(&self) -> Point {
        Point {
            x: self.canvas.0 / 2.0,
            y: self.canvas.1 / 2.0,
        }
    }

    /// Centres a small picture, and keeps a large one from sliding out of view.
    fn settle(&mut self) {
        let axis = |origin: f32, space: f32, start: i32, size: u32| {
            let (start, size) = (start as f32 * self.scale, size as f32 * self.scale);
            if size + 2.0 * MARGIN <= space {
                (space - size) / 2.0 - start
            } else {
                origin.clamp(space - MARGIN - size - start, MARGIN - start)
            }
        };
        let t = self.target;
        self.origin = Point {
            x: axis(self.origin.x, self.canvas.0, t.x, t.width),
            y: axis(self.origin.y, self.canvas.1, t.y, t.height),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(w: f32, h: f32, image: Rect) -> View {
        let mut v = View::default();
        v.layout(w, h, image);
        v
    }

    fn near(a: Point, b: Point, by: f32) -> bool {
        (a.x - b.x).abs() <= by && (a.y - b.y).abs() <= by
    }

    #[test]
    fn a_large_picture_fits_and_a_small_one_is_not_enlarged() {
        let mut v = view(836.0, 536.0, Rect::new(0, 0, 1600, 900));
        assert_eq!(v.scale(), 0.5);
        assert_eq!(v.origin(), Point { x: 18.0, y: 43.0 });
        v.layout(436.0, 536.0, Rect::new(0, 0, 1600, 900));
        assert_eq!(v.scale(), 0.25, "it follows the window");
        let v = view(800.0, 500.0, Rect::new(0, 0, 100, 60));
        assert_eq!((v.scale(), v.origin()), (1.0, Point { x: 350.0, y: 220.0 }));
    }

    #[test]
    fn a_crop_is_centred_by_itself() {
        let v = view(400.0, 400.0, Rect::new(1000, 500, 100, 100));
        let middle = v.to_canvas(Point {
            x: 1050.0,
            y: 550.0,
        });
        assert_eq!(middle, Point { x: 200.0, y: 200.0 });
    }

    #[test]
    fn zoom_keeps_the_point_under_the_pointer() {
        let mut v = view(800.0, 600.0, Rect::new(0, 0, 4000, 3000));
        let pointer = Point { x: 300.0, y: 260.0 };
        let held = v.to_image(pointer);
        for _ in 0..12 {
            v.zoom_to(v.scale() * 1.2, Some(pointer));
            assert!(near(v.to_canvas(held), pointer, 8.0));
        }
        assert!(!v.is_fit());
        v.zoom_to_fit();
        assert!(v.is_fit() && v.scale() < 0.2);
    }

    #[test]
    fn panning_stops_at_the_edges() {
        let mut v = view(400.0, 300.0, Rect::new(0, 0, 1000, 1000));
        v.zoom_to(1.0, None);
        v.pan(5000.0, 0.0);
        assert_eq!(v.origin().x, MARGIN);
        v.pan(-9000.0, -9000.0);
        assert_eq!(v.to_canvas(Point { x: 1000.0, y: 0.0 }).x, 400.0 - MARGIN);
        assert_eq!(v.to_canvas(Point { x: 0.0, y: 1000.0 }).y, 300.0 - MARGIN);
    }

    #[test]
    fn slow_panning_adds_up() {
        let mut v = view(400.0, 300.0, Rect::new(0, 0, 1000, 1000));
        v.zoom_to(1.0, None);
        let before = v.origin();
        (0..40).for_each(|_| v.pan(0.25, -0.25));
        let after = v.origin();
        assert_eq!((after.x - before.x, after.y - before.y), (10.0, -10.0));
    }

    #[test]
    fn steps_are_round_and_limited() {
        let mut v = view(400.0, 300.0, Rect::new(0, 0, 1000, 1000));
        v.step(true);
        assert_eq!(v.scale(), 0.33);
        for _ in 0..30 {
            v.step(true);
        }
        assert_eq!(v.scale(), 16.0);
        for _ in 0..30 {
            v.step(false);
        }
        assert_eq!(v.scale(), 0.1);
        v.zoom_to(f32::NAN, None);
        assert_eq!(v.scale(), 1.0);
    }
}
