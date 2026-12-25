//! The finished picture of a capture, for copying, saving and sharing.
//!
//! The one rule here: whoever hid something in the editor must be able to rely on it. So the
//! edits are always drawn in, and when they cannot be read, there is no picture at all.
use crate::services::Services;
use spyglass_core::{
    document::Document,
    registry::{Export, Problem},
    Bitmap,
};
use spyglass_render::{codec, Format};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

/// Ready to leave the program. It never holds pixels that the user hid.
#[derive(Clone)]
pub struct Finished {
    pub image: Arc<Bitmap>,
    /// Name for a new file, without extension.
    pub name: String,
    /// The capture that it was made from.
    pub original: PathBuf,
    /// The file as it is, only when nothing was drawn, hidden or cut.
    untouched: Option<(Arc<[u8]>, &'static str)>,
}

pub fn is_untouched(document: &Document) -> bool {
    document.annotations.is_empty() && document.crop.is_none()
}

fn media_type(bytes: &[u8]) -> Option<&'static str> {
    match bytes {
        [0x89, b'P', b'N', b'G', ..] => Some("image/png"),
        [0xff, 0xd8, ..] => Some("image/jpeg"),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Some("image/webp"),
        _ => None,
    }
}

/// True for a file that holds the picture and nothing else, so it can be sent as it is. A photo can
/// hold its place and camera, and a badly cropped file can hold the rest of the old picture.
fn holds_only_the_picture(bytes: &[u8]) -> bool {
    match media_type(bytes) {
        Some("image/png") => plain_png(bytes).unwrap_or(false),
        Some("image/jpeg") => plain_jpeg(bytes).unwrap_or(false),
        _ => false,
    }
}

fn plain_png(bytes: &[u8]) -> Option<bool> {
    let mut rest = bytes.get(8..)?;
    loop {
        let length = u32::from_be_bytes(rest.get(..4)?.try_into().ok()?) as usize;
        let kind = rest.get(4..8)?;
        rest = rest.get(length.checked_add(12)?..)?;
        match kind {
            b"IEND" => return Some(rest.is_empty()),
            b"IHDR" | b"IDAT" | b"PLTE" | b"tRNS" | b"sRGB" | b"gAMA" | b"cHRM" | b"pHYs" => {}
            _ => return Some(false),
        }
    }
}

fn plain_jpeg(bytes: &[u8]) -> Option<bool> {
    let mut rest = bytes.get(2..)?;
    loop {
        let [0xff, kind] = *rest.get(..2)? else {
            return Some(false);
        };
        match kind {
            // The picture itself. Its first mark that is not part of the data must be the end:
            // between two parts of a picture there can be notes again.
            0xda => {
                let is_data = |mark: u8| matches!(mark, 0x00 | 0xd0..=0xd7);
                let end = rest
                    .windows(2)
                    .skip(2)
                    .position(|pair| pair[0] == 0xff && !is_data(pair[1]))?
                    + 2;
                return Some(rest[end..] == [0xff, 0xd9]);
            }
            // The plain JFIF header, tables and sizes. All others can hold notes.
            0xe0 | 0xdb | 0xdd | 0xc0..=0xcf => {}
            _ => return Some(false),
        }
        let length = u16::from_be_bytes(rest.get(2..4)?.try_into().ok()?) as usize;
        // A longer JFIF header holds a small copy of the picture, perhaps of an older one.
        if kind == 0xe0 && length != 16 {
            return Some(false);
        }
        rest = rest.get(2 + length..)?;
    }
}

