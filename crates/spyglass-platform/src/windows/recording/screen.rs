//! Pictures of a part of one monitor. Windows.Graphics.Capture delivers the monitor on the graphics
//! card. `ScreenPictures` copies the chosen part to memory, and `card.rs` leaves it where it is.
use super::device::Gpu;
use crate::recording::{Inset, Pictures, Placed};
use anyhow::{bail, Context, Result};
use spyglass_core::Rect;
use std::sync::{Arc, Mutex};
use windows::{
    core::{IInspectable, Interface},
    Foundation::TypedEventHandler,
    Graphics::{
        Capture::{
            Direct3D11CaptureFrame, Direct3D11CaptureFramePool, GraphicsCaptureAccess,
            GraphicsCaptureAccessKind, GraphicsCaptureItem, GraphicsCaptureSession,
        },
        DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat},
    },
    Win32::{
        Foundation::{HWND, RECT},
        Graphics::{
            Direct3D11::{
                ID3D11Texture2D, D3D11_BOX, D3D11_CPU_ACCESS_READ, D3D11_MAPPED_SUBRESOURCE,
                D3D11_MAP_READ, D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
            },
            Dxgi::{Common::DXGI_FORMAT_B8G8R8A8_UNORM, IDXGIDevice},
            Gdi::{GetMonitorInfoW, MonitorFromRect, MONITORINFO, MONITOR_DEFAULTTONEAREST},
        },
        System::WinRT::{
            Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess},
            Graphics::Capture::IGraphicsCaptureItemInterop,
        },
    },
};

/// Where pictures on the graphics card come from.
pub(super) trait Source {
    /// Width and height of every picture. Fixed.
    fn size(&self) -> (u32, u32);
    /// Copies the newest picture into `into`, a BGRA texture of that size on the same device.
    /// `false` when nothing changed since the last call.
    fn copy_newest(&mut self, into: &ID3D11Texture2D) -> Result<bool>;
}

/// A source with the box of the webcam over it. The box covers the same pixels each time, so it
/// can go over a picture that has it already.
struct WithInset {
    gpu: Gpu,
    source: Box<dyn Source>,
    placed: Placed,
    /// The box on the graphics card, because a texture that the CPU reads takes only copies.
    boxed: Option<((u32, u32), ID3D11Texture2D)>,
    /// `into` holds a picture of the source.
    begun: bool,
}

pub(super) fn with_inset(
    gpu: Gpu,
    source: Box<dyn Source>,
    inset: Option<&Inset>,
) -> Box<dyn Source> {
    let Some(inset) = inset else { return source };
    let placed = Placed::new(inset.clone(), source.size());
    Box::new(WithInset {
        gpu,
        source,
        placed,
        boxed: None,
        begun: false,
    })
}

impl Source for WithInset {
    fn size(&self) -> (u32, u32) {
        self.source.size()
    }

    fn copy_newest(&mut self, into: &ID3D11Texture2D) -> Result<bool> {
        let new = self.source.copy_newest(into)?;
        self.begun |= new;
        if !self.begun {
            return Ok(false);
        }
        let moved = self.placed.look();
        if !new && !moved {
            return Ok(false);
        }
        if let Some((area, pixels)) = self.placed.shown() {
            let size = (area.width, area.height);
            if self.boxed.as_ref().is_none_or(|(had, _)| *had != size) {
                self.boxed = Some((size, self.gpu.plain(size)?));
            }
            if let Some((_, boxed)) = &self.boxed {
                let (x, y) = (area.x as u32, area.y as u32);
                let (context, data) = (&self.gpu.context, pixels.as_ptr().cast());
                // SAFETY: `pixels` holds as many pixels as `boxed`, and the box lies inside `into`,
                // which has the size of the source.
                unsafe {
                    if moved {
                        context.UpdateSubresource(boxed, 0, None, data, area.width * 4, 0);
                    }
                    context.CopySubresourceRegion(into, 0, x, y, 0, boxed, 0, None);
                }
            }
        }
        Ok(true)
    }
}

/// What the capture is of.
pub(super) enum Target {
    /// The part of one monitor. The part outside its monitor is left out.
    Area(Rect),
    /// The content of one window and nothing else. For tests with a window of their own.
    Window(isize, u32, u32),
}

pub(super) struct Capture {
    gpu: Gpu,
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    /// The newest picture that was not taken yet. Kept by the thread of the pool, so it is never
    /// an old one, and nothing has to look for it while waiting.
    latest: Arc<Mutex<Option<Direct3D11CaptureFrame>>>,
    /// Left and top of the part inside the captured picture.
    from: (u32, u32),
    size: (u32, u32),
}

