//! Capture of a window that this test makes itself, through both ways to the video file: a check of
//! the one on the graphics card, and by hand what each costs:
//! `cargo test --release -p spyglass-platform --features bench --test recording_bench -- --ignored
//! --nocapture --test-threads=1`
#![cfg(all(windows, feature = "bench"))]
use spyglass_platform::{
    prepare_recording, probe,
    recording::{nv12_bytes, nv12_from_bgra, Encoder, Film, Pictures, SECOND},
    usage, CardFilm, ScreenPictures, Shape, Writer,
};
use std::time::{Duration, Instant};
use windows::{
    core::w,
    Win32::{
        Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM},
        Graphics::Gdi::{CreateSolidBrush, DeleteObject, FillRect, GetDC, ReleaseDC},
        System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::{
            CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, PeekMessageW,
            RegisterClassW, SetWindowPos, ShowWindow, HWND_BOTTOM, MSG, PM_REMOVE, SWP_NOACTIVATE,
            SWP_NOMOVE, SWP_NOSIZE, SW_SHOWNOACTIVATE, WNDCLASSW, WS_EX_NOACTIVATE,
            WS_EX_TOOLWINDOW, WS_POPUP,
        },
    },
};

const WIDTH: u32 = 1280;
const HEIGHT: u32 = 720;
const FRAME: i64 = SECOND / 30;

unsafe extern "system" fn procedure(w: HWND, m: u32, a: WPARAM, b: LPARAM) -> LRESULT {
    // SAFETY: passes the arguments of the system on unchanged.
    unsafe { DefWindowProcW(w, m, a, b) }
}

/// A window behind all others, so it is in nobody's way. It is captured all the same.
struct Window(HWND);

impl Window {
    fn new() -> Self {
        let _ = spyglass_platform::enable_high_dpi();
        // SAFETY: a class and a window of this thread, destroyed on drop.
        unsafe {
            let instance = GetModuleHandleW(None).unwrap();
            let class = WNDCLASSW {
                lpfnWndProc: Some(procedure),
                hInstance: instance.into(),
                lpszClassName: w!("SpyglassRecordingBench"),
                ..Default::default()
            };
            RegisterClassW(&class);
            let window = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                class.lpszClassName,
                w!("recording bench"),
                WS_POPUP,
                0,
                0,
                WIDTH as i32,
                HEIGHT as i32,
                None,
                None,
                Some(class.hInstance),
                None,
            )
            .unwrap();
            let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
            let still = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
            let _ = SetWindowPos(window, Some(HWND_BOTTOM), 0, 0, 0, 0, still);
            let window = Self(window);
            window.paint(0);
            window
        }
    }

    /// Blue with a light bar at a place that follows `step`.
    fn paint(&self, step: u32) {
        let mut message = MSG::default();
        // SAFETY: our own window, a local message, and brushes that are deleted after use.
        unsafe {
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&message);
            }
            let dc = GetDC(Some(self.0));
            let fill = |left: i32, right: i32, colour: u32| {
                let brush = CreateSolidBrush(COLORREF(colour));
                let area = RECT {
                    left,
                    top: 0,
                    right,
                    bottom: HEIGHT as i32,
                };
                FillRect(dc, &area, brush);
                let _ = DeleteObject(brush.into());
            };
            let bar = (step * 8 % (WIDTH / 3)) as i32;
            // Blue, green, red. The middle stays blue.
            fill(0, WIDTH as i32, 0x00BE_3C14);
            fill(bar, bar + 40, 0x00E0_E0E0);
            ReleaseDC(Some(self.0), dc);
        }
    }

    fn handle(&self) -> isize {
        self.0 .0 as isize
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        // SAFETY: our own window.
        let _ = unsafe { DestroyWindow(self.0) };
    }
}

/// Both ways behind one face.
enum Way {
    Card(Box<CardFilm>),
    Memory(ScreenPictures, Box<Writer>),
}

impl Way {
    fn open(card: bool, window: &Window, path: &std::path::Path) -> anyhow::Result<Self> {
        let size = (WIDTH, HEIGHT);
        Ok(if card {
            let shape = Shape {
                path,
                size,
                shown: size,
                rate: 30.into(),
                sound: false,
            };
            let film = CardFilm::of_window(window.handle(), WIDTH, HEIGHT, shape)?;
            Way::Card(Box::new(film))
        } else {
            let pictures = ScreenPictures::of_window(window.handle(), WIDTH, HEIGHT)?;
            let writer = Writer::create(path, size, 30, false, true)?;
            Way::Memory(pictures, Box::new(writer))
        })
    }

