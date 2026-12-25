//! The Windows clipboard. Pictures go out as PNG and as a classic bitmap, so that browsers, Office
//! and chat programs all find a form they accept.
use super::{dib, wide};
use crate::Clipboard;
use anyhow::{bail, ensure, Context, Result};
use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use image::{ExtendedColorType, ImageEncoder, ImageFormat};
use spyglass_core::Bitmap;
use std::time::Duration;
use windows::core::w;
use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND};
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::{
    GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE,
};
use windows::Win32::System::Ole::{CF_DIB, CF_DIBV5, CF_HDROP, CF_UNICODETEXT};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, HWND_MESSAGE, WINDOW_EX_STYLE, WINDOW_STYLE,
};

const ATTEMPTS: u32 = 20;
const PAUSE: Duration = Duration::from_millis(25);

/// What Explorer puts on the clipboard for a copied file: a `DROPFILES` header of 20 bytes, then
/// the paths as UTF-16, each ended by a zero, and one more zero.
fn file_list(file: &std::path::Path) -> Vec<u8> {
    use std::os::windows::ffi::OsStrExt;
    let mut bytes = vec![0u8; 20];
    // Where the paths start, and that they are wide.
    bytes[0] = 20;
    bytes[16] = 1;
    let wide = file.as_os_str().encode_wide().chain([0, 0]);
    bytes.extend(wide.flat_map(u16::to_le_bytes));
    bytes
}

/// Calls can wait half a second for another program, and encoding a large picture takes time too.
pub struct SystemClipboard;

impl Clipboard for SystemClipboard {
    fn set_image(&self, image: &Bitmap) -> Result<()> {
        // Prepare everything first: the old content stays when something fails here.
        let mut contents = vec![(png_format()?, Memory::new(&encode_png(image)?)?)];
        if !dib::is_opaque(image) {
            contents.push((CF_DIBV5.0.into(), Memory::new(&dib::encode_v5(image)?)?));
        }
        // Windows derives CF_BITMAP, and CF_DIBV5 for an opaque picture, from this one.
        contents.push((CF_DIB.0.into(), Memory::new(&dib::encode_opaque(image)?)?));
        replace(contents)
    }

    fn set_text(&self, text: &str) -> Result<()> {
        // Clipboard text ends at the first zero and uses Windows line ends.
        let text = text
            .replace('\0', "")
            .replace("\r\n", "\n")
            .replace('\n', "\r\n");
        let bytes: Vec<u8> = wide(&text).into_iter().flat_map(u16::to_le_bytes).collect();
        replace(vec![(CF_UNICODETEXT.0.into(), Memory::new(&bytes)?)])
    }

    fn set_file(&self, file: &std::path::Path) -> Result<()> {
        let data = Memory::new(&file_list(file))?;
        replace(vec![(CF_HDROP.0.into(), data)])
    }

    fn image(&self) -> Result<Option<Bitmap>> {
        // PNG first: it is the only form in which every program agrees about transparency.
        if let Some(data) = read_first(&[png_format()?])? {
            if let Ok(image) = decode_png(&data) {
                return Ok(Some(image));
            }
        }
        read_first(&[CF_DIB.0.into(), CF_DIBV5.0.into()])?
            .map(|data| dib::decode(&data).context("The copied picture could not be read"))
            .transpose()
    }
}

/// The content in whichever of `wanted` the program that copied put first. Windows lists the forms
/// that it derives itself after the original. The clipboard is closed again before decoding.
fn read_first(wanted: &[u32]) -> Result<Option<Vec<u8>>> {
    let clipboard = Open::new()?;
    let format = clipboard.formats().into_iter().find(|f| wanted.contains(f));
    format.map(|format| clipboard.read(format)).transpose()
}

fn png_format() -> Result<u32> {
    // SAFETY: a constant, zero-terminated name. Every program gets the same number for it.
    let format = unsafe { RegisterClipboardFormatW(w!("PNG")) };
    ensure!(
        format != 0,
        "Windows could not prepare the clipboard for images"
    );
    Ok(format)
}

fn encode_png(image: &Bitmap) -> Result<Vec<u8>> {
    ensure!(
        image.width() > 0 && image.height() > 0,
        "The picture is empty"
    );
    let mut out = Vec::new();
    PngEncoder::new_with_quality(&mut out, CompressionType::Fast, FilterType::Adaptive)
        .write_image(
            image.pixels(),
            image.width(),
            image.height(),
            ExtendedColorType::Rgba8,
        )?;
    Ok(out)
}

fn decode_png(data: &[u8]) -> Result<Bitmap> {
    let image = image::load_from_memory_with_format(data, ImageFormat::Png)?.into_rgba8();
    Bitmap::from_rgba(image.width(), image.height(), image.into_raw())
}