impl Capture {
    pub fn new(gpu: Gpu, target: Target, cursor: bool) -> Result<Self> {
        if !GraphicsCaptureSession::IsSupported().unwrap_or(false) {
            bail!("This version of Windows cannot record the screen");
        }
        let factory = windows::core::factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
        match target {
            Target::Window(window, width, height) => {
                // SAFETY: a stale handle gives an error.
                let item = unsafe { factory.CreateForWindow(HWND(window as *mut _)) }?;
                Self::of_item(gpu, item, (0, 0), (width, height), false)
            }
            Target::Area(area) => {
                let want = RECT {
                    left: area.x,
                    top: area.y,
                    right: area.right(),
                    bottom: area.bottom(),
                };
                let mut info = MONITORINFO {
                    cbSize: size_of::<MONITORINFO>() as u32,
                    ..Default::default()
                };
                // SAFETY: both pointers are to locals, and `cbSize` is set.
                let monitor = unsafe {
                    let monitor = MonitorFromRect(&want, MONITOR_DEFAULTTONEAREST);
                    GetMonitorInfoW(monitor, &mut info)
                        .ok()
                        .context("The screen was not found")?;
                    monitor
                };
                let m = info.rcMonitor;
                let screen = Rect::new(
                    m.left,
                    m.top,
                    m.left.abs_diff(m.right),
                    m.top.abs_diff(m.bottom),
                );
                let part = area
                    .intersect(&screen)
                    .context("The area is not on a screen")?;
                // SAFETY: the monitor handle comes from the system just above.
                let item = unsafe { factory.CreateForMonitor(monitor) }?;
                let from = (part.x.abs_diff(screen.x), part.y.abs_diff(screen.y));
                Self::of_item(gpu, item, from, (part.width, part.height), cursor)
            }
        }
    }

    fn of_item(
        gpu: Gpu,
        item: GraphicsCaptureItem,
        from: (u32, u32),
        size: (u32, u32),
        cursor: bool,
    ) -> Result<Self> {
        let dxgi: IDXGIDevice = gpu.device.cast()?;
        // SAFETY: `dxgi` is a live device.
        let wrapped: IDirect3DDevice =
            unsafe { CreateDirect3D11DeviceFromDXGIDevice(&dxgi) }?.cast()?;
        // One to keep, one to fill, one spare.
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
            &wrapped,
            DirectXPixelFormat::B8G8R8A8UIntNormalized,
            3,
            item.Size()?,
        )?;
        let session = pool.CreateCaptureSession(&item)?;
        // Older versions of Windows do not know these two. They record with their defaults.
        let _ = session.SetIsCursorCaptureEnabled(cursor);
        if spyglass_core::paths::from_store() {
            // Windows asks this of a package. It is in the manifest, so nobody is asked.
            let kind = GraphicsCaptureAccessKind::Borderless;
            let _ = GraphicsCaptureAccess::RequestAccessAsync(kind).and_then(|work| work.join());
        }
        let _ = session.SetIsBorderRequired(false);
        let latest = Arc::new(Mutex::new(None));
        let keep = latest.clone();
        pool.FrameArrived(
            &TypedEventHandler::<Direct3D11CaptureFramePool, IInspectable>::new(move |pool, _| {
                if let Some(pool) = pool.as_ref() {
                    // An empty pool gives an error that only says "nothing".
                    while let Ok(frame) = pool.TryGetNextFrame() {
                        let old = keep.lock().ok().and_then(|mut kept| kept.replace(frame));
                        if let Some(old) = old {
                            let _ = old.Close();
                        }
                    }
                }
                Ok(())
            }),
        )?;
        session.StartCapture()?;
        Ok(Self {
            gpu,
            pool,
            session,
            latest,
            from,
            size,
        })
    }
}

impl Source for Capture {
    fn size(&self) -> (u32, u32) {
        self.size
    }

    fn copy_newest(&mut self, into: &ID3D11Texture2D) -> Result<bool> {
        self.gpu.check()?;
        let Some(frame) = self.latest.lock().ok().and_then(|mut kept| kept.take()) else {
            return Ok(false);
        };
        let access: IDirect3DDxgiInterfaceAccess = frame.Surface()?.cast()?;
        // SAFETY: the surface of a capture frame is a 2D texture.
        let texture: ID3D11Texture2D = unsafe { access.GetInterface() }?;
        let mut description = D3D11_TEXTURE2D_DESC::default();
        // SAFETY: the out pointer is a local.
        unsafe { texture.GetDesc(&mut description) };
        let part = D3D11_BOX {
            left: self.from.0,
            top: self.from.1,
            front: 0,
            right: (self.from.0 + self.size.0).min(description.Width),
            bottom: (self.from.1 + self.size.1).min(description.Height),
            back: 1,
        };
        // SAFETY: the box lies inside the source and fits the target.
        unsafe {
            self.gpu
                .context
                .CopySubresourceRegion(into, 0, 0, 0, 0, &texture, 0, Some(&part));
        }
        let _ = frame.Close();
        Ok(true)
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}

pub struct ScreenPictures {
    gpu: Gpu,
    source: Box<dyn Source>,
    /// The CPU can read it. As large as the part that is wanted.
    staging: ID3D11Texture2D,
}

impl ScreenPictures {
    /// `area` is in physical pixels of the virtual desktop. The part outside its monitor is left
    /// out.
    pub fn of_area(area: Rect, cursor: bool, inset: Option<&Inset>) -> Result<Self> {
        let gpu = Gpu::any()?;
        let capture = Capture::new(gpu.clone(), Target::Area(area), cursor)?;
        let source = with_inset(gpu.clone(), Box::new(capture), inset);
        Self::of(gpu, source)
    }

