//! One native window with a pixel buffer and its accessibility adapter. Dropping it frees both.
use crate::{app::UserEvent, blit::Target};
use anyhow::{anyhow, Result};
use spyglass_core::Rect;
use std::{cell::Cell, num::NonZeroU32, rc::Rc};
use winit::{
    dpi::{PhysicalPosition, PhysicalSize},
    event::InnerSizeWriter,
    event_loop::{ActiveEventLoop, EventLoopProxy},
    window::{Window, WindowAttributes, WindowLevel},
};

const PLACE_TRIES: u32 = 4;

pub struct Screen {
    surface: softbuffer::Surface<Rc<Window>, Rc<Window>>,
    pub window: Rc<Window>,
    pub adapter: accesskit_winit::Adapter,
    is_painted: bool,
    /// Where the window belongs, in real pixels.
    area: Cell<Rect>,
}

/// A window without a frame, above all others. It starts hidden.
pub fn attributes(title: &str, area: Rect) -> WindowAttributes {
    let base = Window::default_attributes()
        .with_title(title)
        .with_decorations(false)
        .with_resizable(false)
        .with_visible(false)
        .with_window_level(WindowLevel::AlwaysOnTop)
        .with_position(PhysicalPosition::new(area.x, area.y))
        .with_inner_size(PhysicalSize::new(area.width, area.height));
    #[cfg(windows)]
    let base = {
        use winit::platform::windows::WindowAttributesExtWindows;
        base.with_skip_taskbar(true).with_drag_and_drop(false)
    };
    base
}

/// Round corners and a system shadow, for small windows.
pub fn floating(attributes: WindowAttributes) -> WindowAttributes {
    #[cfg(windows)]
    let attributes = {
        use winit::platform::windows::{CornerPreference, WindowAttributesExtWindows};
        attributes
            .with_corner_preference(CornerPreference::Round)
            .with_undecorated_shadow(true)
    };
    attributes
}

impl Screen {
    pub fn new(
        event_loop: &ActiveEventLoop,
        attributes: WindowAttributes,
        proxy: &EventLoopProxy<UserEvent>,
        area: Rect,
    ) -> Result<Self> {
        let window = Rc::new(event_loop.create_window(attributes)?);
        let adapter =
            accesskit_winit::Adapter::with_event_loop_proxy(event_loop, &window, proxy.clone());
        let failed = |e: softbuffer::SoftBufferError| anyhow!("{e}");
        let context = softbuffer::Context::new(window.clone()).map_err(failed)?;
        let surface = softbuffer::Surface::new(&context, window.clone()).map_err(failed)?;
        let this = Self {
            surface,
            window,
            adapter,
            is_painted: false,
            area: Cell::new(area),
        };
        this.place(area);
        Ok(this)
    }

    /// Sets exact pixels. Every step can bring the window to a monitor with another scale, and then
    /// the toolkit resizes and shifts it at once. So this looks again until nothing changes.
    /// Returns whether anything did.
    pub fn place(&self, area: Rect) -> bool {
        self.area.set(area);
        let size = PhysicalSize::new(area.width, area.height);
        let position = PhysicalPosition::new(area.x, area.y);
        let mut changed = false;
        for _ in 0..PLACE_TRIES {
            let moves = self.window.outer_position().is_ok_and(|p| p != position);
            let grows = self.window.inner_size() != size;
            if !moves && !grows {
                break;
            }
            changed = true;
            // First the place: it decides the scale, and so whether the size changes again.
            if moves {
                self.window.set_outer_position(position);
            }
            if self.window.inner_size() != size {
                let _ = self.window.request_inner_size(size);
            }
        }
        changed
    }

    /// Repairs what showing the window may have changed.
    pub fn settle(&self) -> bool {
        self.place(self.area.get())
    }

    /// Keeps the size in real pixels when the window comes to a monitor with another scale, or when
    /// the user changes the scale. What we draw is made for exactly this size.
    pub fn keep_size(&self, writer: &mut InnerSizeWriter) {
        let area = self.area.get();
        let _ = writer.request_inner_size(PhysicalSize::new(area.width, area.height));
    }

    /// Makes the pixel buffer and touches all of it. Windows hands out the memory at the first touch,
    /// so doing this while the screen is copied saves that time when the picture is there.
    pub fn prepare(&mut self) {
        let size = self.window.inner_size();
        if let (Some(w), Some(h)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) {
            if self.surface.resize(w, h).is_ok() {
                if let Ok(mut buffer) = self.surface.buffer_mut() {
                    buffer.fill(0);
                }
            }
        }
    }

    /// Paints and shows the changed parts. `None` means everything.
    pub fn draw(
        &mut self,
        changed: Option<&[Rect]>,
        mut paint: impl FnMut(&mut Target, Rect),
    ) -> Result<()> {
        let size = self.window.inner_size();
        let (Some(w), Some(h)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) else {
            return Ok(());
        };
        let failed = |e: softbuffer::SoftBufferError| anyhow!("{e}");
        self.surface.resize(w, h).map_err(failed)?;
        let mut buffer = self.surface.buffer_mut().map_err(failed)?;
        let whole = [Rect::new(0, 0, size.width, size.height)];
        // Age 1: the buffer still holds the last picture. Otherwise it must be painted again.
        let parts = match changed {
            Some(parts) if buffer.age() == 1 => parts,
            _ => &whole,
        };
        let mut target = Target {
            pixels: &mut buffer,
            width: size.width,
            height: size.height,
        };
        for part in parts {
            paint(&mut target, *part);
        }
        let damage: Vec<softbuffer::Rect> = parts
            .iter()
            .filter_map(|p| p.intersect(&whole[0]))
            .filter_map(|p| {
                Some(softbuffer::Rect {
                    x: p.x as u32,
                    y: p.y as u32,
                    width: NonZeroU32::new(p.width)?,
                    height: NonZeroU32::new(p.height)?,
                })
            })
            .collect();
        buffer.present_with_damage(&damage).map_err(failed)?;
        self.is_painted = true;
        Ok(())
    }

