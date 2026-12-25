//! Freezes the desktop with GDI, which needs no session, no border and no warm-up.
use super::PhysicalPixels;
use crate::{CaptureOptions, Frame, Monitor, ScreenCapture};
use anyhow::{anyhow, ensure, Context, Result};
use spyglass_core::{Bitmap, Rect};
use std::marker::PhantomData;
use windows::core::BOOL;
use windows::Win32::Foundation::{LPARAM, RECT};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{
    CopyIcon, DestroyIcon, DrawIconEx, GetCursorInfo, GetIconInfo, CURSORINFO, CURSOR_SHOWING,
    DI_NORMAL, HICON, ICONINFO, MONITORINFOF_PRIMARY,
};

pub struct GdiCapture;

impl ScreenCapture for GdiCapture {
    /// Primary monitor first, then from left to right.
    fn monitors(&self) -> Result<Vec<Monitor>> {
        let _pixels = PhysicalPixels::enter();
        list_monitors()
    }

    /// Parts of the frame that no monitor shows are opaque black. The cursor is left out when
    /// Windows does not share it, because a capture without it is better than none.
    fn capture_desktop(&self, options: CaptureOptions) -> Result<Frame> {
        // Windows then gives a black picture without an error. That can also start halfway.
        let unlocked = || {
            ensure!(
                !super::screen_is_locked(),
                "The screen is locked, or Windows shows a permission prompt"
            );
            Ok(())
        };
        unlocked()?;
        let frame = copy_desktop(options)?;
        unlocked()?;
        Ok(frame)
    }

    fn is_locked(&self) -> bool {
        super::screen_is_locked()
    }
}

fn copy_desktop(options: CaptureOptions) -> Result<Frame> {
    let _pixels = PhysicalPixels::enter();
    let _hurry = super::hurry();
    let areas: Vec<Rect> = list_monitors()?.into_iter().map(|m| m.area).collect();
    let area = bounds(&areas).context("Windows reports no monitor")?;
    let screen = ScreenDc::open()?;
    let mut canvas = Canvas::new(area.width, area.height)?;
    // Windows hands out memory at the first touch. That happens beside the copy, which waits
    // for the graphics card most of the time.
    let pixels = std::thread::scope(|s| {
        let room = s.spawn(|| {
            let _hurry = super::hurry();
            vec![255u8; area.width as usize * area.height as usize * 4]
        });
        let copied = canvas.copy_from(screen.dc, area, &areas).context(
                "Windows does not allow a capture now. The screen may be locked or show a permission prompt",
            );
        let room = room
            .join()
            .map_err(|_| anyhow!("Not enough memory for the picture"));
        copied.and(room)
    })?;
    if options.include_cursor {
        let _ = draw_cursor(&canvas, area);
    }
    Ok(Frame {
        image: canvas.to_bitmap(pixels)?,
        area,
    })
}

fn rect(r: RECT) -> Rect {
    Rect::new(
        r.left,
        r.top,
        r.right.saturating_sub(r.left).max(0) as u32,
        r.bottom.saturating_sub(r.top).max(0) as u32,
    )
}

/// The smallest rectangle around all monitors.
fn bounds(areas: &[Rect]) -> Option<Rect> {
    let left = areas.iter().map(|a| a.x).min()?;
    let top = areas.iter().map(|a| a.y).min()?;
    let right = areas.iter().map(Rect::right).max()?;
    let bottom = areas.iter().map(Rect::bottom).max()?;
    Some(Rect::new(
        left,
        top,
        left.abs_diff(right),
        top.abs_diff(bottom),
    ))
}

/// The caller has entered `PhysicalPixels`, so the areas are physical.
fn list_monitors() -> Result<Vec<Monitor>> {
    unsafe extern "system" fn add(monitor: HMONITOR, _: HDC, _: *mut RECT, list: LPARAM) -> BOOL {
        // SAFETY: `list` is the vector below; the enumeration ends before that borrow does.
        unsafe { (*(list.0 as *mut Vec<HMONITOR>)).push(monitor) };
        true.into()
    }
    let mut handles: Vec<HMONITOR> = Vec::new();
    // SAFETY: the callback matches the pointer type and runs only during this call.
    let listed =
        unsafe { EnumDisplayMonitors(None, None, Some(add), LPARAM(&raw mut handles as isize)) };
    ensure!(listed.as_bool(), "Windows could not list the monitors");

    let mut monitors = Vec::new();
    for handle in handles {
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        // SAFETY: `cbSize` announces the extended structure, so Windows may fill all of it.
        // A monitor that was unplugged a moment ago fails here and is left out.
        if !unsafe { GetMonitorInfoW(handle, (&raw mut info).cast()) }.as_bool() {
            continue;
        }
        let (mut dpi, mut dpi_y) = (96, 96);
        // SAFETY: both pointers are valid for the call. The default stays when it fails.
        let _ = unsafe { GetDpiForMonitor(handle, MDT_EFFECTIVE_DPI, &mut dpi, &mut dpi_y) };
        let name = info.szDevice;
        let length = name.iter().position(|c| *c == 0).unwrap_or(name.len());
        monitors.push(Monitor {
            id: String::from_utf16_lossy(&name[..length]),
            area: rect(info.monitorInfo.rcMonitor),
            scale: dpi as f32 / 96.0,
            primary: info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0,
        });
    }
    monitors.sort_by_key(|m| (!m.primary, m.area.x, m.area.y));
    Ok(monitors)
}

