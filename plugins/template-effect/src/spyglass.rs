//! The Spyglass functions with a safe Rust face. Copy this file into your own plugin.
//! See `docs/plugin-authoring.md`.

#[link(wasm_import_module = "spyglass-0.1")]
extern "C" {
    #[link_name = "width"]
    fn host_width() -> u32;
    #[link_name = "height"]
    fn host_height() -> u32;
    #[link_name = "read_rows"]
    fn host_read_rows(first: u32, count: u32, to: *mut u8);
    #[link_name = "write_rows"]
    fn host_write_rows(first: u32, count: u32, from: *const u8);
    #[link_name = "setting_number"]
    fn host_setting_number(id: *const u8, id_length: usize) -> f64;
}

/// In pixels. A row has four bytes per pixel: red, green, blue and alpha.
pub fn width() -> u32 {
    unsafe { host_width() }
}

/// In rows, for the whole image and not only for this call.
#[allow(dead_code)]
pub fn height() -> u32 {
    unsafe { host_height() }
}

/// Fills `rows` from the original image, starting at row `first`. Any row may be read.
pub fn read_rows(first: u32, rows: &mut [u8]) {
    unsafe { host_read_rows(first, count(rows), rows.as_mut_ptr()) }
}

/// Stores finished rows. Only rows of the current call may be written.
pub fn write_rows(first: u32, rows: &[u8]) {
    unsafe { host_write_rows(first, count(rows), rows.as_ptr()) }
}

/// A slider, a toggle (0 or 1) or a colour (0xRRGGBBAA).
pub fn number(id: &str) -> f64 {
    unsafe { host_setting_number(id.as_ptr(), id.len()) }
}

pub fn color(id: &str) -> [u8; 4] {
    (number(id) as u32).to_be_bytes()
}

fn count(rows: &[u8]) -> u32 {
    let row = width() as usize * 4;
    assert!(rows.len() % row == 0, "whole rows only");
    (rows.len() / row) as u32
}
