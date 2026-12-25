//! The overlay: the frozen screen, dimmed outside the selection, with the mode bar. It knows
//! nothing about windows. Each monitor window asks what changed and paints that part.
mod bar;
#[cfg(test)]
mod layouts;
mod lens;
#[cfg(test)]
mod tests;

use crate::{
    blit::{grow, sides, without, Sprite, Target},
    canvas::Canvas,
    text::{Fonts, Weight},
    widgets::{self, Attention, Control},
};
use bar::Bar;
use spyglass_core::keyboard::Keyboard;
use spyglass_core::Rect;
use spyglass_ui_model::{
    commands::Available,
    flow::Frozen,
    palette::{Palette, Rgb},
    selection::{
        arrow_step, handle_position, Handle, Input, Mode, Outcome, Selector, Source, HANDLES,
    },
};
use std::sync::Arc;
use winit::{
    keyboard::{Key, ModifiersState, NamedKey},
    window::CursorIcon,
};

/// Marks on the picture look the same in both themes, because the picture can have any colour.
const CHIP: Rgb = [20, 29, 43];
const CHIP_TEXT: Rgb = [240, 244, 249];
const CHIP_MUTED: Rgb = [178, 190, 206];
const MARK: Rgb = [86, 218, 207];

/// What one monitor shows. Comparing two scenes tells what to paint again.
#[derive(Default)]
struct Scene {
    /// The part that is not dimmed, in window pixels. It can reach beyond the window.
    bright: Option<Rect>,
    /// A window or monitor under the pointer, not a drawn selection.
    highlight: bool,
    handles: bool,
    label: Option<(LabelKey, Sprite)>,
    lens: Option<((i32, i32), Sprite)>,
    bar: Option<(bar::Key, Sprite)>,
}

type LabelKey = (Rect, String);

struct View {
    area: Rect,
    scale: f32,
    scene: Scene,
    painted: bool,
}

pub struct Overlay {
    frozen: Arc<Frozen>,
    selector: Selector,
    available: Available,
    fonts: Fonts,
    palette: &'static Palette,
    views: Vec<View>,
    bar: Option<Bar>,
    attention: Attention,
    pointer_monitor: Option<usize>,
    pressed: bool,
}

/// Ctrl, or Command on a Mac, where a click with Ctrl means a right click.
fn main_key(modifiers: ModifiersState) -> bool {
    match Keyboard::HERE {
        Keyboard::Pc => modifiers.control_key(),
        Keyboard::Mac => modifiers.super_key(),
    }
}

impl Overlay {
    pub fn new(
        frozen: Arc<Frozen>,
        mode: Mode,
        available: Available,
        palette: &'static Palette,
        fonts: Fonts,
    ) -> Self {
        let selector = Selector::new(
            frozen.frame.area,
            frozen.monitors.clone(),
            frozen.windows.clone(),
            mode,
        );
        let view = |m: &spyglass_platform::Monitor| View {
            area: m.area,
            scale: m.scale,
            scene: Scene::default(),
            painted: false,
        };
        Self {
            views: frozen.monitors.iter().map(view).collect(),
            frozen,
            selector,
            available,
            fonts,
            palette,
            bar: None,
            attention: Attention::default(),
            pointer_monitor: None,
            pressed: false,
        }
    }

    /// As they were when the screen was frozen.
    pub fn monitors(&self) -> &[spyglass_platform::Monitor] {
        self.selector.monitors()
    }

    pub fn area(&self, monitor: usize) -> Rect {
        self.views[monitor].area
    }
    pub fn scale(&self, monitor: usize) -> f32 {
        self.views[monitor].scale
    }
    /// Before the first picture: a window tells which theme the system uses.
    pub fn set_palette(&mut self, palette: &'static Palette) {
        self.palette = palette;
    }

    /// The bar is where the pointer is, and on the main monitor before the pointer moves. That
    /// monitor also gets the keyboard at first.
    pub fn bar_monitor(&self) -> usize {
        let main = || {
            self.frozen
                .monitors
                .iter()
                .position(|m| m.primary)
                .unwrap_or(0)
        };
        self.pointer_monitor.unwrap_or_else(main)
    }

    pub fn set_mode(&mut self, mode: Mode) -> Outcome {
        self.selector.handle(Input::SetMode(mode))
    }

    /// The pointer in window pixels. It can lie outside the window during a drag.
    pub fn pointer(&mut self, monitor: usize, x: f64, y: f64) -> Outcome {
        self.pointer_monitor = Some(monitor);
        let view = &self.views[monitor];
        let (px, py) = (x.floor() as i32, y.floor() as i32);
        self.attention.hover = match &self.bar {
            Some(bar) if bar.monitor == monitor && !self.pressed => bar.hit(px, py),
            _ => None,
        };
        self.selector
            .handle(Input::Moved(view.area.x + px, view.area.y + py))
    }

