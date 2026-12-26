//! The few functions of pdfium that are used, and the only unsafe code of the reader. Signatures
//! follow `fpdfview.h`, `fpdf_text.h` and `fpdf_edit.h`.
use anyhow::{bail, Context, Result};
use libloading::Library;
use std::{
    ffi::{c_char, c_int, c_ulong, c_void, CString},
    path::Path,
};

type Handle = *mut c_void;

#[repr(C)]
#[derive(Default)]
struct RectF {
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
}

macro_rules! functions {
    ($($name:ident($($type:ty),*) $(-> $out:ty)?;)*) => {
        #[allow(non_snake_case)]
        struct Functions { $($name: unsafe extern "system" fn($($type),*) $(-> $out)?,)* }

        impl Functions {
            /// # Safety
            /// The library must be pdfium, so that each symbol has the signature given here.
            unsafe fn load(library: &Library) -> Result<Self> {
                Ok(Self { $($name: *unsafe { library.get(concat!(stringify!($name), "\0").as_bytes()) }?,)* })
            }
        }
    };
}

functions! {
    FPDF_InitLibrary();
    FPDF_DestroyLibrary();
    FPDF_LoadDocument(*const c_char, *const c_char) -> Handle;
    FPDF_CloseDocument(Handle);
    FPDF_GetLastError() -> c_ulong;
    FPDF_GetPageCount(Handle) -> c_int;
    FPDF_LoadPage(Handle, c_int) -> Handle;
    FPDF_ClosePage(Handle);
    FPDF_GetPageWidthF(Handle) -> f32;
    FPDF_GetPageHeightF(Handle) -> f32;
    FPDFPage_GetRotation(Handle) -> c_int;
    FPDF_PageToDevice(Handle, c_int, c_int, c_int, c_int, c_int, f64, f64, *mut c_int, *mut c_int) -> c_int;
    FPDFText_LoadPage(Handle) -> Handle;
    FPDFText_ClosePage(Handle);
    FPDFText_CountChars(Handle) -> c_int;
    FPDFText_GetUnicode(Handle, c_int) -> u32;
    FPDFText_GetLooseCharBox(Handle, c_int, *mut RectF) -> c_int;
    FPDFText_GetCharAngle(Handle, c_int) -> f32;
    FPDFText_HasUnicodeMapError(Handle, c_int) -> c_int;
    FPDFPage_CountObjects(Handle) -> c_int;
    FPDFPage_GetObject(Handle, c_int) -> Handle;
    FPDFPageObj_GetType(Handle) -> c_int;
    FPDFPageObj_GetBounds(Handle, *mut f32, *mut f32, *mut f32, *mut f32) -> c_int;
    FPDFFormObj_CountObjects(Handle) -> c_int;
    FPDFFormObj_GetObject(Handle, c_ulong) -> Handle;
    FPDFBitmap_CreateEx(c_int, c_int, c_int, *mut c_void, c_int) -> Handle;
    FPDFBitmap_Destroy(Handle);
    FPDF_RenderPageBitmap(Handle, Handle, c_int, c_int, c_int, c_int, c_int, c_int);
}

pub(super) struct Pdfium {
    f: Functions,
    /// Keeps the functions loaded.
    _library: Library,
}

impl Pdfium {
    /// Loads `pdfium.dll` from this folder, never from the search path.
    pub fn load(folder: &Path) -> Result<Self> {
        let name = libloading::library_filename("pdfium");
        let path = folder.join(name);
        if !path.is_absolute() || !path.is_file() {
            bail!("pdfium is not at {}", path.display());
        }
        // SAFETY: the file is the pdfium that Spyglass downloaded and checked, loaded by its full
        // path, and its symbols have the signatures of its headers.
        unsafe {
            let library = Library::new(&path).context("pdfium could not be loaded")?;
            let f = Functions::load(&library)?;
            (f.FPDF_InitLibrary)();
            Ok(Self {
                f,
                _library: library,
            })
        }
    }

