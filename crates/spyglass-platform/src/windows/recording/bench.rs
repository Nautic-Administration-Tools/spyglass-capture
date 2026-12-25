//! For the video bench and its tests: made-up moving pictures as textures, and what the process
//! costs. Not part of the programs.
use super::{
    card::{CardFilm, Shape},
    device::Gpu,
    screen::{ScreenPictures, Source},
};
use anyhow::Result;
use std::time::Instant;
use windows::Win32::{
    Foundation::FILETIME,
    Graphics::{
        Direct3D11::{ID3D11Texture2D, D3D11_BOX, D3D11_USAGE_DEFAULT},
        Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
    },
    System::{
        ProcessStatus::{
            GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
        },
        Threading::{GetCurrentProcess, GetProcessTimes},
    },
};

/// Processor time of this process in 100 ns, and its private bytes.
pub fn usage() -> (i64, u64) {
    let (mut c, mut e, mut k, mut u) = <(FILETIME, FILETIME, FILETIME, FILETIME)>::default();
    let mut memory = PROCESS_MEMORY_COUNTERS_EX::default();
    // SAFETY: out pointers are locals, and the size is that of the struct given.
    unsafe {
        let me = GetCurrentProcess();
        let _ = GetProcessTimes(me, &mut c, &mut e, &mut k, &mut u);
        let _ = GetProcessMemoryInfo(
            me,
            (&mut memory as *mut PROCESS_MEMORY_COUNTERS_EX).cast::<PROCESS_MEMORY_COUNTERS>(),
            size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
        );
    }
    let t = |f: FILETIME| i64::from(f.dwHighDateTime) << 32 | i64::from(f.dwLowDateTime);
    (t(k) + t(u), memory.PrivateUsage as u64)
}

/// A page of made-up text in BGRA, twice as high as the picture.
pub fn page(width: u32, height: u32) -> Vec<u8> {
    let (w, h) = (width as usize, height as usize * 2);
    let mut out = vec![248u8; w * h * 4];
    let mut seed = 0x2545_F491u32;
    let mut random = move || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed
    };
    for (row, top) in (4..h.saturating_sub(16)).step_by(20).enumerate() {
        let colour = [[20, 20, 20], [20, 20, 20], [160, 60, 20], [30, 30, 170]][row % 4];
        let end = w / 3 + random() as usize % (w / 2).max(1);
        let mut x = 16;
        while x + 8 < end.min(w) {
            let glyph = random();
            for gy in 0..14 {
                for gx in 0..7 {
                    // Stems and bars of one pixel, as small letters have.
                    let on = (gx == 0 && glyph & 1 != 0)
                        || (gx == 5 && glyph & 2 != 0)
                        || (gy == 0 && glyph & 4 != 0)
                        || (gy == 6 && glyph & 8 != 0)
                        || (gy == 13 && glyph & 16 != 0)
                        || (gx == gy / 2 && glyph & 32 != 0);
                    if on {
                        let i = ((top + gy) * w + x + gx) * 4;
                        out[i..i + 3].copy_from_slice(&colour);
                    }
                }
            }
            x += if random() % 6 == 0 { 16 } else { 9 };
        }
    }
    out
}

/// The page, scrolled by 8 pixels for each of 30 pictures a second, or standing still.
struct MadeUp {
    gpu: Gpu,
    page: ID3D11Texture2D,
    size: (u32, u32),
    moving: bool,
    begin: Instant,
    last: Option<u64>,
}

impl MadeUp {
    fn new(gpu: Gpu, size: (u32, u32), moving: bool) -> Result<Box<Self>> {
        let (width, height) = size;
        let page = gpu.texture(
            (width, height * 2),
            DXGI_FORMAT_B8G8R8A8_UNORM,
            D3D11_USAGE_DEFAULT,
            0,
            0,
        )?;
        let pixels = self::page(width, height);
        // SAFETY: `pixels` holds `height * 2` rows of `width * 4` bytes.
        unsafe {
            gpu.context
                .UpdateSubresource(&page, 0, None, pixels.as_ptr().cast(), width * 4, 0);
        }
        Ok(Box::new(Self {
            gpu,
            page,
            size,
            moving,
            begin: Instant::now(),
            last: None,
        }))
    }
}

impl Source for MadeUp {
    fn size(&self) -> (u32, u32) {
        self.size
    }

    fn copy_newest(&mut self, into: &ID3D11Texture2D) -> Result<bool> {
        self.gpu.check()?;
        let n = match self.moving {
            true => (self.begin.elapsed().as_secs_f64() * 30.0) as u64,
            false => 0,
        };
        if self.last == Some(n) {
            return Ok(false);
        }
        self.last = Some(n);
        let (width, height) = self.size;
        let top = (n * 8 % u64::from(height)) as u32;
        let part = D3D11_BOX {
            left: 0,
            top,
            front: 0,
            right: width,
            bottom: top + height,
            back: 1,
        };
        // SAFETY: the box lies inside the page and fits the target.
        unsafe {
            self.gpu
                .context
                .CopySubresourceRegion(into, 0, 0, 0, 0, &self.page, 0, Some(&part));
        }
        Ok(true)
    }
}

/// Made-up pictures for the way through memory.
pub fn made_up_pictures(size: (u32, u32), moving: bool) -> Result<ScreenPictures> {
    let gpu = Gpu::any()?;
    let source = MadeUp::new(gpu.clone(), size, moving)?;
    ScreenPictures::of(gpu, source)
}

/// Made-up pictures for the way that stays on the graphics card.
pub fn made_up_film(size: (u32, u32), moving: bool, shape: Shape) -> Result<CardFilm> {
    let gpu = Gpu::video()?;
    let source = MadeUp::new(gpu.clone(), size, moving)?;
    CardFilm::new(gpu, source, shape)
}
