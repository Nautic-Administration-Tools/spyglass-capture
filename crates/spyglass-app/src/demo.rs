//! `SPYGLASS_DEMO=home`: draws the studio windows into PNG files without a window or a graphics
//! card. `SPYGLASS_SHOTS` is the folder; without it the pictures go to `shots`.
mod pages;
pub mod raster;
pub mod sounds;

use crate::{
    home::{Home, Resident, SIZE},
    theme,
};
use anyhow::{bail, Context as _, Result};
use eframe::egui::{Context, Pos2, RawInput, Rect, Theme, Ui, Vec2, ViewportId};
use raster::Raster;
use spyglass_core::{audio::AudioNow, settings::CaptureKeys, Bitmap};
use spyglass_ui_model::{
    commands::{Available, CommandId, COMMANDS},
    hotkeys::{key_in, Binding},
    studio::Status,
};
use std::path::PathBuf;

/// Stands for the first start in the list below.
const FIRST: &str = "first start";

pub fn write(view: &str) -> Result<()> {
    if view != "home" {
        bail!("The studio has SPYGLASS_DEMO=home. Overlay and panel belong to spyglass");
    }
    let running = || Resident::Running(status());
    let states = [
        ("home", running(), ""),
        (
            "home-key-taken",
            Resident::Running(status_with_taken_key()),
            "",
        ),
        ("home-not-running", Resident::Absent, ""),
        ("home-first", running(), FIRST),
        (
            "home-first-key-taken",
            Resident::Running(status_with_taken_key()),
            FIRST,
        ),
        ("home-search", running(), "read"),
        ("home-recording", Resident::Running(everything(false)), ""),
        ("home-all", Resident::Running(everything(true)), ""),
    ];
    for theme in [Theme::Light, Theme::Dark] {
        for (name, resident, query) in &states {
            let mut home = match *query {
                FIRST => Home::first("C:\\Users\\Robin\\Pictures\\Spyglass"),
                query => Home::searching(query),
            };
            let image = offscreen(theme, SIZE, 1.5, 3, |ui| {
                home.show(ui, resident);
            });
            let kind = if theme == Theme::Dark {
                "dark"
            } else {
                "light"
            };
            save(&format!("{name}-{kind}.png"), &image)?;
        }
    }
    pages::write()
}

fn save(name: &str, image: &Bitmap) -> Result<()> {
    let folder = PathBuf::from(std::env::var_os("SPYGLASS_SHOTS").unwrap_or("shots".into()));
    std::fs::create_dir_all(&folder)?;
    let path = folder.join(name);
    let (width, height) = (image.width(), image.height());
    image::save_buffer(
        &path,
        image.pixels(),
        width,
        height,
        image::ColorType::Rgba8,
    )
    .with_context(|| format!("{} could not be written", path.display()))?;
    println!("{}", path.display());
    Ok(())
}

/// What a healthy resident answers now.
pub fn status() -> Status {
    let available = Available {
        screen_capture: true,
        window_list: true,
        text_recognition: true,
        history: true,
        settings: true,
        ..Available::default()
    };
    let bind = |command: CommandId| {
        let keys = key_in(&CaptureKeys::default(), command)?;
        Some(Binding {
            command,
            keys,
            problem: None,
        })
    };
    Status {
        keys: COMMANDS.iter().filter_map(|c| bind(c.id)).collect(),
        available,
        has_capture: true,
        has_tray: true,
        ..Status::default()
    }
}

/// With both kinds of recording, and perhaps none running.
fn everything(idle: bool) -> Status {
    let mut status = status();
    status.available.record_video = true;
    status.available.record_audio = true;
    status.audio = (!idle).then(|| AudioNow {
        started: true,
        ms: 83_000,
        ..AudioNow::default()
    });
    status
}

pub fn status_with_taken_key() -> Status {
    let mut status = status();
    let main = status
        .keys
        .iter_mut()
        .find(|b| b.command == CommandId::CaptureRegion);
    if let Some(binding) = main {
        let why = format!("{} is already used by another program", binding.keys);
        binding.problem = Some(why);
    }
    status.has_capture = false;
    status
}

/// Runs a few passes, because egui needs more than one for some layouts, and paints the last.
pub fn offscreen(
    theme: Theme,
    size: Vec2,
    scale: f32,
    passes: usize,
    mut show: impl FnMut(&mut Ui),
) -> Bitmap {
    let ctx = Context::default();
    theme::install(&ctx);
    ctx.set_theme(theme);
    let mut raster = Raster::default();
    let pixels = |v: f32| (v * scale).round() as u32;
    let mut canvas = Bitmap::new(pixels(size.x), pixels(size.y));
    for pass in 0..passes.max(1) {
        let mut input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
            time: Some(pass as f64),
            max_texture_side: Some(8192),
            ..RawInput::default()
        };
        let viewport = input.viewports.entry(ViewportId::ROOT).or_default();
        viewport.native_pixels_per_point = Some(scale);
        let mut output = ctx.run_ui(input, &mut show);
        raster.update(&output.textures_delta);
        if pass + 1 == passes.max(1) {
            let primitives = ctx.tessellate(output.shapes, output.pixels_per_point);
            raster.paint(&mut canvas, &primitives, output.pixels_per_point);
        }
        raster.free(&output.textures_delta);
        output.textures_delta.clear();
    }
    canvas
}
