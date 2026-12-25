//! Fake computers that limit a program in the way of Wayland and macOS. They follow the
//! documentation of these systems and prove nothing about a real one.
use super::{services, FakeScreen};
use crate::backend::{HotkeyStart, NativeWindows, Services, Wake};
use anyhow::{bail, ensure, Result};
use spyglass_core::{Bitmap, Rect};
use spyglass_platform::{
    Access, CaptureOptions, CaptureStop, Frame, Hotkeys, Monitor, ScreenCapture, Shortcut,
};
use std::{
    sync::{Arc, Condvar, Mutex},
    time::Duration,
};

/// What the user answers in a window of the system.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Yes,
    Close,
    No,
}

#[derive(Default)]
struct Dialog {
    answer: Option<Answer>,
    asked: u32,
}

/// A window of the system that waits for the user.
#[derive(Clone, Default)]
pub struct SystemDialog(Arc<(Mutex<Dialog>, Condvar)>);

impl SystemDialog {
    /// Answers the open question, or the next one.
    pub fn answer(&self, answer: Answer) {
        self.0 .0.lock().unwrap().answer = Some(answer);
        self.0 .1.notify_all();
    }
    pub fn asked(&self) -> u32 {
        self.0 .0.lock().unwrap().asked
    }
    fn ask(&self) -> Result<()> {
        let mut dialog = self.0 .0.lock().unwrap();
        dialog.asked += 1;
        let limit = Duration::from_secs(20);
        let waiting = |d: &mut Dialog| d.answer.is_none();
        let (mut dialog, late) = (self.0 .1)
            .wait_timeout_while(dialog, limit, waiting)
            .unwrap();
        ensure!(!late.timed_out(), "the test never answered");
        match dialog.answer.take() {
            Some(Answer::Close) => Err(CaptureStop::Cancelled.into()),
            Some(Answer::No) => Err(CaptureStop::NotAllowed.into()),
            _ => Ok(()),
        }
    }
}

/// The screenshot portal: asks first, and gives either the whole desktop or what the user picked.
struct PortalScreen {
    screen: FakeScreen,
    dialog: SystemDialog,
    only_picks: bool,
}

impl ScreenCapture for PortalScreen {
    fn access(&self) -> Access {
        Access::AsksUser
    }
    fn only_picks(&self) -> bool {
        self.only_picks
    }
    fn pick(&self, _options: CaptureOptions) -> Result<Bitmap> {
        self.dialog.ask()?;
        Ok(self
            .screen
            .frame
            .image
            .crop(Rect::new(0, 0, 90, 60))
            .unwrap())
    }
    fn monitors(&self) -> Result<Vec<Monitor>> {
        self.screen.monitors()
    }
    fn capture_desktop(&self, options: CaptureOptions) -> Result<Frame> {
        ensure!(!self.only_picks, "the whole desktop was asked for");
        self.dialog.ask()?;
        self.screen.capture_desktop(options)
    }
}

#[derive(Default)]
struct Portal {
    offered: Vec<Shortcut>,
    offers: u32,
    assigned: Option<Vec<(u32, String)>>,
    pressed: Vec<u32>,
    dialogs: u32,
    wake: Option<Wake>,
}

/// The shortcuts portal: takes all actions once, and tells later what the user chose.
#[derive(Clone, Default)]
pub struct PortalKeys(Arc<Mutex<Portal>>);

impl PortalKeys {
    /// The user gives keys to the actions with these names.
    pub fn assign(&self, keys: &[(&str, &str)]) {
        let mut portal = self.0.lock().unwrap();
        let id = |name: &str| portal.offered.iter().find(|s| s.name == name).unwrap().id;
        let assigned = keys.iter().map(|(n, k)| (id(n), (*k).to_owned())).collect();
        portal.assigned = Some(assigned);
        let wake = portal.wake.clone();
        drop(portal);
        wake.unwrap()();
    }
    pub fn press(&self, name: &str) {
        let mut portal = self.0.lock().unwrap();
        let id = portal.offered.iter().find(|s| s.name == name).unwrap().id;
        portal.pressed.push(id);
    }
    pub fn offered(&self) -> Vec<Shortcut> {
        self.0.lock().unwrap().offered.clone()
    }
    /// How often the dialog for other keys was opened.
    pub fn dialogs(&self) -> u32 {
        self.0.lock().unwrap().dialogs
    }
    pub fn start(&self) -> HotkeyStart {
        let keys = self.clone();
        Box::new(move |wake| {
            keys.0.lock().unwrap().wake = Some(wake);
            Ok(Box::new(keys))
        })
    }
}