/// Puts `contents` on the clipboard in this order: programs often take the first they know.
fn replace(contents: Vec<(u32, Memory)>) -> Result<()> {
    let _clipboard = Open::new()?;
    // SAFETY: the clipboard is open and has an owner window.
    unsafe { EmptyClipboard() }.context("Windows could not clear the clipboard")?;
    for (format, memory) in contents {
        // SAFETY: movable memory in the layout that `format` prescribes. On success the clipboard
        // owns it, so we must not free it; on failure `memory` still does.
        unsafe { SetClipboardData(format, Some(HANDLE(memory.0 .0))) }
            .context("Windows could not place the copy on the clipboard")?;
        std::mem::forget(memory);
    }
    Ok(())
}

/// Movable global memory that is freed unless the clipboard takes it over.
struct Memory(HGLOBAL);

impl Memory {
    fn new(data: &[u8]) -> Result<Self> {
        ensure!(!data.is_empty(), "There is nothing to copy");
        // SAFETY: the block has `data.len()` bytes and is locked, hence in place, while we write.
        unsafe {
            let memory = Self(
                GlobalAlloc(GMEM_MOVEABLE, data.len()).context("Not enough memory for the copy")?,
            );
            let target = GlobalLock(memory.0);
            ensure!(!target.is_null(), "Not enough memory for the copy");
            std::ptr::copy_nonoverlapping(data.as_ptr(), target.cast(), data.len());
            let _ = GlobalUnlock(memory.0); // reports an "error" when the lock count reaches zero
            Ok(memory)
        }
    }
}

impl Drop for Memory {
    fn drop(&mut self) {
        // SAFETY: we still own the block; `replace` forgets blocks that it gave away.
        let _ = unsafe { GlobalFree(Some(self.0)) };
    }
}

/// `EmptyClipboard` makes this window the owner. Without an owner `SetClipboardData` may fail.
struct Owner(HWND);

impl Owner {
    fn new() -> Result<Self> {
        // SAFETY: "STATIC" is a system class, and a message-only window is never shown.
        let window = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                None,
                WINDOW_STYLE(0),
                0,
                0,
                0,
                0,
                Some(HWND_MESSAGE),
                None,
                None,
                None,
            )
        };
        Ok(Self(
            window.context("Windows could not open the clipboard")?,
        ))
    }
}

impl Drop for Owner {
    fn drop(&mut self) {
        // SAFETY: created on this thread; `Open` holds a window, so it cannot move elsewhere.
        let _ = unsafe { DestroyWindow(self.0) };
    }
}

/// The open clipboard. Closes before its owner window goes away.
struct Open {
    _owner: Owner,
}

impl Open {
    fn new() -> Result<Self> {
        let owner = Owner::new()?;
        for attempt in 0..ATTEMPTS {
            if attempt > 0 {
                std::thread::sleep(PAUSE);
            }
            // SAFETY: the window is ours and stays alive while the clipboard is open.
            if unsafe { OpenClipboard(Some(owner.0)) }.is_ok() {
                return Ok(Self { _owner: owner });
            }
        }
        bail!("Another program is using the clipboard. Try again in a moment")
    }

    fn formats(&self) -> Vec<u32> {
        let mut found = Vec::new();
        let mut last = 0;
        loop {
            // SAFETY: the clipboard is open. Zero means the end.
            last = unsafe { EnumClipboardFormats(last) };
            if last == 0 {
                return found;
            }
            found.push(last);
        }
    }

    /// Only for formats that hold global memory.
    fn read(&self, format: u32) -> Result<Vec<u8>> {
        // SAFETY: the clipboard owns the block and keeps it while we hold the clipboard open. It is
        // locked while we copy, and `GlobalSize` never exceeds the block.
        unsafe {
            let handle = GetClipboardData(format).context("The clipboard content is gone")?;
            let memory = HGLOBAL(handle.0);
            let source = GlobalLock(memory);
            ensure!(!source.is_null(), "The clipboard content could not be read");
            let data = std::slice::from_raw_parts(source.cast(), GlobalSize(memory)).to_vec();
            let _ = GlobalUnlock(memory);
            Ok(data)
        }
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        // SAFETY: this thread opened the clipboard.
        let _ = unsafe { CloseClipboard() };
    }
}

#[cfg(test)]
mod file_tests {
    #[test]
    fn a_copied_file_has_the_layout_explorer_reads() {
        let bytes = super::file_list(std::path::Path::new("C:\\a.mp4"));
        assert_eq!(bytes[..4], 20u32.to_le_bytes());
        assert_eq!(bytes[16..20], 1u32.to_le_bytes());
        assert_eq!(bytes.len(), 20 + 2 * ("C:\\a.mp4".len() + 2));
    }
}
