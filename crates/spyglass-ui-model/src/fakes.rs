//! In-memory services for tests and the demo, also of systems that we do not support yet. They never touch the screen, keys or clipboard.
pub mod systems;

use crate::{
    backend::Services,
    hooks::{Capture, CaptureStore},
};
use anyhow::{bail, Result};
use spyglass_core::{job::JobContext, library::Saved, registry::Problem, Bitmap, Rect};
use spyglass_platform::{
    CaptureOptions, Clipboard, Frame, Hotkeys, Monitor, ScreenCapture, TextRecognition, WindowInfo,
    WindowList,
};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
};

pub struct FakeScreen {
    pub monitors: Vec<Monitor>,
    pub frame: Frame,
    /// Fails with this message when set.
    pub error: Option<String>,
}

impl Default for FakeScreen {
    /// Two monitors with a colour gradient, one of them left of the main one.
    fn default() -> Self {
        let area = Rect::new(-160, 0, 480, 180);
        let mut image = Bitmap::new(area.width, area.height);
        for (i, p) in image
            .pixels_mut()
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .enumerate()
        {
            let (x, y) = (i as u32 % area.width, i as u32 / area.width);
            p.copy_from_slice(&[(x / 2) as u8, y as u8, 90, 255]);
        }
        let monitor = |id: &str, area, scale, primary| Monitor {
            id: id.into(),
            area,
            scale,
            primary,
        };
        let main = monitor("main", Rect::new(0, 0, 320, 180), 1.0, true);
        let left = monitor("left", Rect::new(-160, 0, 160, 120), 1.5, false);
        Self {
            monitors: vec![main, left],
            frame: Frame { image, area },
            error: None,
        }
    }
}

fn windows() -> Vec<WindowInfo> {
    let area = Rect::new(20, 20, 200, 120);
    vec![WindowInfo {
        covered: false,
        corner: 0,
        id: 1,
        title: "Arrival notes".into(),
        app: "notes.exe".into(),
        area,
    }]
}

impl ScreenCapture for FakeScreen {
    fn monitors(&self) -> Result<Vec<Monitor>> {
        Ok(self.monitors.clone())
    }
    fn capture_desktop(&self, _options: CaptureOptions) -> Result<Frame> {
        match &self.error {
            Some(why) => bail!("{why}"),
            None => Ok(self.frame.clone()),
        }
    }
}

pub struct FakeWindows(pub Vec<WindowInfo>);

impl WindowList for FakeWindows {
    fn windows(&self) -> Result<Vec<WindowInfo>> {
        Ok(self.0.clone())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Copied {
    Image(u32, u32),
    Text(String),
}

#[derive(Default)]
pub struct FakeClipboard {
    pub content: Mutex<Option<Copied>>,
    pub error: Mutex<Option<String>>,
}

impl FakeClipboard {
    pub fn content(&self) -> Option<Copied> {
        self.content.lock().unwrap().clone()
    }
    fn put(&self, item: Copied) -> Result<()> {
        if let Some(why) = &*self.error.lock().unwrap() {
            bail!("{why}");
        }
        *self.content.lock().unwrap() = Some(item);
        Ok(())
    }
}

impl Clipboard for FakeClipboard {
    fn set_image(&self, image: &Bitmap) -> Result<()> {
        self.put(Copied::Image(image.width(), image.height()))
    }
    fn set_text(&self, text: &str) -> Result<()> {
        self.put(Copied::Text(text.into()))
    }
    fn image(&self) -> Result<Option<Bitmap>> {
        Ok(None)
    }
}

pub struct FakeText(pub String);

impl TextRecognition for FakeText {
    fn recognize(&self, _image: &Bitmap) -> Result<String> {
        Ok(self.0.clone())
    }
}

#[derive(Default)]
pub struct FakeStore {
    pub saved: Mutex<Vec<Rect>>,
    pub image: Mutex<Option<Arc<Bitmap>>>,
    pub error: Mutex<Option<String>>,
    /// Saved, but in the rescue folder, with this message.
    pub rescued: Option<String>,
    pub delay: std::time::Duration,
}

impl CaptureStore for FakeStore {
    fn save_original(&self, capture: &Capture, _job: &JobContext) -> Result<Saved, Problem> {
        std::thread::sleep(self.delay);
        if let Some(why) = &*self.error.lock().unwrap() {
            return Err(Problem::new(why.clone(), "fake"));
        }
        self.saved.lock().unwrap().push(capture.area);
        *self.image.lock().unwrap() = capture.image.clone();
        let path = PathBuf::from(format!("captures/capture-{}.png", capture.id));
        let problem = self.rescued.clone().map(|why| Problem::new(why, "fake"));
        Ok(Saved { path, problem })
    }
    fn load(&self, _file: &std::path::Path) -> Result<Bitmap, Problem> {
        let image = self.image.lock().unwrap();
        image
            .as_deref()
            .cloned()
            .ok_or_else(|| Problem::new("The file is gone", "fake"))
    }
}

#[derive(Default)]
struct KeyBoard {
    bound: Vec<(u32, String)>,
    taken: Vec<String>,
    pressed: Vec<u32>,
}

pub struct FakeHotkeys(Arc<Mutex<KeyBoard>>);
/// Presses keys on a `FakeHotkeys`.
#[derive(Clone)]
pub struct KeyPress(Arc<Mutex<KeyBoard>>);

impl FakeHotkeys {
    pub fn new(taken: &[&str]) -> (Self, KeyPress) {
        let taken = taken.iter().map(|k| (*k).to_owned()).collect();
        let board = Arc::new(Mutex::new(KeyBoard {
            taken,
            ..KeyBoard::default()
        }));
        (Self(board.clone()), KeyPress(board))
    }
}

impl KeyPress {
    pub fn press(&self, keys: &str) {
        let mut board = self.0.lock().unwrap();
        let ids: Vec<_> = board
            .bound
            .iter()
            .filter(|(_, k)| k == keys)
            .map(|(id, _)| *id)
            .collect();
        board.pressed.extend(ids);
    }
    pub fn release_taken(&self) {
        self.0.lock().unwrap().taken.clear();
    }
}

impl Hotkeys for FakeHotkeys {
    fn register(&mut self, id: u32, keys: &str) -> Result<()> {
        let mut board = self.0.lock().unwrap();
        if board.taken.iter().any(|k| k == keys) {
            bail!("{keys} is already used by another program");
        }
        board.bound.retain(|(other, _)| *other != id);
        board.bound.push((id, keys.into()));
        Ok(())
    }
    fn unregister(&mut self, id: u32) -> Result<()> {
        self.0
            .lock()
            .unwrap()
            .bound
            .retain(|(other, _)| *other != id);
        Ok(())
    }
    fn pressed(&mut self) -> Vec<u32> {
        std::mem::take(&mut self.0.lock().unwrap().pressed)
    }
}

/// A complete fake computer.
pub fn services() -> Services {
    Services {
        capture: Arc::new(FakeScreen::default()),
        windows: Some(Arc::new(FakeWindows(windows()))),
        clipboard: Arc::new(FakeClipboard::default()),
        text: Some(Arc::new(FakeText(
            "Harbour master: berth 12 is free".into(),
        ))),
        hotkeys: None,
        native: None,
        snipping_key: None,
        save_dialog: None,
        utc_offset_minutes: None,
    }
}