    pub fn press(&mut self, down: bool, modifiers: ModifiersState) -> Outcome {
        if !down {
            if std::mem::take(&mut self.pressed) {
                return self.selector.handle(Input::Released {
                    keep: main_key(modifiers),
                });
            }
            return match self.attention.hover {
                Some(i) if self.over_bar() => self.activate(i),
                _ => Outcome::Continue,
            };
        }
        if self.over_bar() {
            return Outcome::Continue;
        }
        self.attention.focus = None;
        let Some((x, y)) = self.selector.pointer() else {
            return Outcome::Continue;
        };
        self.pressed = true;
        self.selector.handle(Input::Pressed(x, y))
    }

    pub fn cancel(&mut self) -> Outcome {
        self.selector.handle(Input::Cancel)
    }

    pub fn key(
        &mut self,
        key: &Key,
        down: bool,
        repeat: bool,
        modifiers: ModifiersState,
    ) -> Outcome {
        let focused = self.attention.focus.filter(|_| self.bar.is_some());
        if let (Key::Named(NamedKey::Space), None) = (key, focused) {
            return self.selector.handle(Input::Space(down));
        }
        if !down {
            return Outcome::Continue;
        }
        let step = arrow_step(modifiers.shift_key());
        let arrow = |dx: i32, dy: i32| Input::Arrow {
            dx: dx * step,
            dy: dy * step,
            resize: main_key(modifiers),
        };
        let input = match key {
            Key::Named(NamedKey::Escape) => Input::Cancel,
            Key::Named(NamedKey::Tab) => {
                let count = self.bar.as_ref().map_or(0, |b| b.controls.len());
                self.attention.step(count, modifiers.shift_key());
                return Outcome::Continue;
            }
            Key::Named(NamedKey::Enter | NamedKey::Space) if repeat => return Outcome::Continue,
            Key::Named(NamedKey::Enter | NamedKey::Space) => match focused {
                Some(i) => return self.activate(i),
                None => Input::Enter,
            },
            Key::Named(NamedKey::ArrowLeft) => arrow(-1, 0),
            Key::Named(NamedKey::ArrowRight) => arrow(1, 0),
            Key::Named(NamedKey::ArrowUp) => arrow(0, -1),
            Key::Named(NamedKey::ArrowDown) => arrow(0, 1),
            Key::Character(text)
                if !repeat
                    && !main_key(modifiers)
                    && !modifiers.control_key()
                    && !modifiers.alt_key() =>
            {
                match bar::local(text, self.available, self.frozen.monitors.len()) {
                    Some(input) => input,
                    None => return Outcome::Continue,
                }
            }
            _ => return Outcome::Continue,
        };
        self.selector.handle(input)
    }

    /// Runs a control of the bar, also for a screen reader.
    pub fn activate(&mut self, control: usize) -> Outcome {
        let action = self
            .bar
            .as_ref()
            .and_then(|b| b.controls.get(control))
            .map(|c| c.action);
        action.map_or(Outcome::Continue, |input| self.selector.handle(input))
    }

    /// The controls of the bar and the focused one, when the bar is on this monitor.
    pub fn controls(&self, monitor: usize) -> (&[Control<Input>], Option<usize>) {
        match &self.bar {
            Some(bar) if bar.monitor == monitor => (&bar.controls, self.attention.focus),
            _ => (&[], None),
        }
    }

    fn over_bar(&self) -> bool {
        let (Some(bar), Some((x, y))) = (&self.bar, self.selector.pointer()) else {
            return false;
        };
        let origin = self.views[bar.monitor].area;
        self.pointer_monitor == Some(bar.monitor) && bar.area.contains(x - origin.x, y - origin.y)
    }

    pub fn cursor(&self) -> CursorIcon {
        if self.over_bar() && !self.pressed {
            return CursorIcon::Default;
        }
        let Some((x, y)) = self.selector.pointer() else {
            return CursorIcon::Crosshair;
        };
        if self.selector.mode() == Mode::Window || self.selector.takes_screens() {
            return CursorIcon::Pointer;
        }
        match self.selector.handle_at(x, y) {
            Some(Handle(0, _)) => CursorIcon::NsResize,
            Some(Handle(_, 0)) => CursorIcon::EwResize,
            Some(Handle(a, b)) if a == b => CursorIcon::NwseResize,
            Some(_) => CursorIcon::NeswResize,
            None if self.selector.is_adjusting()
                && self.selector.area().is_some_and(|a| a.contains(x, y)) =>
            {
                CursorIcon::Move
            }
            None => CursorIcon::Crosshair,
        }
    }

