//! What the user selects on the frozen screen. Pure logic in physical pixels, without egui.
mod map;
#[cfg(test)]
mod tests;
pub use map::ScreenMap;

use crate::commands::CommandId;
use spyglass_core::Rect;
use spyglass_platform::{Monitor, WindowInfo};

/// How far the pointer may move before a click becomes a drag, at 100% scaling.
const CLICK_SLOP: f32 = 4.0;
/// How close the pointer must be to a handle, at 100% scaling.
const HANDLE_REACH: f32 = 7.0;
/// Size of the selection that the arrow keys start, at 100% scaling.
const KEYBOARD_SIZE: (f32, f32) = (480.0, 320.0);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Region,
    Window,
    FullScreen,
    Text,
    /// As `Region`, but the choice is recorded.
    Video,
}

impl Mode {
    /// Modes in which the user can draw a rectangle.
    fn draws(self) -> bool {
        matches!(self, Mode::Region | Mode::Text | Mode::Video)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    Region,
    Window { title: String, app: String },
    Monitor { id: String },
    AllScreens,
}

/// The finished choice. `area` always lies inside the desktop and is never empty.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub area: Rect,
    pub source: Source,
    pub mode: Mode,
    /// `WindowInfo::id` of the chosen window.
    pub window: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Continue,
    Cancelled,
    Finished(Choice),
    /// A button for a command that needs no selection.
    Run(CommandId),
}

/// Positions are physical pixels of the virtual desktop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Input {
    Moved(i32, i32),
    Pressed(i32, i32),
    /// `keep` leaves the selection open for adjusting instead of finishing.
    Released {
        keep: bool,
    },
    /// `resize` moves the lower right corner instead of the whole selection.
    Arrow {
        dx: i32,
        dy: i32,
        resize: bool,
    },
    Space(bool),
    Enter,
    Cancel,
    SetMode(Mode),
    Run(CommandId),
}

/// -1, 0 or 1 per axis: which edges move. (-1, -1) is the top left corner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Handle(pub i8, pub i8);

pub const HANDLES: [Handle; 8] = [
    Handle(-1, -1),
    Handle(0, -1),
    Handle(1, -1),
    Handle(1, 0),
    Handle(1, 1),
    Handle(0, 1),
    Handle(-1, 1),
    Handle(-1, 0),
];