struct ScreenDc {
    dc: HDC,
    /// `ReleaseDC` must run on the thread that called `GetDC`.
    _this_thread: PhantomData<*const ()>,
}

impl ScreenDc {
    fn open() -> Result<Self> {
        // SAFETY: no window means the whole screen.
        let dc = unsafe { GetDC(None) };
        ensure!(
            !dc.is_invalid(),
            "Windows does not give access to the screen now"
        );
        Ok(Self {
            dc,
            _this_thread: PhantomData,
        })
    }
}

impl Drop for ScreenDc {
    fn drop(&mut self) {
        // SAFETY: the handle came from `GetDC(None)` on this thread.
        unsafe { ReleaseDC(None, self.dc) };
    }
}

/// A bitmap or region of ours.
struct Object(HGDIOBJ);

impl Drop for Object {
    fn drop(&mut self) {
        // SAFETY: we own the object. A device context keeps only a copy of a clip region, and
        // `Canvas` deletes its device context before its bitmap.
        let _ = unsafe { DeleteObject(self.0) };
    }
}

pub(super) struct MemoryDc(pub(super) HDC);

impl Drop for MemoryDc {
    fn drop(&mut self) {
        // SAFETY: we created this device context and nothing else holds it.
        let _ = unsafe { DeleteDC(self.0) };
    }
}

/// A 32-bit picture in memory that GDI can draw on. It starts fully zero.
pub(super) struct Canvas {
    // Fields drop in this order, and a bitmap can only be deleted when no context has selected it.
    pub(super) dc: MemoryDc,
    bitmap: Object,
    bits: *mut u32,
    width: u32,
    height: u32,
}

impl Canvas {
    pub(super) fn new(width: u32, height: u32) -> Result<Self> {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: i32::try_from(width)?,
                biHeight: -i32::try_from(height)?, // top row first
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        // SAFETY: `info` is valid for the call and `bits` receives a pointer that stays valid for
        // as long as the bitmap. A failure after a creation releases the earlier handles.
        unsafe {
            let dc = CreateCompatibleDC(None);
            ensure!(!dc.is_invalid(), "Windows has no drawing resources left");
            let dc = MemoryDc(dc);
            let mut bits = std::ptr::null_mut();
            let bitmap = CreateDIBSection(Some(dc.0), &info, DIB_RGB_COLORS, &mut bits, None, 0)
                .context("Not enough memory for a picture of the desktop")?;
            let bitmap = Object(bitmap.into());
            let canvas = Self {
                dc,
                bitmap,
                bits: bits.cast(),
                width,
                height,
            };
            ensure!(
                !SelectObject(canvas.dc.0, canvas.bitmap.0).is_invalid(),
                "Windows could not prepare a picture of the desktop"
            );
            Ok(canvas)
        }
    }

    /// Copies `area` of `source` in one call. Only pixels inside `visible` are touched, so the
    /// gaps between monitors stay zero.
    fn copy_from(&mut self, source: HDC, area: Rect, visible: &[Rect]) -> Result<()> {
        // SAFETY: the regions and device contexts live until the end of this function.
        unsafe {
            let clip = CreateRectRgn(0, 0, 0, 0);
            let _owned = Object(clip.into());
            for part in visible {
                let (x, y) = (part.x - area.x, part.y - area.y);
                let part = CreateRectRgn(
                    x,
                    y,
                    x.saturating_add_unsigned(part.width),
                    y.saturating_add_unsigned(part.height),
                );
                let _owned = Object(part.into());
                let joined = CombineRgn(Some(clip), Some(clip), Some(part), RGN_OR);
                ensure!(joined != RGN_ERROR, "Could not combine the monitor areas");
            }
            ensure!(
                SelectClipRgn(self.dc.0, Some(clip)) != RGN_ERROR,
                "Could not limit the copy"
            );
            let (width, height) = (self.width as i32, self.height as i32);
            BitBlt(
                self.dc.0,
                0,
                0,
                width,
                height,
                Some(source),
                area.x,
                area.y,
                SRCCOPY,
            )?;
            SelectClipRgn(self.dc.0, None);
        }
        Ok(())
    }

