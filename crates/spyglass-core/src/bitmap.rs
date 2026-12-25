//! The one image type passed between crates: 8-bit RGBA, sRGB, straight alpha, no row padding.
use crate::Rect;
use anyhow::{ensure, Result};

#[derive(Clone, PartialEq, Eq)]
pub struct Bitmap {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
}

impl std::fmt::Debug for Bitmap {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Bitmap({}x{})", self.width, self.height)
    }
}

impl Bitmap {
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            pixels: vec![0; width as usize * height as usize * 4],
        }
    }
    pub fn from_rgba(width: u32, height: u32, pixels: Vec<u8>) -> Result<Self> {
        ensure!(
            pixels.len() == width as usize * height as usize * 4,
            "The image data does not match its size"
        );
        Ok(Self {
            width,
            height,
            pixels,
        })
    }
    pub fn width(&self) -> u32 {
        self.width
    }
    pub fn height(&self) -> u32 {
        self.height
    }
    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }
    pub fn pixels_mut(&mut self) -> &mut [u8] {
        &mut self.pixels
    }
    pub fn into_pixels(self) -> Vec<u8> {
        self.pixels
    }
    pub fn pixel(&self, x: u32, y: u32) -> Option<[u8; 4]> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let i = (y as usize * self.width as usize + x as usize) * 4;
        self.pixels[i..i + 4].try_into().ok()
    }
    /// Copies the part of `area` that lies inside the image. `None` when nothing overlaps.
    pub fn crop(&self, area: Rect) -> Option<Bitmap> {
        let a = area.intersect(&Rect::new(0, 0, self.width, self.height))?;
        let stride = self.width as usize * 4;
        let (left, row) = (a.x as usize * 4, a.width as usize * 4);
        let mut out = Vec::with_capacity(row * a.height as usize);
        for y in a.y as usize..a.bottom() as usize {
            out.extend_from_slice(&self.pixels[y * stride + left..y * stride + left + row]);
        }
        Some(Bitmap {
            width: a.width,
            height: a.height,
            pixels: out,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crop_clamps_to_the_image() {
        let mut b = Bitmap::new(3, 2);
        b.pixels_mut()[(3 + 2) * 4] = 9;
        let c = b.crop(Rect::new(2, 1, 50, 50)).unwrap();
        assert_eq!((c.width(), c.height(), c.pixels()[0]), (1, 1, 9));
        assert!(b.crop(Rect::new(-5, 0, 5, 2)).is_none());
    }

    #[test]
    fn wrong_length_is_refused() {
        assert!(Bitmap::from_rgba(2, 2, vec![0; 15]).is_err());
    }
}
