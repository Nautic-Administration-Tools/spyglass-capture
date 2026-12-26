//! Draws documents and built-in effects, and encodes image files.
//!
//! [`render`] makes the exported image. [`Preview`] gives the editor the same picture at a
//! smaller scale and redraws only what changed. Both use the same drawing code.
pub mod codec;
pub mod edit;
pub mod effects;
mod geom;
mod paint;
mod preview;
mod redact;
mod resample;
mod shapes;
mod text;

pub use codec::{decode, encode, Format};
pub use effects::register_builtin;
pub use preview::Preview;
pub use text::{measure_text, prepare_fonts, prepare_fonts_early, TextSize};

use spyglass_core::{document::Document, Bitmap};

/// Draws the finished image: redactions first, then the other shapes in order, then the crop.
///
/// A crop that lies outside the image is ignored, because an empty image helps nobody.
pub fn render(original: &Bitmap, document: &Document) -> Bitmap {
    let mut out = original.clone();
    if out.width() == 0 || out.height() == 0 {
        return out;
    }
    redact::apply(&mut out, &document.annotations);
    let view = paint::View::whole(out.width(), out.height());
    let drawings: Vec<_> = document
        .annotations
        .iter()
        .map(|a| paint::Drawing::new(a, view.scale))
        .collect();
    paint::draw(out.pixels_mut(), view, &drawings);
    match document.crop.and_then(|area| out.crop(area)) {
        Some(cropped) => cropped,
        None => out,
    }
}

/// The picture to share, to save as a copy or to give to a plugin: [`render`] without the colour
/// of fully clear pixels. That colour is invisible, but everybody who gets the file can read it.
pub fn render_to_share(original: &Bitmap, document: &Document) -> Bitmap {
    let mut out = render(original, document);
    for px in out.pixels_mut().as_chunks_mut::<4>().0 {
        if px[3] == 0 {
            *px = [0; 4];
        }
    }
    out
}
