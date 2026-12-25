//! The one place that chooses the real operating-system backend.
use anyhow::Result;
use spyglass_core::Rect;
use spyglass_platform::Monitor;
use spyglass_ui_model::backend::{AskSavePath, HotkeyStart, NativeWindows, Services, SnippingKey};
use std::sync::Arc;

struct System;

impl NativeWindows for System {
    fn make_tool_window(&self, window: isize, takes_focus: bool) -> Result<()> {
        spyglass_platform::make_tool_window(window, takes_focus)
    }
    fn set_opacity(&self, window: isize, opacity: f32) -> Result<()> {
        spyglass_platform::set_window_opacity(window, opacity)
    }
    fn show(&self, window: isize) -> Result<()> {
        spyglass_platform::show_window(window)
    }
    fn stays_on_top(&self) -> bool {
        spyglass_platform::capabilities().stay_on_top
    }
    fn exclude_from_capture(&self, window: isize) -> Result<()> {
        spyglass_platform::exclude_from_capture(window)
    }
    fn red_strips(&self, strips: &[Rect]) -> Result<Box<dyn std::any::Any>> {
        spyglass_platform::red_strips(strips)
    }
    fn work_area(&self, monitor: &Monitor) -> Result<Rect> {
        spyglass_platform::work_area(monitor.area)
    }
}

pub fn system() -> Services {
    let can = spyglass_platform::capabilities();
    Services {
        capture: spyglass_platform::screen_capture().into(),
        windows: can
            .list_windows
            .then(|| spyglass_platform::window_list().into()),
        clipboard: spyglass_platform::clipboard().into(),
        text: can
            .text_recognition
            .then(|| spyglass_platform::text_recognition().into()),
        hotkeys: can.global_hotkeys.then(|| -> HotkeyStart {
            Box::new(|wake| Ok(spyglass_platform::hotkeys(move || wake())?))
        }),
        native: can
            .window_help
            .then(|| -> Arc<dyn NativeWindows> { Arc::new(System) }),
        snipping_key: can.snipping_key.then_some(SnippingKey {
            is_on: spyglass_platform::print_screen_opens_snipping_tool,
            turn_off: || spyglass_platform::set_print_screen_opens_snipping_tool(false),
        }),
        save_dialog: can
            .save_dialog
            .then(|| -> AskSavePath { Arc::new(crate::save_as::ask_in_own_program) }),
        utc_offset_minutes: can
            .local_time
            .then_some(spyglass_platform::utc_offset_minutes as _),
    }
}
