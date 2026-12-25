//! Segoe UI, and other fonts of the system for the scripts that it lacks.
use super::SEMIBOLD;
use eframe::egui::{
    self,
    epaint::text::{FallbackRequest, FontInsert, FontPriority, InsertFontFamily},
    FontData, FontDefinitions, FontFamily,
};
use std::{path::PathBuf, sync::Arc};

fn folder() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("WINDIR")?).join("Fonts"))
}

pub fn install(ctx: &egui::Context) {
    ctx.set_fonts(main());
    // egui asks only for characters that no loaded font has, so the large fonts cost nothing
    // until somebody needs them.
    ctx.add_font_provider(Arc::new(find));
}

/// The first file that exists gives the font. Windows 11 always has Segoe UI and Consolas, but a
/// stripped-down installation may not, and egui cannot draw anything without a font.
const TEXT: &[&str] = &["segoeui.ttf", "arial.ttf", "tahoma.ttf", "micross.ttf"];
const BOLD: &[&str] = &["seguisb.ttf", "segoeuib.ttf", "arialbd.ttf"];
const FIXED: &[&str] = &["consola.ttf", "cour.ttf", "lucon.ttf"];

fn main() -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    let semibold = FontFamily::Name(SEMIBOLD.into());
    // Text comes first, because the other two fall back to it.
    let wanted = [
        ("text", TEXT, FontFamily::Proportional),
        ("bold", BOLD, semibold),
        ("fixed", FIXED, FontFamily::Monospace),
    ];
    for (name, files, family) in wanted {
        let mut chain = fonts.families.get(&family).cloned().unwrap_or_default();
        for other in &fonts.families[&FontFamily::Proportional] {
            if !chain.contains(other) {
                chain.push(other.clone());
            }
        }
        let read = |file: &&str| std::fs::read(folder()?.join(file)).ok();
        if let Some(bytes) = files.iter().find_map(read) {
            let data = Arc::new(FontData::from_owned(bytes));
            fonts.font_data.insert(name.into(), data);
            chain.insert(0, name.into());
        }
        fonts.families.insert(family, chain);
    }
    fonts
}

/// Fonts of Windows 10 and 11 that have this character, the best first.
fn files_for(c: char) -> &'static [&'static str] {
    match u32::from(c) {
        0x1100..=0x11ff | 0x3130..=0x318f | 0xa960..=0xa97f | 0xac00..=0xd7ff => &["malgun.ttf"],
        0x3040..=0x30ff | 0x31f0..=0x31ff | 0xff65..=0xff9f => &["YuGothR.ttc", "msgothic.ttc"],
        0x2e80..=0x9fff | 0xf900..=0xfaff | 0xfe30..=0xfe4f | 0xff00..=0xffef => {
            &["msyh.ttc", "msjh.ttc", "simsun.ttc", "YuGothR.ttc"]
        }
        0x2_0000..=0x3_ffff => &["simsunb.ttf", "msyh.ttc"],
        0x0900..=0x0dff | 0xa8e0..=0xa8ff | 0x1cd0..=0x1cff => &["Nirmala.ttc", "Nirmala.ttf"],
        0x0e00..=0x0eff | 0x1780..=0x17ff | 0x19e0..=0x19ff => &["LeelawUI.ttf"],
        0x0f00..=0x0fff => &["himalaya.ttf"],
        0x1000..=0x109f | 0xa9e0..=0xa9ff | 0xaa60..=0xaa7f => &["mmrtext.ttf"],
        0x1200..=0x139f | 0x07c0..=0x07ff | 0x2d30..=0x2ddf => &["ebrima.ttf"],
        0x13a0..=0x167f => &["gadugi.ttf"],
        0x1800..=0x18af => &["monbaiti.ttf"],
        0xa000..=0xa4cf => &["msyi.ttf"],
        0x1_f000..=0x1_faff => &["seguiemj.ttf", "seguisym.ttf"],
        _ => &["seguisym.ttf", "seguiemj.ttf", "seguihis.ttf"],
    }
}

fn find(request: &FallbackRequest<'_>) -> Option<FontInsert> {
    let c = request.cluster.chars().next()?;
    let folder = folder()?;
    files_for(c).iter().find_map(|file| {
        let bytes = std::fs::read(folder.join(file)).ok()?;
        let family = |family| InsertFontFamily {
            family,
            priority: FontPriority::Lowest,
        };
        Some(FontInsert {
            name: (*file).into(),
            data: FontData::from_owned(bytes),
            families: vec![
                family(FontFamily::Proportional),
                family(FontFamily::Name(SEMIBOLD.into())),
                family(FontFamily::Monospace),
            ],
        })
    })
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use eframe::egui::{FontId, RawInput};

    #[test]
    fn every_kind_of_text_has_a_font_of_windows() {
        let fonts = main();
        for name in ["text", "bold", "fixed"] {
            assert!(fonts.font_data.contains_key(name), "{name}");
        }
        for (family, chain) in &fonts.families {
            assert!(!chain.is_empty(), "{family:?} has no font");
            assert!(chain.iter().all(|name| fonts.font_data.contains_key(name)));
        }
    }

    /// Window titles and annotations can be in any script.
    #[test]
    fn other_scripts_are_found_in_the_fonts_of_windows() {
        let ctx = egui::Context::default();
        install(&ctx);
        let text = "港の計画 항구 พอร์ต बंदरगाह ተክል";
        let mut show = |ui: &mut egui::Ui| {
            ui.label(text);
        };
        for _ in 0..3 {
            let mut output = ctx.run_ui(RawInput::default(), &mut show);
            output.textures_delta.clear();
        }
        let id = FontId::proportional(13.0);
        for c in text.chars().filter(|c| !c.is_whitespace()) {
            let known = ctx.fonts_mut(|f| f.has_glyph(&id, c));
            assert!(known, "{c} would be shown as a box");
        }
    }
}