    /// The content of one window and nothing else. For tests with a window of their own.
    pub fn of_window(window: isize, width: u32, height: u32) -> Result<Self> {
        let gpu = Gpu::any()?;
        let target = Target::Window(window, width, height);
        let capture = Capture::new(gpu.clone(), target, false)?;
        Self::of(gpu, Box::new(capture))
    }

    pub(super) fn of(gpu: Gpu, source: Box<dyn Source>) -> Result<Self> {
        let staging = gpu.texture(
            source.size(),
            DXGI_FORMAT_B8G8R8A8_UNORM,
            D3D11_USAGE_STAGING,
            0,
            D3D11_CPU_ACCESS_READ.0 as u32,
        )?;
        Ok(Self {
            gpu,
            source,
            staging,
        })
    }
}

impl Pictures for ScreenPictures {
    fn size(&self) -> (u32, u32) {
        self.source.size()
    }

    fn take(&mut self) -> Result<bool> {
        self.source.copy_newest(&self.staging)
    }

    fn read(&mut self, see: &mut dyn FnMut(&[u8], usize)) -> Result<()> {
        let (width, height) = self.source.size();
        let context = &self.gpu.context;
        // SAFETY: the mapped memory has `height` rows, `RowPitch` bytes apart, until `Unmap`. The
        // last row is only `width` pixels long for certain.
        unsafe {
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            context.Map(&self.staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
            let pitch = mapped.RowPitch as usize;
            let length = pitch * (height as usize - 1) + width as usize * 4;
            see(
                std::slice::from_raw_parts(mapped.pData as *const u8, length),
                pitch,
            );
            context.Unmap(&self.staging, 0);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recording::Feed;
    use spyglass_core::video::{Corner, WebcamSize};

    /// One grey picture, each time the test asks for it.
    struct Grey(Gpu, Arc<Mutex<bool>>);

    impl Source for Grey {
        fn size(&self) -> (u32, u32) {
            (640, 400)
        }
        fn copy_newest(&mut self, into: &ID3D11Texture2D) -> Result<bool> {
            if !std::mem::take(&mut *self.1.lock().unwrap()) {
                return Ok(false);
            }
            let pixels = vec![90u8; 640 * 400 * 4];
            let grey = self.0.plain((640, 400))?;
            // SAFETY: as many pixels as the textures have.
            unsafe {
                let (context, data) = (&self.0.context, pixels.as_ptr().cast());
                context.UpdateSubresource(&grey, 0, None, data, 640 * 4, 0);
                context.CopyResource(into, &grey);
            }
            Ok(true)
        }
    }

    #[test]
    fn the_webcam_lies_over_the_screen_and_moves_when_the_screen_is_still() {
        let gpu = Gpu::any().unwrap();
        let (feed, new) = (Feed::default(), Arc::new(Mutex::new(false)));
        let inset = Inset {
            feed: feed.clone(),
            corner: Corner::TopLeft,
            size: WebcamSize::Large,
        };
        let source = with_inset(
            gpu.clone(),
            Box::new(Grey(gpu.clone(), new.clone())),
            Some(&inset),
        );
        let mut pictures = ScreenPictures::of(gpu, source).unwrap();
        let mut at = |x: usize, y: usize| {
            let took = pictures.take().unwrap();
            let mut seen = 0;
            let mut see = |all: &[u8], pitch: usize| seen = all[y * pitch + x * 4];
            pictures.read(&mut see).unwrap();
            (took, seen)
        };
        feed.put((320, 240), |into| into.fill(200));
        assert!(!at(100, 80).0, "no screen yet");
        *new.lock().unwrap() = true;
        assert_eq!(at(100, 80), (true, 200));
        assert_eq!(at(600, 380), (false, 90));
        feed.put((320, 240), |into| into.fill(30));
        assert_eq!(at(100, 80), (true, 30));
        *new.lock().unwrap() = true;
        assert_eq!(at(100, 80), (true, 30));
    }
}