    /// `None`: the file asks for a password.
    pub fn open(&self, file: &Path) -> Result<Option<Document<'_>>> {
        let path = file.to_str().context("The path is not text")?;
        let path = CString::new(path)?;
        // SAFETY: a zero-terminated UTF-8 path, and no password.
        let handle = unsafe { (self.f.FPDF_LoadDocument)(path.as_ptr(), std::ptr::null()) };
        if !handle.is_null() {
            return Ok(Some(Document { lib: self, handle }));
        }
        // SAFETY: called right after the call that failed.
        match unsafe { (self.f.FPDF_GetLastError)() } {
            4 => Ok(None),
            code => bail!("pdfium could not open the file, error {code}"),
        }
    }
}

impl Drop for Pdfium {
    fn drop(&mut self) {
        // SAFETY: documents and pages borrow `self`, so all of them are closed.
        unsafe { (self.f.FPDF_DestroyLibrary)() }
    }
}

pub(super) struct Document<'a> {
    lib: &'a Pdfium,
    handle: Handle,
}

impl Document<'_> {
    pub fn pages(&self) -> u32 {
        // SAFETY: the document is open.
        unsafe { (self.lib.f.FPDF_GetPageCount)(self.handle) }.max(0) as u32
    }

    pub fn page(&self, index: u32) -> Option<Page<'_>> {
        // SAFETY: the document is open; a wrong index gives null.
        let handle = unsafe { (self.lib.f.FPDF_LoadPage)(self.handle, index as c_int) };
        (!handle.is_null()).then_some(Page {
            f: &self.lib.f,
            handle,
        })
    }
}

impl Drop for Document<'_> {
    fn drop(&mut self) {
        // SAFETY: pages borrow the document, so they are closed.
        unsafe { (self.lib.f.FPDF_CloseDocument)(self.handle) }
    }
}

/// A character of the page, placed on the page as it is shown: points from the top left.
pub(super) struct Character {
    pub sign: u32,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    /// Quarter turns clockwise at which it is written.
    pub turn: u8,
    pub broken: bool,
}

pub(super) struct Page<'a> {
    f: &'a Functions,
    handle: Handle,
}