impl Hotkeys for PortalKeys {
    fn system_decides(&self) -> bool {
        true
    }
    fn offer(&mut self, shortcuts: &[Shortcut]) -> Result<()> {
        let mut portal = self.0.lock().unwrap();
        portal.offers += 1;
        ensure!(portal.offers == 1, "a session takes shortcuts only once");
        portal.offered = shortcuts.to_vec();
        Ok(())
    }
    fn assigned(&mut self) -> Option<Vec<(u32, String)>> {
        self.0.lock().unwrap().assigned.take()
    }
    fn choose_in_system(&mut self) -> Result<()> {
        self.0.lock().unwrap().dialogs += 1;
        Ok(())
    }
    fn register(&mut self, _id: u32, _keys: &str) -> Result<()> {
        bail!("a portal takes no single keys")
    }
    fn unregister(&mut self, _id: u32) -> Result<()> {
        bail!("a portal takes no single keys")
    }
    fn pressed(&mut self) -> Vec<u32> {
        std::mem::take(&mut self.0.lock().unwrap().pressed)
    }
}

/// Wayland gives no places and no order of windows.
struct WaylandWindows;

impl NativeWindows for WaylandWindows {
    fn make_tool_window(&self, _window: isize, _takes_focus: bool) -> Result<()> {
        bail!("not on Wayland")
    }
    fn set_opacity(&self, _window: isize, _opacity: f32) -> Result<()> {
        bail!("not on Wayland")
    }
    fn stays_on_top(&self) -> bool {
        false
    }
    fn work_area(&self, _monitor: &Monitor) -> Result<Rect> {
        bail!("not on Wayland")
    }
}

/// No window list, no help with windows, and a question before each capture. Without `keys` programs
/// get none at all. With `only_picks` the program never sees the whole desktop.
pub fn wayland(keys: Option<&PortalKeys>, only_picks: bool) -> (Services, SystemDialog) {
    let dialog = SystemDialog::default();
    let capture = PortalScreen {
        screen: FakeScreen::default(),
        dialog: dialog.clone(),
        only_picks,
    };
    let services = Services {
        capture: Arc::new(capture),
        windows: None,
        text: None,
        hotkeys: keys.map(PortalKeys::start),
        native: Some(Arc::new(WaylandWindows)),
        ..services()
    };
    (services, dialog)
}

/// macOS before the user allowed screen recording. Clones share the same switch.
#[derive(Clone, Default)]
pub struct MacScreen(Arc<Mutex<(bool, u32)>>);

impl MacScreen {
    pub fn allow(&self) {
        self.0.lock().unwrap().0 = true;
    }
    /// How often the settings of the system were opened.
    pub fn requests(&self) -> u32 {
        self.0.lock().unwrap().1
    }
}

impl ScreenCapture for MacScreen {
    fn access(&self) -> Access {
        match self.0.lock().unwrap().0 {
            true => Access::Granted,
            false => Access::Missing,
        }
    }
    fn request_access(&self) -> Result<()> {
        self.0.lock().unwrap().1 += 1;
        Ok(())
    }
    fn monitors(&self) -> Result<Vec<Monitor>> {
        FakeScreen::default().monitors()
    }
    fn capture_desktop(&self, options: CaptureOptions) -> Result<Frame> {
        if self.access() == Access::Missing {
            return Err(CaptureStop::NotAllowed.into());
        }
        FakeScreen::default().capture_desktop(options)
    }
}

pub fn mac_without_permission() -> (Services, MacScreen) {
    let screen = MacScreen::default();
    let services = Services {
        capture: Arc::new(screen.clone()),
        ..services()
    };
    (services, screen)
}