    /// `pixels` has four bytes for every pixel. Its content does not matter.
    pub(super) fn to_bitmap(&self, mut pixels: Vec<u8>) -> Result<Bitmap> {
        let count = self.width as usize * self.height as usize;
        // SAFETY: GDI has finished drawing after the flush. The section holds `count` 32-bit
        // pixels (32-bit rows need no padding), and nothing writes to it while we read.
        let source = unsafe {
            let _ = GdiFlush();
            std::slice::from_raw_parts(self.bits, count)
        };
        // GDI stores blue, green, red, unused. The unused byte is undefined, so set it.
        for (to, from) in pixels.as_chunks_mut::<4>().0.iter_mut().zip(source) {
            let swapped = (from & 0xff00) | (from & 0xff) << 16 | (from >> 16) & 0xff | 0xff00_0000;
            *to = swapped.to_le_bytes();
        }
        Bitmap::from_rgba(self.width, self.height, pixels)
    }
}

struct Icon(HICON);

impl Drop for Icon {
    fn drop(&mut self) {
        // SAFETY: `CopyIcon` made this icon for us.
        let _ = unsafe { DestroyIcon(self.0) };
    }
}

fn draw_cursor(canvas: &Canvas, area: Rect) -> Result<()> {
    let mut cursor = CURSORINFO {
        cbSize: size_of::<CURSORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: all structures are valid for their call. The copy keeps the picture alive when the
    // program that owns the cursor destroys it. The two masks are ours to delete.
    unsafe {
        GetCursorInfo(&mut cursor)?;
        if cursor.flags != CURSOR_SHOWING {
            return Ok(());
        }
        let icon = Icon(CopyIcon(cursor.hCursor.into())?);
        let mut info = ICONINFO::default();
        GetIconInfo(icon.0, &mut info)?;
        let _ = DeleteObject(info.hbmMask.into());
        let _ = DeleteObject(info.hbmColor.into());
        let x = cursor.ptScreenPos.x - area.x - info.xHotspot as i32;
        let y = cursor.ptScreenPos.y - area.y - info.yHotspot as i32;
        DrawIconEx(canvas.dc.0, x, y, icon.0, 0, 0, 0, None, DI_NORMAL)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const BLACK: [u8; 4] = [0, 0, 0, 255];

    /// A pretend screen: each pixel tells where it is. GDI coordinates start at `area`.
    fn pretend_screen(area: Rect) -> Canvas {
        let canvas = Canvas::new(area.width, area.height).unwrap();
        for i in 0..area.width * area.height {
            let (x, y) = (i % area.width, i / area.width);
            // SAFETY: `i` stays inside the picture.
            unsafe {
                *canvas.bits.add(i as usize) = 0x0100_0000 | (x + 1) << 16 | (y + 1) << 8 | 7
            };
        }
        // SAFETY: plain values; the context is ours.
        let moved = unsafe { SetViewportOrgEx(canvas.dc.0, -area.x, -area.y, None) };
        assert!(moved.as_bool());
        canvas
    }

    #[test]
    fn monitors_left_of_and_above_the_primary_keep_their_place_and_gaps_are_black() {
        let monitors = [
            Rect::new(0, 0, 40, 30),
            Rect::new(-20, -10, 20, 15),
            Rect::new(40, 5, 10, 10),
        ];
        let area = bounds(&monitors).unwrap();
        assert_eq!(area, Rect::new(-20, -10, 70, 40));
        let screen = pretend_screen(area);
        let mut canvas = Canvas::new(area.width, area.height).unwrap();
        canvas.copy_from(screen.dc.0, area, &monitors).unwrap();
        let image = canvas.to_bitmap(vec![1; 70 * 40 * 4]).unwrap();
        for y in 0..area.height {
            for x in 0..area.width {
                let (left, top) = (area.x + x as i32, area.y + y as i32);
                let shown = monitors.iter().any(|m| m.contains(left, top));
                let expected = if shown {
                    [x as u8 + 1, y as u8 + 1, 7, 255]
                } else {
                    BLACK
                };
                assert_eq!(image.pixel(x, y), Some(expected), "at {left},{top}");
            }
        }
    }

    #[test]
    fn no_monitor_gives_no_area() {
        assert_eq!(bounds(&[]), None);
    }

    #[test]
    fn failed_and_finished_pictures_release_their_handles() {
        use windows::Win32::System::Threading::{
            GetCurrentProcess, GetGuiResources, GR_GDIOBJECTS, GR_USEROBJECTS,
        };
        // SAFETY: the pseudo handle of this process is always valid.
        let count = |kind| unsafe { GetGuiResources(GetCurrentProcess(), kind) };
        let run = || {
            assert!(Canvas::new(i32::MAX as u32, 1000).is_err());
            copy_desktop(CaptureOptions {
                include_cursor: true,
            })
            .unwrap();
        };
        run();
        let before = (count(GR_GDIOBJECTS), count(GR_USEROBJECTS));
        (0..20).for_each(|_| run());
        // Other tests run at the same time, so allow for the few handles that they hold.
        assert!(count(GR_GDIOBJECTS) < before.0 + 20);
        assert!(count(GR_USEROBJECTS) < before.1 + 20);
    }
}
