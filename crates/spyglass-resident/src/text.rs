//! A small text renderer: system fonts, one line at a time, grey antialiasing. The fonts are read
//! from disk when a `Fonts` is made and freed with it.
use ab_glyph::{Font, FontVec, GlyphId, PxScale};
use spyglass_ui_model::palette::Rgb;
use std::{
    cell::OnceCell,
    path::{Path, PathBuf},
};
use tiny_skia::{Pixmap, PremultipliedColorU8};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Weight {
    Regular,
    Semibold,
}

pub struct Fonts {
    regular: Option<FontVec>,
    semibold: Option<FontVec>,
    /// For characters outside the main font, such as Japanese window titles. Read when needed.
    others: OnceCell<Vec<FontVec>>,
}

/// The first one that exists is used. Windows, then the usual Linux desktops, then macOS.
const REGULAR: &[&str] = &[
    "segoeui.ttf",
    "DejaVuSans.ttf",
    "NotoSans-Regular.ttf",
    "LiberationSans-Regular.ttf",
    "Cantarell-Regular.otf",
    "Arial.ttf",
];
const SEMIBOLD: &[&str] = &[
    "seguisb.ttf",
    "DejaVuSans-Bold.ttf",
    "NotoSans-Bold.ttf",
    "LiberationSans-Bold.ttf",
    "Cantarell-Bold.otf",
    "Arial Bold.ttf",
];
const OTHERS: &[&str] = &[
    "seguisym.ttf",
    "YuGothR.ttc",
    "msyh.ttc",
    "malgun.ttf",
    "LeelawUI.ttf",
    "Nirmala.ttc",
    "NotoSansCJK-Regular.ttc",
    "Arial Unicode.ttf",
];

/// Folders with fonts, and how deep to look below them. Linux systems do not agree on the names of
/// the folders inside.
fn folders() -> (Vec<PathBuf>, u32) {
    if cfg!(windows) {
        let windows = std::env::var_os("WINDIR").map(PathBuf::from);
        return (windows.map(|w| w.join("Fonts")).into_iter().collect(), 0);
    }
    let fixed = [
        "/System/Library/Fonts",
        "/Library/Fonts",
        "/usr/share/fonts",
        "/usr/local/share/fonts",
        "/run/current-system/sw/share/X11/fonts",
    ];
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let own = home.map(|h| h.join(".local/share/fonts"));
    let all = fixed.map(PathBuf::from).into_iter().chain(own);
    (all.collect(), 3)
}

/// Finds `name` in `folder` or below it.
fn find(folder: &Path, name: &str, depth: u32) -> Option<PathBuf> {
    let here = folder.join(name);
    if here.is_file() {
        return Some(here);
    }
    let deeper = depth.checked_sub(1)?;
    let inside = std::fs::read_dir(folder).ok()?.flatten();
    let mut folders = inside.map(|e| e.path()).filter(|p| p.is_dir());
    folders.find_map(|f| find(&f, name, deeper))
}

fn load(name: &str) -> Option<FontVec> {
    let (folders, depth) = folders();
    let path = folders.iter().find_map(|f| find(f, name, depth))?;
    FontVec::try_from_vec_and_index(std::fs::read(path).ok()?, 0).ok()
}

/// One glyph of a laid out line.
struct Placed<'a> {
    font: &'a FontVec,
    glyph: GlyphId,
    scale: PxScale,
    x: f32,
}

impl Default for Fonts {
    fn default() -> Self {
        let first = |names: &[&str]| names.iter().find_map(|n| load(n));
        Self {
            regular: first(REGULAR),
            semibold: first(SEMIBOLD),
            others: OnceCell::new(),
        }
    }
}

impl Fonts {
    /// Draws no text at all, for pictures with only icons.
    pub fn none() -> Self {
        Self {
            regular: None,
            semibold: None,
            others: OnceCell::new(),
        }
    }

    fn main(&self, weight: Weight) -> Option<&FontVec> {
        match weight {
            Weight::Regular => self.regular.as_ref().or(self.semibold.as_ref()),
            Weight::Semibold => self.semibold.as_ref().or(self.regular.as_ref()),
        }
    }

    /// `size` is the em size in pixels.
    fn place(&self, text: &str, size: f32, weight: Weight) -> (Vec<Placed<'_>>, f32) {
        let Some(main) = self.main(weight) else {
            return (Vec::new(), 0.0);
        };
        let (mut out, mut x) = (Vec::new(), 0.0);
        let mut last: Option<(&FontVec, GlyphId)> = None;
        for c in text.chars().filter(|c| !c.is_control()) {
            let mut font = main;
            if main.glyph_id(c).0 == 0 {
                let others = self
                    .others
                    .get_or_init(|| OTHERS.iter().filter_map(|n| load(n)).collect());
                font = others.iter().find(|f| f.glyph_id(c).0 != 0).unwrap_or(main);
            }
            let glyph = font.glyph_id(c);
            let unit = size / font.units_per_em().unwrap_or(2048.0);
            if let Some((before, id)) = last {
                if std::ptr::eq(before, font) {
                    x += font.kern_unscaled(id, glyph) * unit;
                }
            }
            let scale = PxScale::from(font.height_unscaled() * unit);
            out.push(Placed {
                font,
                glyph,
                scale,
                x,
            });
            x += font.h_advance_unscaled(glyph) * unit;
            last = Some((font, glyph));
        }
        (out, x)
    }