    /// Prepares the new look of one monitor and returns the parts that changed, in window pixels.
    pub fn update(&mut self, monitor: usize) -> Vec<Rect> {
        self.update_bar();
        let new = self.scene(monitor);
        let view = &mut self.views[monitor];
        let whole = Rect::new(0, 0, view.area.width, view.area.height);
        let old = std::mem::replace(&mut view.scene, new);
        if !std::mem::replace(&mut view.painted, true) {
            return vec![whole];
        }
        let new = &view.scene;
        let mut changed = Vec::new();
        let edges = (old.highlight, old.handles) != (new.highlight, new.handles);
        if old.bright != new.bright || edges {
            let (a, b) = (
                old.bright.unwrap_or_default(),
                new.bright.unwrap_or_default(),
            );
            changed.extend(without(a, b));
            changed.extend(without(b, a));
            let reach = edge_reach(view.scale);
            for area in [a, b].into_iter().filter(|r| !r.is_empty()) {
                changed.extend(sides(grow(area, reach), 2 * reach));
            }
        }
        let same = |a: Option<&Sprite>, b: Option<&Sprite>, equal: bool| match (a, b) {
            (None, None) => vec![],
            _ if equal => vec![],
            (a, b) => a.into_iter().chain(b).map(Sprite::area).collect(),
        };
        let pick = |s: &Scene| s.label.as_ref().map(|(k, _)| k.clone());
        let equal = pick(&old) == pick(new);
        changed.extend(same(
            old.label.as_ref().map(|l| &l.1),
            new.label.as_ref().map(|l| &l.1),
            equal,
        ));
        let equal = old.lens.as_ref().map(|l| l.0) == new.lens.as_ref().map(|l| l.0)
            && old.lens.as_ref().map(|l| l.1.area()) == new.lens.as_ref().map(|l| l.1.area());
        changed.extend(same(
            old.lens.as_ref().map(|l| &l.1),
            new.lens.as_ref().map(|l| &l.1),
            equal,
        ));
        let equal = old.bar.as_ref().map(|l| l.0) == new.bar.as_ref().map(|l| l.0);
        changed.extend(same(
            old.bar.as_ref().map(|l| &l.1),
            new.bar.as_ref().map(|l| &l.1),
            equal,
        ));
        changed
            .into_iter()
            .filter_map(|r| r.intersect(&whole))
            .collect()
    }

    /// Paints everything inside `clip`.
    pub fn paint(&self, monitor: usize, target: &mut Target, clip: Rect) {
        let view = &self.views[monitor];
        let scene = &view.scene;
        let origin = self.frozen.frame.area;
        let corner = (view.area.x - origin.x, view.area.y - origin.y);
        target.picture(&self.frozen.frame.image, corner, scene.bright, clip);
        if let Some(bright) = scene.bright {
            let px = |points: f32| ((points * view.scale).round() as u32).max(1);
            if scene.highlight {
                target.outline(bright, clip, px(3.0), MARK, 255);
                let inner = grow_less(bright, px(3.0));
                target.outline(inner, clip, px(1.0), [0; 3], 150);
            } else {
                let line = px(1.5);
                target.outline(grow(bright, line), clip, line, MARK, 255);
                target.outline(grow(bright, line + px(1.0)), clip, px(1.0), [0; 3], 170);
            }
            if scene.handles {
                for handle in HANDLES {
                    let (x, y) = handle_position(bright, handle);
                    let half = px(4.5);
                    let knob = Rect::new(x - half as i32, y - half as i32, 2 * half, 2 * half);
                    target.fill(grow(knob, px(1.0)), clip, [0; 3], 150);
                    target.fill(knob, clip, [255; 3], 255);
                    target.outline(knob, clip, px(1.5), [0, 109, 119], 255);
                }
            }
        }
        for sprite in [
            scene.label.as_ref().map(|l| &l.1),
            scene.lens.as_ref().map(|l| &l.1),
            scene.bar.as_ref().map(|l| &l.1),
        ]
        .into_iter()
        .flatten()
        {
            target.sprite(sprite, clip);
        }
    }

    fn update_bar(&mut self) {
        let monitor = self.bar_monitor();
        if self.selector.is_dragging() {
            self.bar = None;
            return;
        }
        let view = &self.views[monitor];
        let screen = (view.area.width, view.area.height);
        let bar = Bar::new(
            monitor,
            screen,
            view.scale,
            &self.selector,
            self.available,
            &self.fonts,
        );
        // Another set of controls: the old position of the focus means nothing.
        if self
            .bar
            .as_ref()
            .is_some_and(|old| old.controls.len() != bar.controls.len())
        {
            self.attention = Attention::default();
        }
        self.bar = Some(bar);
    }

