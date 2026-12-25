//! The work behind the effects. Every function here runs on a background thread.
use super::{Frozen, NoCapture};
use crate::{
    hooks::{Capture, CaptureStore},
    selection::{Choice, Mode, Source},
};
use spyglass_core::{log, Bitmap, Rect};
use spyglass_platform::{Access, CaptureOptions, CaptureStop, Monitor, ScreenCapture, WindowList};
use std::{sync::Arc, time::Duration, time::SystemTime};

/// Largest thumbnail, in pixels. Sharp in the panel up to 200% scaling.
const THUMBNAIL: (u32, u32) = (208, 144);
/// Time for our own windows to leave the screen.
const SETTLE: Duration = Duration::from_millis(120);
const ATTEMPTS: u32 = 3;

pub fn freeze(
    capture: &dyn ScreenCapture,
    windows: Option<&dyn WindowList>,
    settle: bool,
    options: CaptureOptions,
) -> Result<Arc<Frozen>, NoCapture> {
    // Another attempt would put the same question to the user again.
    let attempts = match capture.access() {
        Access::AsksUser => 1,
        _ => ATTEMPTS,
    };
    for attempt in 0..attempts {
        if settle || attempt > 0 {
            std::thread::sleep(SETTLE);
        }
        let frozen = freeze_once(capture, windows, options)?;
        // Otherwise a monitor came or went between the two questions.
        let whole = |m: &Monitor| frozen.frame.area.intersect(&m.area) == Some(m.area);
        if !frozen.monitors.iter().all(whole) {
            continue;
        }
        if is_black(&frozen.frame.image) {
            log::note("The screen was black", &[]);
            return Err(
                "The screen is black. It may be locked, asleep or showing a screen saver".into(),
            );
        }
        return Ok(Arc::new(frozen));
    }
    Err("The screens changed at this moment".into())
}

/// Stops at the first pixel with a colour, so this costs nothing on a normal screen.
fn is_black(image: &Bitmap) -> bool {
    let pixels = image.pixels().as_chunks::<4>().0;
    pixels.iter().all(|p| p[..3] == [0; 3])
}

fn freeze_once(
    capture: &dyn ScreenCapture,
    windows: Option<&dyn WindowList>,
    options: CaptureOptions,
) -> Result<Frozen, NoCapture> {
    // Copying the screen takes most of the time, so the rest happens beside it.
    let (frame, monitors, windows) = std::thread::scope(|s| {
        let windows = s.spawn(|| windows.and_then(|w| w.windows().ok()).unwrap_or_default());
        let monitors = s.spawn(|| capture.monitors());
        let frame = capture.capture_desktop(options);
        (frame, monitors.join(), windows.join().unwrap_or_default())
    });
    let frame = frame.map_err(|e| stopped("Copying the screen", e))?;
    let monitors = monitors
        .map_err(|_| "The screens could not be listed")?
        .map_err(|e| told("Listing the screens", e))?;
    if frame.area.is_empty() || monitors.is_empty() {
        return Err("No screen was found".into());
    }
    Ok(Frozen {
        frame,
        monitors,
        windows,
    })
}

/// Asks the system to let the user pick a part of the screen.
pub(super) fn pick(
    id: u64,
    capture: &dyn ScreenCapture,
    mode: Mode,
    settle: bool,
    options: CaptureOptions,
) -> Result<Capture, NoCapture> {
    if settle {
        std::thread::sleep(SETTLE);
    }
    let image = (capture.pick(options)).map_err(|e| stopped("Asking for a picture", e))?;
    if image.width() == 0 || image.height() == 0 {
        return Err("The system gave an empty picture".into());
    }
    // The system does not say where it was.
    let choice = Choice {
        area: Rect::new(0, 0, image.width(), image.height()),
        source: Source::Region,
        mode,
        window: None,
    };
    Ok(finished(id, image, choice, 0))
}

fn stopped(what: &'static str, error: anyhow::Error) -> NoCapture {
    match error.downcast_ref() {
        Some(CaptureStop::Cancelled) => NoCapture::Cancelled,
        Some(CaptureStop::NotAllowed) => {
            log::note("The system did not allow a capture", &[]);
            NoCapture::NotAllowed
        }
        None => NoCapture::Failed(told(what, error)),
    }
}

/// As `sentence`, and the error codes go to the log.
pub(super) fn told(what: &'static str, error: anyhow::Error) -> String {
    log::failed(what, format!("{error:#}"));
    sentence(error)
}

/// Cuts the choice out of the frozen screen.
pub fn cut(id: u64, frozen: &Frozen, choice: Choice) -> Result<Capture, String> {
    take(id, frozen, choice, None)
}