#[derive(Clone, Copy, Debug, PartialEq)]
enum Grab {
    /// Offset from the pointer to the top left corner.
    Move(i32, i32),
    /// The original rectangle and the offset from the pointer to the dragged edge.
    Resize {
        handle: Handle,
        from: Rect,
        offset: (i32, i32),
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum State {
    Idle,
    /// Both corner pixels belong to the selection.
    Drag {
        anchor: (i32, i32),
        corner: (i32, i32),
        moved: bool,
    },
    Adjust {
        area: Rect,
        grab: Option<Grab>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Highlight {
    pub area: Rect,
    pub source: Source,
    pub window: Option<u64>,
}

#[derive(Clone, Debug)]
pub struct Selector {
    monitors: Vec<Monitor>,
    windows: Vec<WindowInfo>,
    desktop: Rect,
    mode: Mode,
    state: State,
    pointer: Option<(i32, i32)>,
    /// Chosen with the arrow keys in window and full screen mode. The pointer takes over again.
    keyboard_target: Option<usize>,
    space: bool,
    /// In video mode: whole screens are chosen, as in full screen mode.
    whole: bool,
}

impl Selector {
    /// `desktop` is the captured area. `windows` is ordered front to back.
    pub fn new(
        desktop: Rect,
        monitors: Vec<Monitor>,
        windows: Vec<WindowInfo>,
        mode: Mode,
    ) -> Self {
        let windows = windows
            .into_iter()
            .filter(|w| w.area.intersect(&desktop).is_some());
        Self {
            windows: windows.collect(),
            monitors,
            desktop,
            mode,
            state: State::Idle,
            pointer: None,
            keyboard_target: None,
            space: false,
            whole: false,
        }
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }
    /// Whether a click takes a whole screen.
    pub fn takes_screens(&self) -> bool {
        self.mode == Mode::FullScreen || self.whole
    }
    pub fn pointer(&self) -> Option<(i32, i32)> {
        self.pointer
    }
    pub fn monitors(&self) -> &[Monitor] {
        &self.monitors
    }
    pub fn is_dragging(&self) -> bool {
        matches!(
            self.state,
            State::Drag { moved: true, .. } | State::Adjust { grab: Some(_), .. }
        )
    }
    pub fn is_adjusting(&self) -> bool {
        matches!(self.state, State::Adjust { .. })
    }

    /// The rectangle the user drew, if any.
    pub fn area(&self) -> Option<Rect> {
        match self.state {
            State::Drag {
                anchor,
                corner,
                moved: true,
            } => Some(between(anchor, corner)),
            State::Adjust { area, .. } => Some(area),
            _ => None,
        }
    }

    /// The window or monitor that a click would take.
    pub fn highlight(&self) -> Option<Highlight> {
        if self.area().is_some() {
            return None;
        }
        if self.takes_screens() {
            let m = match self.keyboard_target {
                Some(i) => self.monitors.get(i),
                None => self.monitor_under_pointer(),
            }?;
            let area = m.area.intersect(&self.desktop)?;
            return Some(Highlight {
                area,
                source: Source::Monitor { id: m.id.clone() },
                window: None,
            });
        }
        let w = match (self.keyboard_target, self.pointer) {
            (Some(i), _) => self.windows.get(i)?,
            (None, Some((x, y))) => self.windows.iter().find(|w| w.area.contains(x, y))?,
            (None, None) => return None,
        };
        let area = w.area.intersect(&self.desktop)?;
        let source = Source::Window {
            title: w.title.clone(),
            app: w.app.clone(),
        };
        Some(Highlight {
            area,
            source,
            window: Some(w.id),
        })
    }

    pub fn handle_at(&self, x: i32, y: i32) -> Option<Handle> {
        let State::Adjust { area, .. } = self.state else {
            return None;
        };
        let reach = (HANDLE_REACH * self.scale_at(x, y)).ceil() as i32;
        // Corners first, so they win on a small selection.
        let corners = HANDLES.iter().filter(|h| h.0 != 0 && h.1 != 0);
        let edges = HANDLES.iter().filter(|h| h.0 == 0 || h.1 == 0);
        corners
            .chain(edges)
            .find(|h| {
                let (hx, hy) = handle_position(area, **h);
                (hx - x).abs() <= reach && (hy - y).abs() <= reach
            })
            .copied()
    }

    pub fn handle(&mut self, input: Input) -> Outcome {
        match input {
            Input::Moved(x, y) => self.moved(self.clamp(x, y)),
            Input::Pressed(x, y) => self.pressed(self.clamp(x, y)),
            Input::Released { keep } => return self.released(keep),
            Input::Arrow { dx, dy, resize } => self.arrow(dx, dy, resize),
            Input::Space(down) => self.space = down,
            Input::Enter => return self.enter(),
            Input::Cancel => return Outcome::Cancelled,
            Input::SetMode(mode) => return self.set_mode(mode),
            Input::Run(command) => return Outcome::Run(command),
        }
        Outcome::Continue
    }

    fn moved(&mut self, to: (i32, i32)) {
        let old = self.pointer.replace(to).unwrap_or(to);
        if old != to {
            self.keyboard_target = None;
        }
        let (dx, dy) = (to.0 - old.0, to.1 - old.1);
        let slop = CLICK_SLOP * self.scale_at(to.0, to.1);
        match &mut self.state {
            State::Drag {
                anchor,
                corner,
                moved,
            } => {
                if self.space && *moved {
                    let area = between(*anchor, *corner);
                    let (dx, dy) = allowed_shift(area, self.desktop, dx, dy);
                    *anchor = (anchor.0 + dx, anchor.1 + dy);
                    *corner = (corner.0 + dx, corner.1 + dy);
                } else {
                    *corner = clamp_to(self.desktop, corner.0 + dx, corner.1 + dy);
                }
                let far = (corner.0 - anchor.0).abs().max((corner.1 - anchor.1).abs());
                *moved |= self.mode.draws() && far as f32 >= slop;
            }
            State::Adjust { area, grab } => match *grab {
                Some(Grab::Move(ox, oy)) => {
                    let (dx, dy) = (to.0 + ox - area.x, to.1 + oy - area.y);
                    *area = shifted(*area, self.desktop, dx, dy);
                }
                Some(Grab::Resize {
                    handle,
                    from,
                    offset,
                }) => {
                    let edge = (to.0 + offset.0, to.1 + offset.1);
                    *area = resized(from, handle, edge, self.desktop);
                }
                None if self.space => *area = shifted(*area, self.desktop, dx, dy),
                None => {}
            },
            State::Idle => {}
        }
    }

    fn pressed(&mut self, at: (i32, i32)) {
        self.moved(at);
        if let State::Adjust { area, .. } = self.state {
            let grab = if let Some(handle) = self.handle_at(at.0, at.1) {
                let (hx, hy) = handle_position(area, handle);
                Some(Grab::Resize {
                    handle,
                    from: area,
                    offset: (hx - at.0, hy - at.1),
                })
            } else if area.contains(at.0, at.1) {
                Some(Grab::Move(area.x - at.0, area.y - at.1))
            } else {
                None
            };
            if grab.is_some() {
                self.state = State::Adjust { area, grab };
                return;
            }
        }
        self.state = State::Drag {
            anchor: at,
            corner: at,
            moved: false,
        };
    }

    fn released(&mut self, keep: bool) -> Outcome {
        match self.state {
            State::Drag {
                anchor,
                corner,
                moved: true,
            } => {
                let area = between(anchor, corner);
                if keep {
                    self.state = State::Adjust { area, grab: None };
                    return Outcome::Continue;
                }
                self.finish(area, Source::Region, None)
            }
            State::Drag { moved: false, .. } => {
                self.state = State::Idle;
                match self.highlight() {
                    Some(h) if keep && self.mode.draws() => {
                        self.state = State::Adjust {
                            area: h.area,
                            grab: None,
                        };
                        Outcome::Continue
                    }
                    Some(h) => self.finish(h.area, h.source, h.window),
                    None => Outcome::Continue,
                }
            }
            State::Adjust { area, .. } => {
                self.state = State::Adjust { area, grab: None };
                Outcome::Continue
            }
            State::Idle => Outcome::Continue,
        }
    }

    fn arrow(&mut self, dx: i32, dy: i32, resize: bool) {
        match &mut self.state {
            State::Drag {
                anchor,
                corner,
                moved,
            } if self.mode.draws() => {
                *corner = clamp_to(self.desktop, corner.0 + dx, corner.1 + dy);
                *moved |= corner != anchor;
            }
            State::Adjust { area, .. } if resize => {
                let edge = (area.right() + dx, area.bottom() + dy);
                let edge = (edge.0.max(area.x + 1), edge.1.max(area.y + 1));
                *area = resized(*area, Handle(1, 1), edge, self.desktop);
            }
            State::Adjust { area, .. } => *area = shifted(*area, self.desktop, dx, dy),
            State::Idle if self.mode.draws() => {
                self.state = State::Adjust {
                    area: self.keyboard_start(),
                    grab: None,
                };
            }
            _ => self.next_target(dx + dy >= 0),
        }
    }

    /// Steps through windows or monitors with the arrow keys.
    fn next_target(&mut self, forward: bool) {
        let count = match self.takes_screens() {
            true => self.monitors.len(),
            false => self.windows.len(),
        };
        if count == 0 {
            return;
        }
        self.keyboard_target = Some(match (self.keyboard_target, forward) {
            (None, true) => 0,
            (None, false) => count - 1,
            (Some(i), true) => (i + 1) % count,
            (Some(i), false) => (i + count - 1) % count,
        });
    }

    /// Lets keyboard users select without a mouse: a rectangle around the pointer.
    fn keyboard_start(&self) -> Rect {
        let monitor = self
            .monitor_under_pointer()
            .map(|m| m.area)
            .unwrap_or(self.desktop);
        let (cx, cy) = self.pointer.unwrap_or((
            monitor.x + monitor.width as i32 / 2,
            monitor.y + monitor.height as i32 / 2,
        ));
        let scale = self.scale_at(cx, cy);
        let width = ((KEYBOARD_SIZE.0 * scale) as u32).clamp(1, monitor.width.max(1));
        let height = ((KEYBOARD_SIZE.1 * scale) as u32).clamp(1, monitor.height.max(1));
        let area = Rect::new(cx - width as i32 / 2, cy - height as i32 / 2, width, height);
        shifted(area, monitor, 0, 0)
    }

    fn enter(&mut self) -> Outcome {
        if let Some(area) = self.area() {
            return self.finish(area, Source::Region, None);
        }
        match self.highlight() {
            Some(h) => self.finish(h.area, h.source, h.window),
            None => Outcome::Continue,
        }
    }

    fn set_mode(&mut self, mode: Mode) -> Outcome {
        // "Full screen" while recording is chosen means: record a whole screen.
        self.whole = self.mode == Mode::Video && mode == Mode::FullScreen;
        let mode = match self.whole {
            true => Mode::Video,
            false => mode,
        };
        self.mode = mode;
        self.keyboard_target = None;
        if !mode.draws() || !self.is_adjusting() {
            self.state = State::Idle;
        }
        // With one monitor there is nothing left to choose.
        if self.takes_screens() && self.monitors.len() == 1 {
            return self.enter();
        }
        Outcome::Continue
    }

    fn finish(&self, area: Rect, source: Source, window: Option<u64>) -> Outcome {
        match area.intersect(&self.desktop) {
            Some(area) => Outcome::Finished(Choice {
                area,
                source,
                mode: self.mode,
                window,
            }),
            None => Outcome::Continue,
        }
    }

    fn monitor_under_pointer(&self) -> Option<&Monitor> {
        self.pointer
            .and_then(|(x, y)| self.monitors.iter().find(|m| m.area.contains(x, y)))
            .or_else(|| self.monitors.iter().find(|m| m.primary))
            .or_else(|| self.monitors.first())
    }

    fn scale_at(&self, x: i32, y: i32) -> f32 {
        self.monitors
            .iter()
            .find(|m| m.area.contains(x, y))
            .map_or(1.0, |m| m.scale)
    }

    fn clamp(&self, x: i32, y: i32) -> (i32, i32) {
        clamp_to(self.desktop, x, y)
    }
}

/// The point on the edge between pixels where a handle sits.
pub fn handle_position(area: Rect, handle: Handle) -> (i32, i32) {
    let along = |start: i32, size: u32, side: i8| match side {
        -1 => start,
        0 => start + size as i32 / 2,
        _ => start + size as i32,
    };
    (
        along(area.x, area.width, handle.0),
        along(area.y, area.height, handle.1),
    )
}

fn clamp_to(area: Rect, x: i32, y: i32) -> (i32, i32) {
    (
        x.clamp(area.x, (area.right() - 1).max(area.x)),
        y.clamp(area.y, (area.bottom() - 1).max(area.y)),
    )
}

/// The rectangle that holds both corner pixels.
fn between(a: (i32, i32), b: (i32, i32)) -> Rect {
    Rect::new(
        a.0.min(b.0),
        a.1.min(b.1),
        a.0.abs_diff(b.0) + 1,
        a.1.abs_diff(b.1) + 1,
    )
}

fn allowed_shift(area: Rect, bounds: Rect, dx: i32, dy: i32) -> (i32, i32) {
    let axis =
        |start: i32, end: i32, low: i32, high: i32, d: i32| d.min(high - end).max(low - start);
    (
        axis(area.x, area.right(), bounds.x, bounds.right(), dx),
        axis(area.y, area.bottom(), bounds.y, bounds.bottom(), dy),
    )
}

fn shifted(area: Rect, bounds: Rect, dx: i32, dy: i32) -> Rect {
    let (dx, dy) = allowed_shift(area, bounds, dx, dy);
    Rect {
        x: area.x + dx,
        y: area.y + dy,
        ..area
    }
}

/// Moves the edges of `handle` to `edge`. An edge that passes the opposite one swaps with it.
fn resized(from: Rect, handle: Handle, edge: (i32, i32), bounds: Rect) -> Rect {
    let axis = |start: i32, end: i32, side: i8, to: i32, low: i32, high: i32| {
        let fixed = match side {
            0 => return (start, end),
            -1 => end,
            _ => start,
        };
        let to = to.clamp(low, high);
        let (a, b) = (fixed.min(to), fixed.max(to));
        match (a == b, b < high) {
            (false, _) => (a, b),
            (true, true) => (a, b + 1),
            (true, false) => (a - 1, b),
        }
    };
    let (l, r) = axis(
        from.x,
        from.right(),
        handle.0,
        edge.0,
        bounds.x,
        bounds.right(),
    );
    let (t, b) = axis(
        from.y,
        from.bottom(),
        handle.1,
        edge.1,
        bounds.y,
        bounds.bottom(),
    );
    Rect::new(l, t, l.abs_diff(r), t.abs_diff(b))
}

/// Pixels that one press of an arrow key moves.
pub fn arrow_step(shift: bool) -> i32 {
    if shift {
        10
    } else {
        1
    }
}