    /// Makes the window visible with the picture that `draw` prepared, without an empty moment.
    pub fn show(&mut self) {
        self.window.set_visible(true);
        self.present();
    }

    /// Shows the finished picture again. False when there is none.
    pub fn present(&mut self) -> bool {
        // Asking softbuffer for a buffer without a size is a panic.
        if !self.is_painted {
            return false;
        }
        match self.surface.buffer_mut() {
            Ok(buffer) if buffer.age() == 1 => buffer.present().is_ok(),
            _ => false,
        }
    }

    /// The raw handle for `NativeWindows`.
    pub fn handle(&self) -> Option<isize> {
        use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
        match self.window.window_handle().ok()?.as_raw() {
            RawWindowHandle::Win32(handle) => Some(handle.hwnd.get()),
            _ => None,
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use windows::Win32::{
        Foundation::{HWND, LPARAM, RECT, WPARAM},
        UI::WindowsAndMessaging::{SendMessageW, WM_DPICHANGED},
    };
    use winit::{
        application::ApplicationHandler, event::WindowEvent, event_loop::EventLoop,
        platform::windows::EventLoopBuilderExtWindows, window::WindowId,
    };

    /// In percent, and used only once.
    const LAST: i32 = 225;
    const AREA: Rect = Rect::new(60, 70, 300, 200);

    /// What Windows sends when a window comes to a monitor with this scale.
    fn change_scale(window: isize, percent: i32) {
        let dpi = 96 * percent / 100;
        let suggested = RECT {
            left: AREA.x + 13,
            top: AREA.y + 9,
            right: AREA.x + 13 + AREA.width as i32 * percent / 100,
            bottom: AREA.y + 9 + AREA.height as i32 * percent / 100,
        };
        // SAFETY: our own window, which outlives the call, and the rectangle lives during the call.
        unsafe {
            SendMessageW(
                HWND(window as *mut _),
                WM_DPICHANGED,
                Some(WPARAM((dpi | dpi << 16) as usize)),
                Some(LPARAM(&raw const suggested as isize)),
            );
        }
    }

    fn area(screen: &Screen) -> Rect {
        let (p, s) = (
            screen.window.outer_position().unwrap(),
            screen.window.inner_size(),
        );
        Rect::new(p.x, p.y, s.width, s.height)
    }

    #[derive(Default)]
    struct Bench {
        screen: Option<Screen>,
        proxy: Option<EventLoopProxy<UserEvent>>,
        /// The size at the end. The toolkit swallows a panic at that moment.
        last: Option<(u32, u32)>,
    }

    impl ApplicationHandler<UserEvent> for Bench {
        fn resumed(&mut self, event_loop: &ActiveEventLoop) {
            let proxy = self.proxy.take().unwrap();
            for look in [
                attributes("test", AREA),
                floating(attributes("test", AREA)).with_active(false),
            ] {
                let screen = Screen::new(event_loop, look, &proxy, AREA).unwrap();
                assert_eq!(area(&screen), AREA);
                // While we work, the toolkit cannot ask us: it scales the window by itself.
                for percent in [200, 125, 150, 100] {
                    change_scale(screen.handle().unwrap(), percent);
                    screen.settle();
                    assert_eq!(area(&screen), AREA, "at {percent}%");
                }
                assert!(!screen.settle());
                self.screen = Some(screen);
            }
            // The user changes the scale or drags a pin: this comes while nothing else runs.
            let window = self.screen.as_ref().unwrap().handle().unwrap();
            std::thread::spawn(move || change_scale(window, LAST));
        }
        fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
            if let WindowEvent::ScaleFactorChanged {
                scale_factor,
                mut inner_size_writer,
            } = event
            {
                let screen = self.screen.as_ref().unwrap();
                screen.keep_size(&mut inner_size_writer);
                if scale_factor == f64::from(LAST) / 100.0 {
                    event_loop.exit();
                }
            }
        }
        fn exiting(&mut self, _: &ActiveEventLoop) {
            let now = area(self.screen.as_ref().unwrap());
            self.last = Some((now.width, now.height));
        }
    }

    /// Hidden windows and messages to ourselves: no second monitor is needed.
    #[test]
    fn a_window_keeps_its_pixels_when_the_scale_changes() {
        let event_loop = EventLoop::<UserEvent>::with_user_event()
            .with_any_thread(true)
            .build()
            .unwrap();
        let mut bench = Bench {
            proxy: Some(event_loop.create_proxy()),
            ..Bench::default()
        };
        event_loop.run_app(&mut bench).unwrap();
        assert_eq!(bench.last, Some((AREA.width, AREA.height)));
    }
}