    fn scene(&mut self, monitor: usize) -> Scene {
        let old = &mut self.views[monitor].scene;
        let (old_label, old_lens, old_bar) = (old.label.take(), old.lens.take(), old.bar.take());
        // The old sprites stay in the old scene for comparison, so equal ones are copied.
        let keep = (old_label.clone(), old_lens.clone(), old_bar.clone());
        (old.label, old.lens, old.bar) = keep;

        let view = &self.views[monitor];
        let highlight = self.selector.highlight();
        let area = self.selector.area().or(highlight.as_ref().map(|h| h.area));
        let local = |r: Rect| Rect::new(r.x - view.area.x, r.y - view.area.y, r.width, r.height);
        let label = area.filter(|a| a.intersect(&view.area).is_some()).map(|a| {
            let name = match highlight.as_ref().map(|h| &h.source) {
                Some(Source::Window { title, .. }) => title.clone(),
                Some(_) => "This screen".into(),
                None => String::new(),
            };
            let key = (local(a), name);
            match old_label {
                Some((old, sprite)) if old == key => (key, sprite),
                _ => {
                    let sprite = self.label(view, &key);
                    (key, sprite)
                }
            }
        });
        let lens = lens::wanted(self, monitor).map(|pointer| {
            let place = lens::place(view, pointer, area.map(local));
            match old_lens {
                Some((old, sprite)) if old == pointer => (
                    pointer,
                    Sprite {
                        x: place.0,
                        y: place.1,
                        ..sprite
                    },
                ),
                _ => (pointer, lens::draw(self, view, pointer, place)),
            }
        });
        let bar = self
            .bar
            .as_ref()
            .filter(|b| b.monitor == monitor)
            .map(|bar| {
                let key = bar.key(self.attention);
                match old_bar {
                    Some((old, sprite)) if old == key => (key, sprite),
                    _ => (key, bar.draw(&self.fonts, self.palette, self.attention)),
                }
            });
        Scene {
            bright: area.map(local),
            highlight: highlight.is_some(),
            handles: self.selector.is_adjusting(),
            label,
            lens,
            bar,
        }
    }

    /// Size in real pixels, with the window title when there is one.
    fn label(&self, view: &View, (bright, name): &LabelKey) -> Sprite {
        let size = format!("{} × {}", bright.width, bright.height);
        let (scale, em) = (view.scale, 12.5 * view.scale);
        let name = self.fonts.shorten(name, em, Weight::Regular, 320.0 * scale);
        let size_width = self.fonts.width(&size, em, Weight::Semibold) / scale;
        let name_width = self.fonts.width(&name, em, Weight::Regular) / scale;
        let gap = if name.is_empty() { 0.0 } else { 8.0 };
        let (width, height) = ((name_width + gap + size_width + 14.0).ceil(), 23.0);
        let mut canvas = Canvas::new(width, height, scale, &self.fonts);
        let whole = crate::canvas::Area::new(0.0, 0.0, width, height);
        canvas.fill(whole, 4.0, CHIP);
        canvas.text(
            &name,
            7.0,
            whole.middle(),
            12.5,
            Weight::Regular,
            CHIP_MUTED,
        );
        let x = 7.0 + name_width + gap;
        canvas.text(&size, x, whole.middle(), 12.5, Weight::Semibold, CHIP_TEXT);

        // Above the selection, else inside it.
        let px = |points: f32| (points * scale).round() as i32;
        let (w, h) = (canvas.pixmap.width() as i32, canvas.pixmap.height() as i32);
        let above = bright.y - h - px(8.0);
        let outside = above >= px(4.0);
        let y = if outside {
            above
        } else {
            (bright.y + px(10.0)).max(px(4.0))
        };
        let x = if outside {
            bright.x
        } else {
            bright.x + px(10.0)
        };
        let x = x.min(view.area.width as i32 - w - px(4.0)).max(px(4.0));
        Sprite {
            x,
            y,
            pixmap: canvas.pixmap,
        }
    }

    /// The colour of a desktop pixel.
    fn colour_at(&self, x: i32, y: i32) -> Option<Rgb> {
        let origin = self.frozen.frame.area;
        let (x, y) = (
            u32::try_from(x - origin.x).ok()?,
            u32::try_from(y - origin.y).ok()?,
        );
        self.frozen
            .frame
            .image
            .pixel(x, y)
            .map(|[r, g, b, _]| [r, g, b])
    }
}

/// How far lines and handles reach from the edge of the selection, in pixels.
fn edge_reach(scale: f32) -> u32 {
    (7.0 * scale).ceil() as u32
}

fn grow_less(r: Rect, by: u32) -> Rect {
    let d = by as i32;
    Rect::new(
        r.x + d,
        r.y + d,
        r.width.saturating_sub(2 * by),
        r.height.saturating_sub(2 * by),
    )
}

fn hit<T>(controls: &[Control<T>], x: f32, y: f32) -> Option<usize> {
    widgets::at(controls, x, y)
}