    fn take(&mut self) -> bool {
        match self {
            Way::Card(film) => film.take().unwrap(),
            Way::Memory(pictures, _) => pictures.take().unwrap(),
        }
    }

    fn write(&mut self, at: i64, duration: i64) -> bool {
        match self {
            Way::Card(film) => film.write(at, duration).unwrap(),
            Way::Memory(pictures, writer) => {
                let (w, h) = (WIDTH as usize, HEIGHT as usize);
                let mut fill = |into: &mut [u8]| {
                    pictures.read(&mut |from, pitch| nv12_from_bgra(from, pitch, w, into))
                };
                writer
                    .picture_with(nv12_bytes(w, h), &mut fill, at, duration)
                    .unwrap()
            }
        }
    }

    fn finish(self) {
        match self {
            Way::Card(film) => (film as Box<CardFilm>).finish().unwrap(),
            Way::Memory(_, writer) => writer.finish().unwrap(),
        }
    }
}

/// Records `pictures` of the window at 30 a second and gives the times that each took.
fn record(way: &mut Way, window: &Window, pictures: u32, moving: bool) -> Vec<f64> {
    let begin = Instant::now();
    let mut times = Vec::new();
    for n in 0..pictures {
        if moving {
            window.paint(n);
        }
        let due = Duration::from_nanos(u64::from(n) * 1_000_000_000 / 30);
        std::thread::sleep(due.saturating_sub(begin.elapsed()));
        let t = Instant::now();
        way.take();
        if way.write(i64::from(n) * FRAME, FRAME) {
            times.push(t.elapsed().as_secs_f64() * 1000.0);
        }
    }
    times
}

fn first_picture(way: &mut Way) {
    let asked = Instant::now();
    while !way.take() {
        assert!(asked.elapsed() < Duration::from_secs(4), "no picture");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn our_own_window_becomes_a_video_without_leaving_the_graphics_card() {
    prepare_recording().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.mp4");
    let window = Window::new();
    let mut way = match Way::open(true, &window, &path) {
        Ok(way) => way,
        Err(e) => {
            println!("not tested, no way on this graphics card: {e:#}");
            return;
        }
    };
    first_picture(&mut way);
    let written = record(&mut way, &window, 30, true).len();
    way.finish();
    assert_eq!(written, 30);
    let found = probe(&path).unwrap();
    assert_eq!((found.width, found.height), (WIDTH, HEIGHT));
    assert_eq!(found.pictures.len(), 30);
    let (red, green, blue) = (0x14u8, 0x3Cu8, 0xBEu8);
    let [r, g, b] = found.pictures[29].1;
    let off = r.abs_diff(red).max(g.abs_diff(green)).max(b.abs_diff(blue));
    assert!(off < 12, "{:?}", found.pictures[29].1);
}

#[test]
#[ignore = "a measurement"]
fn what_a_window_costs() {
    prepare_recording().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let window = Window::new();
    for round in 0..2 {
        for (card, moving) in [(false, true), (true, true), (false, false), (true, false)] {
            let path = dir.path().join(format!("{card}{moving}{round}.mp4"));
            let asked = Instant::now();
            let mut way = Way::open(card, &window, &path).unwrap();
            first_picture(&mut way);
            assert!(way.write(0, FRAME));
            let start = asked.elapsed();
            let (cpu, _) = usage();
            let begin = Instant::now();
            let mut times = record(&mut way, &window, 240, moving);
            let (after, memory) = usage();
            let load = (after - cpu) as f64 / (begin.elapsed().as_nanos() / 100) as f64 * 100.0;
            let closing = Instant::now();
            way.finish();
            times.sort_by(f64::total_cmp);
            println!(
                "{} {}: cpu {load:.1} %, picture median {:.2} ms, 95% {:.2} ms, private {} MB, \
                 {} of 240, start {start:.0?}, finish {:.0?}, {} KB",
                if card { "card  " } else { "memory" },
                if moving { "moving" } else { "still " },
                times[times.len() / 2],
                times[times.len() * 95 / 100],
                memory >> 20,
                times.len(),
                closing.elapsed(),
                std::fs::metadata(&path).unwrap().len() / 1024,
            );
        }
    }
}
