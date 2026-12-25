//! What an exported file holds besides the visible picture, and what hostile image files can do.
mod common;
use common::*;
use spyglass_core::{
    document::{Cover, Shape},
    Rect,
};
use spyglass_render::{decode, encode, render_to_share, Format};
use std::time::{Duration, Instant};

/// Imported pictures can keep colours under fully transparent parts. Nobody sees them in the
/// editor, but everybody who gets the file can read them.
#[test]
fn an_export_holds_no_invisible_colours() {
    let mut image = noise(60, 40, 5);
    for px in image.pixels_mut()[..60 * 20 * 4].as_chunks_mut::<4>().0 {
        px[3] = 0;
    }
    let out = render_to_share(&image, &document([]));
    let clear = out.pixels().as_chunks::<4>().0.iter().filter(|p| p[3] == 0);
    assert!(clear.clone().count() == 60 * 20 && clear.clone().all(|p| *p == [0; 4]));
    assert_eq!(out.pixels()[60 * 20 * 4..], image.pixels()[60 * 20 * 4..]);
}

/// The names of the parts of a file, in order.
fn parts(bytes: &[u8], format: Format) -> Vec<String> {
    let name = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
    let mut found = Vec::new();
    match format {
        Format::Jpeg { .. } => {
            let mut at = 2;
            loop {
                let kind = bytes[at + 1];
                found.push(format!("{kind:02x}"));
                at += 2 + u16::from_be_bytes([bytes[at + 2], bytes[at + 3]]) as usize;
                if kind == 0xda {
                    // Image data up to the end mark, which is the last thing in the file.
                    let end = bytes[at..].windows(2).position(|w| w == [0xff, 0xd9]);
                    assert_eq!(at + end.unwrap() + 2, bytes.len());
                    return found;
                }
            }
        }
        Format::WebP => {
            let mut at = 12;
            while at < bytes.len() {
                found.push(name(&bytes[at..at + 4]));
                let size = u32::from_le_bytes(bytes[at + 4..at + 8].try_into().unwrap()) as usize;
                at += 8 + size.next_multiple_of(2);
            }
        }
        _ => {
            let mut at = 8;
            while at < bytes.len() {
                let size = u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
                found.push(name(&bytes[at + 4..at + 8]));
                at += 12 + size;
            }
        }
    }
    found.dedup();
    found
}

const FORMATS: [Format; 4] = [
    Format::PngFast,
    Format::PngSmall,
    Format::Jpeg { quality: 90 },
    Format::WebP,
];

#[test]
fn files_hold_only_the_covered_picture() {
    let area = Rect::new(33, 21, 50, 30);
    let first = noise(120, 90, 1);
    let mut second = first.clone();
    let other = noise(120, 90, 2);
    for y in area.y as usize..area.bottom() as usize {
        let row = (y * 120 + 33) * 4..(y * 120 + 83) * 4;
        second.pixels_mut()[row.clone()].copy_from_slice(&other.pixels()[row]);
    }
    let cover = Cover::Solid;
    let doc = document([Shape::Redact { area, cover }]);
    for format in FORMATS {
        let file = |image| encode(&render_to_share(image, &doc), format).unwrap();
        // Byte for byte the same file, whatever was below the cover.
        assert!(file(&first) == file(&second), "{format:?}");
        let known: &[&str] = match format {
            Format::Jpeg { .. } => &["e0", "db", "c0", "c4", "da"],
            Format::WebP => &["VP8L"],
            _ => &["IHDR", "IDAT", "IEND"],
        };
        let parts = parts(&file(&first), format);
        assert!(
            parts.iter().all(|p| known.contains(&p.as_str())),
            "{format:?} {parts:?}"
        );
    }
}

/// Changed and cut files must give an error, never a panic or a long wait.
#[test]
fn damaged_files_are_refused_calmly() {
    let image = noise(40, 30, 3);
    let mut gif =
        b"GIF89a\x01\0\x01\0\x80\0\0\0\0\0\xff\xff\xff,\0\0\0\0\x01\0\x01\0\0\x02\x02D\x01\0;"
            .to_vec();
    gif[6] = 1;
    let mut files: Vec<_> = FORMATS
        .iter()
        .map(|f| encode(&image, *f).unwrap())
        .collect();
    files.push(gif);
    let mut random = 7u32;
    let mut next = || {
        random = random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (random >> 8) as usize
    };
    let started = Instant::now();
    for file in &files {
        for round in 0..400 {
            let mut bad = file.clone();
            // The start of a file holds the sizes, so it gets most of the changes.
            let reach = if round % 4 == 0 {
                bad.len()
            } else {
                bad.len().min(120)
            };
            for _ in 0..1 + next() % 4 {
                let at = next() % reach;
                bad[at] = next() as u8;
            }
            if round % 5 == 0 {
                bad.truncate(next() % bad.len());
            }
            let _ = decode(&bad);
        }
    }
    assert!(
        started.elapsed() < Duration::from_secs(60),
        "{:?}",
        started.elapsed()
    );
}