/// As `cut`, but a window that the screen shows only in part gives its own content, when `windows`
/// can get it. The round corners of a window become clear, so nothing of the background is left.
pub fn take(
    id: u64,
    frozen: &Frozen,
    mut choice: Choice,
    windows: Option<&dyn WindowList>,
) -> Result<Capture, String> {
    let window = (choice.window).and_then(|id| frozen.windows.iter().find(|w| w.id == id));
    if let (Some(window), Some(windows)) = (window, windows) {
        if window.covered || window.area != choice.area {
            if let Ok(image) = windows.picture(window.id) {
                let (width, height) = (image.width(), image.height());
                choice.area = Rect::new(window.area.x, window.area.y, width, height);
                // The picture of an old program is smaller than its window on a scaled monitor.
                let corner = window.corner * width / window.area.width.max(1);
                return Ok(finished(id, image, choice, corner));
            }
        }
    }
    let origin = frozen.frame.area;
    let mut part = choice.area;
    part.x -= origin.x;
    part.y -= origin.y;
    let image = frozen
        .frame
        .image
        .crop(part)
        .ok_or("The selection is outside the screen")?;
    // A window that reaches beyond the screen has no corner there.
    let corner = window.filter(|w| w.area == choice.area);
    Ok(finished(id, image, choice, corner.map_or(0, |w| w.corner)))
}

fn finished(id: u64, mut image: Bitmap, choice: Choice, corner: u32) -> Capture {
    clear_corners(&mut image, corner);
    Capture {
        id,
        thumbnail: Arc::new(shrink(&image, THUMBNAIL.0, THUMBNAIL.1)),
        image: Some(Arc::new(image)),
        area: choice.area,
        source: choice.source,
        taken: SystemTime::now(),
        file: None,
    }
}

/// Makes the pixels outside round corners transparent. They also get the colour of the window
/// beside them, because the edge of the curve is mixed with the background on the screen.
fn clear_corners(image: &mut Bitmap, radius: u32) {
    let (width, height) = (image.width(), image.height());
    let r = radius.min(width / 2).min(height / 2);
    for y in 0..r {
        let cover = |x: u32| {
            let (dx, dy) = (r as f32 - x as f32 - 0.5, r as f32 - y as f32 - 0.5);
            (r as f32 - dx.max(0.0).hypot(dy) + 0.5).clamp(0.0, 1.0)
        };
        let Some(inside) = (0..=r).find(|x| cover(*x) >= 1.0) else {
            continue;
        };
        for row in [y, height - 1 - y] {
            for left in [true, false] {
                let at = |x: u32| {
                    let column = if left { x } else { width - 1 - x };
                    (row as usize * width as usize + column as usize) * 4
                };
                let from = at(inside);
                let colour = [0, 1, 2].map(|c| image.pixels()[from + c]);
                for x in 0..inside {
                    let to = at(x);
                    let pixel = &mut image.pixels_mut()[to..to + 4];
                    pixel[..3].copy_from_slice(&colour);
                    pixel[3] = (cover(x) * 255.0).round() as u8;
                }
            }
        }
    }
}

/// The pixels of a capture, from memory or from its file.
pub fn pixels(capture: &Capture, store: Option<&dyn CaptureStore>) -> Result<Arc<Bitmap>, String> {
    if let Some(image) = &capture.image {
        return Ok(image.clone());
    }
    let (Some(store), Some(file)) = (store, &capture.file) else {
        return Err("The capture is no longer in memory".into());
    };
    store.load(file).map(Arc::new).map_err(sentence)
}

/// Errors from other crates as one sentence without the final dot.
pub fn sentence(error: impl std::fmt::Display) -> String {
    error.to_string().trim().trim_end_matches('.').to_owned()
}

