//! The box with the webcam in a corner of the video. The camera delivers on a thread of its own,
//! and the box always shows its newest picture.
use spyglass_core::{
    video::{Corner, WebcamSize},
    Rect,
};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// The line around the box, so it stands out from any screen.
const LINE: [u8; 4] = [255, 255, 255, 255];

#[derive(Default)]
struct State {
    /// Top-down BGRA without padding.
    picture: Vec<u8>,
    size: (u32, u32),
    /// Goes up with each picture.
    number: u64,
    trouble: Option<String>,
}

/// Where the camera leaves its pictures. All copies are the same one.
#[derive(Clone, Default)]
pub struct Feed(Arc<Mutex<State>>);

impl Feed {
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// `fill` writes the whole picture, top-down BGRA.
    pub fn put(&self, size: (u32, u32), fill: impl FnOnce(&mut [u8])) {
        let mut state = self.state();
        state
            .picture
            .resize(size.0 as usize * size.1 as usize * 4, 0);
        fill(&mut state.picture);
        state.size = size;
        state.number += 1;
    }

    /// No more pictures come. `why` is one sentence without its full stop.
    pub fn fail(&self, why: String) {
        let mut state = self.state();
        state.trouble = Some(why);
        state.number += 1;
    }

    pub fn trouble(&self) -> Option<String> {
        self.state().trouble.clone()
    }

    /// A picture came, or none will come.
    pub fn has_begun(&self) -> bool {
        self.state().number > 0
    }

    /// Nobody else looks at it any more.
    pub fn is_alone(&self) -> bool {
        Arc::strong_count(&self.0) == 1
    }
}

/// A camera, and where its box goes.
#[derive(Clone)]
pub struct Inset {
    pub feed: Feed,
    pub corner: Corner,
    pub size: WebcamSize,
}

/// The box in pictures of one size.
pub struct Placed {
    inset: Inset,
    whole: (u32, u32),
    /// The picture that the box shows.
    number: u64,
    area: Option<Rect>,
    pixels: Vec<u8>,
}

impl Placed {
    pub fn new(inset: Inset, whole: (u32, u32)) -> Self {
        Self {
            inset,
            whole,
            number: 0,
            area: None,
            pixels: Vec::new(),
        }
    }

    /// Takes over the newest picture. `false` when it is the same as before.
    pub fn look(&mut self) -> bool {
        let state = self.inset.feed.state();
        if state.number == self.number {
            return false;
        }
        self.number = state.number;
        if state.trouble.is_some() {
            // Not the last face frozen for the rest of the video.
            for px in self.pixels.as_chunks_mut::<4>().0 {
                *px = [40, 32, 24, 255];
            }
        } else {
            let area = place(self.whole, state.size, self.inset.corner, self.inset.size);
            self.area = area;
            if let Some(area) = area {
                draw(&state.picture, state.size, area, &mut self.pixels);
            }
        }
        self.area.is_some()
    }

    /// The box and its pixels, BGRA without padding. `None` before the first picture.
    pub fn shown(&self) -> Option<(Rect, &[u8])> {
        self.area.map(|area| (area, self.pixels.as_slice()))
    }
}

/// `None` when the video is too small for a box that shows anything.
fn place(whole: (u32, u32), camera: (u32, u32), corner: Corner, size: WebcamSize) -> Option<Rect> {
    let (camera_w, camera_h) = (camera.0.max(1), camera.1.max(1));
    // A wide and low area, such as a toolbar, still gets a box that fits.
    let width = (whole.0 * size.percent() / 100).max(120);
    let most = whole.1 * 45 / 100;
    let height = (width * camera_h / camera_w).min(most);
    let width = (height * camera_w / camera_h).min(whole.0 / 2);
    if width < 32 || height < 24 {
        return None;
    }
    let away = (whole.0.min(whole.1) / 40).min((whole.0 - width).min(whole.1 - height));
    let (left, top) = (away, away);
    let (right, bottom) = (whole.0 - width - away, whole.1 - height - away);
    let (x, y) = match corner {
        Corner::TopLeft => (left, top),
        Corner::TopRight => (right, top),
        Corner::BottomLeft => (left, bottom),
        Corner::BottomRight => (right, bottom),
    };
    Some(Rect::new(x as i32, y as i32, width, height))
}