    pub fn width(&self, text: &str, size: f32, weight: Weight) -> f32 {
        self.place(text, size, weight).1
    }

    /// Draws one line. `middle` is the height of the middle of the capitals, so text and icons in
    /// one row line up.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &self,
        target: &mut Pixmap,
        text: &str,
        x: f32,
        middle: f32,
        size: f32,
        weight: Weight,
        color: Rgb,
    ) {
        // Capitals of the usual interface fonts are 0.7 em high. Whole pixels keep stems sharp.
        let baseline = (middle + size * 0.35).round();
        let (width, height) = (target.width() as i32, target.height() as i32);
        // Light text on a dark ground looks thinner than dark text on a light one.
        let light = color.iter().map(|c| u32::from(*c)).sum::<u32>() > 380;
        let gamma = if light { 0.85 } else { 0.72 };
        for p in self.place(text, size, weight).0 {
            let at = ab_glyph::point(x.round() + p.x, baseline);
            let Some(outline) = p
                .font
                .outline_glyph(p.glyph.with_scale_and_position(p.scale, at))
            else {
                continue;
            };
            let origin = outline.px_bounds().min;
            let pixels = target.pixels_mut();
            outline.draw(|gx, gy, cover| {
                let (px, py) = (origin.x as i32 + gx as i32, origin.y as i32 + gy as i32);
                if px < 0 || py < 0 || px >= width || py >= height {
                    return;
                }
                let pixel = &mut pixels[(py * width + px) as usize];
                *pixel = over(*pixel, color, cover.clamp(0.0, 1.0).powf(gamma));
            });
        }
    }

    /// Cuts the text with an ellipsis when it is wider than `limit`.
    pub fn shorten(&self, text: &str, size: f32, weight: Weight, limit: f32) -> String {
        if self.width(text, size, weight) <= limit {
            return text.to_owned();
        }
        let mut short: Vec<char> = text.chars().collect();
        while short.pop().is_some() {
            let try_this = short.iter().collect::<String>().trim_end().to_owned() + "…";
            if self.width(&try_this, size, weight) <= limit {
                return try_this;
            }
        }
        String::new()
    }

    /// Breaks at spaces. The last allowed line ends in an ellipsis when there is more.
    pub fn wrap(
        &self,
        text: &str,
        size: f32,
        weight: Weight,
        limit: f32,
        lines: usize,
    ) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let mut words = text.split_whitespace().peekable();
        while words.peek().is_some() && out.len() < lines {
            if out.len() + 1 == lines {
                let rest = words.by_ref().collect::<Vec<_>>().join(" ");
                out.push(self.shorten(&rest, size, weight, limit));
                break;
            }
            let mut line = String::new();
            while let Some(word) = words.peek() {
                let longer = if line.is_empty() {
                    (*word).to_owned()
                } else {
                    format!("{line} {word}")
                };
                if !line.is_empty() && self.width(&longer, size, weight) > limit {
                    break;
                }
                line = longer;
                words.next();
            }
            out.push(self.shorten(&line, size, weight, limit));
        }
        out
    }
}

fn over(back: PremultipliedColorU8, color: Rgb, alpha: f32) -> PremultipliedColorU8 {
    let mix = |c: u8, b: u8| (f32::from(c) * alpha + f32::from(b) * (1.0 - alpha)).round() as u8;
    let a = mix(255, back.alpha());
    PremultipliedColorU8::from_rgba(
        mix(color[0], back.red()).min(a),
        mix(color[1], back.green()).min(a),
        mix(color[2], back.blue()).min(a),
        a,
    )
    .unwrap_or(back)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_font_is_found_in_the_folders_below_but_not_too_deep() {
        let top = tempfile::tempdir().unwrap();
        let deep = top.path().join("truetype/dejavu");
        std::fs::create_dir_all(&deep).unwrap();
        std::fs::write(deep.join("a.ttf"), "").unwrap();
        assert_eq!(find(top.path(), "a.ttf", 2), Some(deep.join("a.ttf")));
        assert_eq!(find(top.path(), "a.ttf", 1), None);
        assert_eq!(find(top.path(), "b.ttf", 9), None);
    }

    #[test]
    fn measuring_shortening_and_wrapping_agree() {
        let fonts = Fonts::default();
        if fonts.regular.is_none() {
            return; // A computer without any known font.
        }
        let w = |t: &str| fonts.width(t, 13.0, Weight::Regular);
        assert!(w("Copy text") > w("Copy") && w("") == 0.0);
        let text = "Another program uses the clipboard. The capture is saved. Choose Copy.";
        let lines = fonts.wrap(text, 13.0, Weight::Regular, 150.0, 9);
        assert!(lines.len() >= 3 && lines.iter().all(|l| w(l) <= 150.0));
        assert_eq!(lines.join(" "), text);
        let two = fonts.wrap(text, 13.0, Weight::Regular, 150.0, 2);
        assert!(two.len() == 2 && two[1].ends_with('…'));
        assert_eq!(
            fonts.wrap("", 13.0, Weight::Regular, 150.0, 2),
            Vec::<String>::new()
        );
    }

    #[test]
    fn drawing_outside_the_target_is_safe() {
        let mut p = Pixmap::new(20, 10).unwrap();
        let fonts = Fonts::default();
        fonts.draw(
            &mut p,
            "Wide text 日本",
            -30.0,
            2.0,
            24.0,
            Weight::Semibold,
            [0, 0, 0],
        );
    }
}
