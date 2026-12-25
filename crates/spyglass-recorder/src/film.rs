//! The way through memory: pictures are copied from the graphics card and brought to the size of
//! the video. It works everywhere, also where the graphics card cannot do the whole job.
use crate::fit::Fit;
use anyhow::Result;
use spyglass_platform::recording::{nv12_bytes, nv12_from_bgra, Encoder, Film, Pictures};

pub struct Plain {
    pictures: Box<dyn Pictures>,
    fit: Fit,
    encoder: Box<dyn Encoder>,
    /// The picture in the size of the video, when it must be scaled or bordered first.
    fitted: Vec<u8>,
}

impl Plain {
    /// `encoder` is made for the size of `Fit::of` the pictures.
    pub fn new(pictures: Box<dyn Pictures>, encoder: Box<dyn Encoder>) -> Self {
        let (width, height) = pictures.size();
        Self {
            pictures,
            fit: Fit::of(width, height),
            encoder,
            fitted: Vec::new(),
        }
    }
}

impl Film for Plain {
    fn size(&self) -> (u32, u32) {
        self.fit.size
    }

    fn take(&mut self) -> Result<bool> {
        self.pictures.take()
    }

    fn write(&mut self, at: i64, duration: i64) -> Result<bool> {
        let Self {
            pictures,
            fit,
            encoder,
            fitted,
        } = self;
        let (width, height) = (fit.size.0 as usize, fit.size.1 as usize);
        // Cutting an odd row or column off needs no step in between.
        let cut = fit.shown == fit.size && fit.from.0 <= width as u32 + 1;
        let cut = cut && fit.from.1 <= height as u32 + 1;
        let mut fill = |into: &mut [u8]| {
            pictures.read(&mut |from, pitch| {
                if cut {
                    nv12_from_bgra(from, pitch, width, into);
                } else {
                    fitted.clear();
                    fitted.resize(width * height * 4, 0);
                    fit.apply(from, pitch, fitted);
                    nv12_from_bgra(fitted, width * 4, width, into);
                }
            })
        };
        encoder.picture_with(nv12_bytes(width, height), &mut fill, at, duration)
    }

    fn repeat(&mut self, at: i64, duration: i64) -> Result<bool> {
        self.encoder.repeat(at, duration)
    }

    fn keyed(&mut self) -> bool {
        self.encoder.keyed()
    }

    fn sound(&mut self, samples: &[i16], at: i64) -> Result<()> {
        self.encoder.sound(samples, at)
    }

    fn finish(self: Box<Self>) -> Result<()> {
        self.encoder.finish()
    }
}