impl Page<'_> {
    /// Width and height in points, as shown.
    pub fn size(&self) -> (f32, f32) {
        // SAFETY: the page is open.
        unsafe {
            (
                (self.f.FPDF_GetPageWidthF)(self.handle),
                (self.f.FPDF_GetPageHeightF)(self.handle),
            )
        }
    }

    pub fn characters(&self) -> Vec<Character> {
        const FINE: f32 = 10.0;
        let (width, height) = self.size();
        let (across, down) = ((width * FINE) as c_int, (height * FINE) as c_int);
        // SAFETY: the page is open, and the text page is closed before it.
        unsafe {
            let text = (self.f.FPDFText_LoadPage)(self.handle);
            if text.is_null() {
                return Vec::new();
            }
            let turned = (self.f.FPDFPage_GetRotation)(self.handle).max(0) as f32;
            let count = (self.f.FPDFText_CountChars)(text).clamp(0, 1_000_000);
            let mut all = Vec::with_capacity(count as usize);
            for i in 0..count {
                let mut r = RectF::default();
                if (self.f.FPDFText_GetLooseCharBox)(text, i, &mut r) == 0 {
                    continue;
                }
                let place = |x: f32, y: f32| {
                    let (mut dx, mut dy) = (0, 0);
                    (self.f.FPDF_PageToDevice)(
                        self.handle,
                        0,
                        0,
                        across,
                        down,
                        0,
                        f64::from(x),
                        f64::from(y),
                        &mut dx,
                        &mut dy,
                    );
                    (dx as f32 / FINE, dy as f32 / FINE)
                };
                let (a, b) = (place(r.left, r.bottom), place(r.right, r.top));
                let angle = (self.f.FPDFText_GetCharAngle)(text, i);
                let quarters = (angle.max(0.0) / std::f32::consts::FRAC_PI_2 + turned).round();
                all.push(Character {
                    sign: (self.f.FPDFText_GetUnicode)(text, i),
                    x: a.0.min(b.0),
                    y: a.1.min(b.1),
                    width: (a.0 - b.0).abs(),
                    height: (a.1 - b.1).abs(),
                    turn: (quarters as u32 % 4) as u8,
                    broken: (self.f.FPDFText_HasUnicodeMapError)(text, i) == 1,
                });
            }
            (self.f.FPDFText_ClosePage)(text);
            all
        }
    }

    /// How many things are drawn, and the part of the page that pictures cover (0 to 1).
    pub fn drawn(&self) -> (u32, f32) {
        let (width, height) = self.size();
        // SAFETY: the page is open; objects belong to it and are only used while it is.
        unsafe {
            let count = (self.f.FPDFPage_CountObjects)(self.handle).max(0);
            let mut covered = 0.0;
            for i in 0..count.min(5000) {
                let object = (self.f.FPDFPage_GetObject)(self.handle, i);
                covered += self.pictures(object, 0);
            }
            let page = (width * height).max(1.0);
            (count as u32, (covered / page).min(1.0))
        }
    }

    /// The area of the pictures in one object, also inside a group.
    ///
    /// # Safety
    /// `object` is null or belongs to this open page.
    unsafe fn pictures(&self, object: Handle, depth: u8) -> f32 {
        const PICTURE: c_int = 3;
        const GROUP: c_int = 5;
        if object.is_null() {
            return 0.0;
        }
        // SAFETY: the object is valid while the page is open.
        unsafe {
            match (self.f.FPDFPageObj_GetType)(object) {
                PICTURE => {
                    let (mut l, mut b, mut r, mut t) = (0.0, 0.0, 0.0, 0.0);
                    (self.f.FPDFPageObj_GetBounds)(object, &mut l, &mut b, &mut r, &mut t);
                    (r - l).abs() * (t - b).abs()
                }
                GROUP if depth < 4 => (0..(self.f.FPDFFormObj_CountObjects)(object).clamp(0, 500))
                    .map(|i| {
                        self.pictures(
                            (self.f.FPDFFormObj_GetObject)(object, i as c_ulong),
                            depth + 1,
                        )
                    })
                    .sum(),
                _ => 0.0,
            }
        }
    }

    /// The page as RGBA pixels on white.
    pub fn render(&self, width: u32, height: u32) -> Result<Vec<u8>> {
        const BGRX: c_int = 3;
        const ANNOTATIONS: c_int = 1;
        let mut pixels = vec![255; width as usize * height as usize * 4];
        let (w, h) = (c_int::try_from(width)?, c_int::try_from(height)?);
        // SAFETY: the bitmap uses `pixels`, which holds `height` rows of `width * 4` bytes and
        // outlives it.
        unsafe {
            let bitmap =
                (self.f.FPDFBitmap_CreateEx)(w, h, BGRX, pixels.as_mut_ptr().cast(), w * 4);
            if bitmap.is_null() {
                bail!("pdfium could not make a picture of {width} by {height}");
            }
            (self.f.FPDF_RenderPageBitmap)(bitmap, self.handle, 0, 0, w, h, 0, ANNOTATIONS);
            (self.f.FPDFBitmap_Destroy)(bitmap);
        }
        for p in pixels.as_chunks_mut::<4>().0 {
            p.swap(0, 2);
            p[3] = 255;
        }
        Ok(pixels)
    }
}

impl Drop for Page<'_> {
    fn drop(&mut self) {
        // SAFETY: the page is open and no text page of it remains.
        unsafe { (self.f.FPDF_ClosePage)(self.handle) }
    }
}