/// Averages the pixels to fit the limits. Never enlarges.
pub fn shrink(image: &Bitmap, max_width: u32, max_height: u32) -> Bitmap {
    let (w, h) = (image.width(), image.height());
    let ratio = (w as f64 / max_width as f64).max(h as f64 / max_height as f64);
    if ratio <= 1.0 {
        return image.clone();
    }
    let tw = ((w as f64 / ratio).round() as u32).clamp(1, max_width);
    let th = ((h as f64 / ratio).round() as u32).clamp(1, max_height);
    let mut out = Bitmap::new(tw, th);
    let src = image.pixels();
    let span = |i: u32, from: u32, to: u32| {
        let start = i as u64 * from as u64 / to as u64;
        let end = ((i as u64 + 1) * from as u64 / to as u64).max(start + 1);
        start as usize..end as usize
    };
    for (i, target) in out
        .pixels_mut()
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .enumerate()
    {
        let (x, y) = (i as u32 % tw, i as u32 / tw);
        let (mut sum, mut alpha, mut count) = ([0u64; 3], 0u64, 0u64);
        for sy in span(y, h, th) {
            let row = sy * w as usize;
            for sx in span(x, w, tw) {
                let p = &src[(row + sx) * 4..(row + sx) * 4 + 4];
                for c in 0..3 {
                    sum[c] += p[c] as u64 * p[3] as u64;
                }
                alpha += p[3] as u64;
                count += 1;
            }
        }
        for c in 0..3 {
            target[c] = sum[c].checked_div(alpha).unwrap_or(0) as u8;
        }
        target[3] = (alpha / count) as u8;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::{
        fakes::FakeScreen,
        selection::{Mode, Source},
    };
    use spyglass_platform::WindowInfo;

    struct Own(Option<Bitmap>);
    impl WindowList for Own {
        fn windows(&self) -> anyhow::Result<Vec<WindowInfo>> {
            Ok(Vec::new())
        }
        fn picture(&self, window: u64) -> anyhow::Result<Bitmap> {
            assert_eq!(window, 7);
            self.0.clone().ok_or_else(|| anyhow::anyhow!("blank"))
        }
    }

    fn window_capture(covered: bool, corner: u32, own: Option<Bitmap>) -> Capture {
        let screen = FakeScreen::default();
        let area = Rect::new(20, 20, 60, 40);
        let frozen = Frozen {
            frame: screen.frame,
            monitors: screen.monitors,
            windows: vec![WindowInfo {
                id: 7,
                area,
                covered,
                corner,
                ..WindowInfo::default()
            }],
        };
        let choice = Choice {
            area,
            source: Source::Window {
                title: "Notes".into(),
                app: "notes".into(),
            },
            mode: Mode::Window,
            window: Some(7),
        };
        take(1, &frozen, choice, Some(&Own(own))).unwrap()
    }

    fn plain() -> Bitmap {
        let mut own = Bitmap::new(60, 40);
        own.pixels_mut().fill(255);
        own
    }

    #[test]
    fn a_covered_window_gives_its_own_content_or_else_the_frozen_screen() {
        let image = |c: Capture| c.image.unwrap();
        let frozen = image(window_capture(false, 0, Some(plain())));
        assert_ne!(
            *frozen,
            plain(),
            "nothing covers it: what the user saw is best"
        );
        assert_eq!(*image(window_capture(true, 0, Some(plain()))), plain());
        assert_eq!(image(window_capture(true, 0, None)), frozen);
    }

    #[test]
    fn round_corners_are_clear_and_keep_no_background() {
        let mut own = plain();
        // Background in the corner.
        own.pixels_mut()[..4].copy_from_slice(&[9, 9, 9, 255]);
        let capture = window_capture(true, 10, Some(own));
        let image = capture.image.unwrap();
        for (x, y) in [(0, 0), (59, 0), (0, 39), (59, 39)] {
            assert_eq!(image.pixel(x, y), Some([255, 255, 255, 0]), "{x} {y}");
        }
        assert_eq!(image.pixel(10, 0).unwrap()[3], 255);
        assert_eq!(image.pixel(0, 10).unwrap()[3], 255);
        assert!((1..255).contains(&image.pixel(2, 3).unwrap()[3]));
        let clear = image
            .pixels()
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| 255 - u32::from(p[3]));
        // The area outside four quarter circles: (4 - pi) r r.
        let missing = clear.sum::<u32>() as f32 / 255.0;
        assert!((missing - 85.8).abs() < 4.0, "{missing}");
    }

    #[test]
    fn shrink_keeps_the_shape_and_averages() {
        let mut b = Bitmap::new(400, 100);
        for (i, p) in b.pixels_mut().as_chunks_mut::<4>().0.iter_mut().enumerate() {
            p.copy_from_slice(&if i % 2 == 0 {
                [255, 0, 0, 255]
            } else {
                [0, 0, 255, 255]
            });
        }
        let s = shrink(&b, 200, 200);
        assert_eq!((s.width(), s.height()), (200, 50));
        assert_eq!(s.pixel(10, 10), Some([127, 0, 127, 255]));
        assert_eq!(shrink(&s, 500, 500), s);
        let thin = shrink(&Bitmap::new(5000, 1), 100, 100);
        assert_eq!((thin.width(), thin.height()), (100, 1));
    }
}