/// Each pixel is the average of the part of the picture under it, with a line around the box.
fn draw(picture: &[u8], (from_w, from_h): (u32, u32), area: Rect, into: &mut Vec<u8>) {
    let (width, height) = (area.width as usize, area.height as usize);
    let (from_w, from_h) = (from_w as usize, from_h as usize);
    into.resize(width * height * 4, 0);
    let line = (width / 160).max(1);
    let part = |at: usize, size: usize, from: usize| {
        let start = at * from / size;
        start..((at + 1) * from / size).clamp(start + 1, from.max(start + 1))
    };
    for (y, row) in into.chunks_exact_mut(width * 4).enumerate() {
        let rows = part(y, height, from_h);
        let edge = y < line || y >= height - line;
        for (x, px) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            if edge || x < line || x >= width - line {
                *px = LINE;
                continue;
            }
            let columns = part(x, width, from_w);
            let mut sum = [0u32; 3];
            for from_y in rows.clone() {
                let start = from_y * from_w * 4;
                let from = &picture[start + columns.start * 4..start + columns.end * 4];
                for from in from.as_chunks::<4>().0 {
                    for (sum, from) in sum.iter_mut().zip(from) {
                        *sum += u32::from(*from);
                    }
                }
            }
            let count = (rows.len() * columns.len()) as u32;
            *px = [
                (sum[0] / count) as u8,
                (sum[1] / count) as u8,
                (sum[2] / count) as u8,
                255,
            ];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inset(feed: &Feed) -> Inset {
        Inset {
            feed: feed.clone(),
            corner: Corner::BottomRight,
            size: WebcamSize::Medium,
        }
    }

    #[test]
    fn the_box_fits_in_its_corner_of_every_video() {
        use {Corner::*, WebcamSize::*};
        for whole in [
            (1920, 1080),
            (3840, 2160),
            (400, 1200),
            (1600, 90),
            (64, 64),
        ] {
            for corner in [TopLeft, TopRight, BottomLeft, BottomRight] {
                for size in [Small, Medium, Large] {
                    let Some(area) = place(whole, (1280, 720), corner, size) else {
                        assert!(whole.1 < 100);
                        continue;
                    };
                    let all = Rect::new(0, 0, whole.0, whole.1);
                    assert_eq!(area.intersect(&all), Some(area), "{whole:?}");
                    let left = area.x < (whole.0 - area.width) as i32 - area.x;
                    assert_eq!(left, matches!(corner, TopLeft | BottomLeft), "{whole:?}");
                    let top = area.y < (whole.1 - area.height) as i32 - area.y;
                    assert_eq!(top, matches!(corner, TopLeft | TopRight), "{whole:?}");
                }
            }
        }
        let area = place((1920, 1080), (1280, 720), BottomRight, Medium).unwrap();
        assert_eq!((area.width, area.height), (421, 237));
    }

    #[test]
    fn the_box_follows_the_camera_until_it_is_gone() {
        let feed = Feed::default();
        let mut placed = Placed::new(inset(&feed), (1920, 1080));
        assert!(!placed.look() && placed.shown().is_none());
        let fill = |value: u8| move |into: &mut [u8]| into.fill(value);
        feed.put((640, 480), fill(77));
        assert!(placed.look() && !placed.look());
        let (area, pixels) = placed.shown().unwrap();
        let middle = (area.height / 2 * area.width + area.width / 2) as usize * 4;
        assert_eq!(&pixels[..4], &LINE);
        assert_eq!(&pixels[middle..middle + 4], &[77, 77, 77, 255]);
        feed.fail("The webcam stopped".into());
        assert!(placed.look());
        assert_ne!(placed.shown().unwrap().1[middle], 77);
        assert_eq!(feed.trouble().unwrap(), "The webcam stopped");
    }

    #[test]
    fn a_camera_that_never_worked_shows_nothing() {
        let feed = Feed::default();
        let mut placed = Placed::new(inset(&feed), (1920, 1080));
        feed.fail("No webcam was found".into());
        assert!(feed.has_begun() && !placed.look() && placed.shown().is_none());
    }
}