pub fn stem(path: &Path) -> String {
    path.file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

impl Finished {
    /// From an open editor, with what is on the screen now.
    pub fn draw(original: &Bitmap, document: &Document, file: &Path) -> Self {
        Self {
            image: Arc::new(spyglass_render::render_to_share(original, document)),
            name: stem(file),
            original: file.to_path_buf(),
            untouched: None,
        }
    }

    /// From a file, with its saved edits. Reads the disk, so call it on a job.
    pub fn load(services: &Services, file: &Path) -> Result<Self, Problem> {
        settle(services)?;
        let edit = services.library.open(file)?;
        let bytes = std::fs::read(file).map_err(|e| {
            let message = format!("The capture {} cannot be opened.", file.display());
            Problem::new(message, e.to_string())
        })?;
        let original = codec::decode(&bytes)?;
        if !is_untouched(&edit.document) {
            return Ok(Self::draw(&original, &edit.document, file));
        }
        let see_through = original
            .pixels()
            .as_chunks::<4>()
            .0
            .iter()
            .any(|px| px[3] == 0);
        let mut finished = Self::draw(&original, &edit.document, file);
        if !see_through && holds_only_the_picture(&bytes) {
            finished.untouched = media_type(&bytes).map(|kind| (bytes.into(), kind));
        }
        Ok(finished)
    }

    /// Encodes for a destination, in the first type that it takes.
    pub fn export(&self, takes: impl Fn(&str) -> bool) -> Result<Export, Problem> {
        if let Some((bytes, kind)) = self.untouched.as_ref().filter(|(_, kind)| takes(kind)) {
            let extension = match *kind {
                "image/jpeg" => "jpg",
                "image/webp" => "webp",
                _ => "png",
            };
            return Ok(Export {
                file_name: format!("{}.{extension}", self.name),
                media_type: (*kind).into(),
                bytes: bytes.clone(),
            });
        }
        let formats = [Format::PngSmall, Format::Jpeg { quality: 90 }, Format::WebP];
        let format = formats.into_iter().find(|f| takes(f.media_type()));
        let format = format.ok_or_else(|| {
            Problem::new(
                "This destination does not take pictures. Choose another one.",
                "no image type accepted",
            )
        })?;
        Ok(Export {
            file_name: format!("{}.{}", self.name, format.extension()),
            media_type: format.media_type().into(),
            bytes: codec::encode(&self.image, format)?.into(),
        })
    }
}

/// Waits until the newest edits are on the disk. Without them the picture could show what the
/// user hid a second ago.
fn settle(services: &Services) -> Result<(), Problem> {
    for _ in 0..20 {
        services.saver.flush();
        if services.saver.is_idle() {
            return Ok(());
        }
        // Somebody is drawing in another window at this moment.
        std::thread::sleep(Duration::from_millis(25));
    }
    Err(Problem::new(
        "Your latest edits are not saved yet, so this picture could show something you hid. Copy or share it from the editor.",
        "the edits did not reach the disk",
    ))
}

/// A small copy that fits in `side` by `side`, for lists.
pub fn shrink(image: &Bitmap, width: u32, height: u32) -> Bitmap {
    let scale = (f64::from(width) / f64::from(image.width().max(1)))
        .min(f64::from(height) / f64::from(image.height().max(1)));
    if scale >= 1.0 {
        return image.clone();
    }
    let size = |side: u32| ((f64::from(side) * scale).round() as u32).max(1);
    let (w, h) = (size(image.width()), size(image.height()));
    let view = image::ImageBuffer::<image::Rgba<u8>, _>::from_raw(
        image.width(),
        image.height(),
        image.pixels(),
    );
    let small = view.map(|view| image::imageops::thumbnail(&view, w, h));
    small
        .and_then(|small| Bitmap::from_rgba(w, h, small.into_raw()).ok())
        .unwrap_or_else(|| Bitmap::new(w, h))
}

pub fn texture(
    ctx: &eframe::egui::Context,
    name: &str,
    image: &Bitmap,
) -> eframe::egui::TextureHandle {
    let size = [image.width() as usize, image.height() as usize];
    let picture = eframe::egui::ColorImage::from_rgba_unmultiplied(size, image.pixels());
    ctx.load_texture(name, picture, eframe::egui::TextureOptions::LINEAR)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_with_more_than_the_picture_is_not_sent_as_it_is() {
        let image = Bitmap::from_rgba(2, 2, [9, 8, 7, 255].repeat(4)).unwrap();
        for format in [Format::PngFast, Format::Jpeg { quality: 90 }] {
            let bytes = codec::encode(&image, format).unwrap();
            assert!(holds_only_the_picture(&bytes), "{format:?}");
            assert!(!holds_only_the_picture(
                &[&bytes[..], b"old picture"].concat()
            ));
            assert!(!holds_only_the_picture(&bytes[..bytes.len() - 3]));
        }
        let png = codec::encode(&image, Format::PngFast).unwrap();
        let note = [&[0, 0, 0, 1][..], b"tEXt", b"x", &[0; 4]].concat();
        assert!(!holds_only_the_picture(
            &[&png[..33], &note, &png[33..]].concat()
        ));
        let jpeg = codec::encode(&image, Format::Jpeg { quality: 90 }).unwrap();
        let place = [&[0xff, 0xe1, 0, 6][..], b"Exif"].concat();
        assert!(!holds_only_the_picture(
            &[&jpeg[..2], &place, &jpeg[2..]].concat()
        ));
        // A small copy inside the JFIF header, 1 pixel high and wide.
        assert_eq!(&jpeg[2..6], [0xff, 0xe0, 0, 16]);
        let mut small = jpeg.clone();
        (small[5], small[18], small[19]) = (19, 1, 1);
        small.splice(20..20, [1, 2, 3]);
        assert_eq!(codec::decode(&small).unwrap().width(), 2);
        assert!(!holds_only_the_picture(&small));
        // A note between two parts of the picture.
        let end = jpeg.len() - 2;
        let note = [0xff, 0xfe, 0, 4, 7, 7];
        assert!(!holds_only_the_picture(
            &[&jpeg[..end], &note, &jpeg[end..]].concat()
        ));
    }
}
