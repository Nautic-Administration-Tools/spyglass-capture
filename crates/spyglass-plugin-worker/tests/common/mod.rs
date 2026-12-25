//! Shared by the tests. Every host ends its worker when it is dropped, also after a panic.
#![allow(dead_code)]
use spyglass_core::{
    registry::{SettingKind, SettingSpec},
    Bitmap,
};
use spyglass_plugin_client::{
    EffectInfo, LoadedPlugin, Plugin, PluginHost, WasmSource, WorkerConfig,
};
use std::{
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};

pub const WORKER: &str = env!("CARGO_BIN_EXE_spyglass-plugin-worker");

pub fn config() -> WorkerConfig {
    WorkerConfig {
        time_limit: Duration::from_secs(20),
        ..WorkerConfig::new(WORKER.into())
    }
}

pub fn wasm(fixture: &str) -> Vec<u8> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures");
    wat::parse_file(folder.join(fixture)).unwrap()
}

pub fn source(bytes: Vec<u8>) -> WasmSource {
    Arc::new(move || Ok(bytes.clone()))
}

fn setting(id: &str, kind: SettingKind) -> SettingSpec {
    SettingSpec {
        id: id.into(),
        label: id.into(),
        kind,
    }
}
fn slider(id: &str, max: f64, default: f64) -> SettingSpec {
    let min = 0.0;
    setting(id, SettingKind::Slider { min, max, default })
}

/// `effects` holds ids. A `*` at the end allows parallel work.
pub fn plugin(name: &str, wasm: WasmSource, effects: &[&str]) -> Plugin {
    let effects = effects.iter().map(|id| EffectInfo {
        id: id.trim_end_matches('*').into(),
        label: id.trim_end_matches('*').into(),
        parallel: id.ends_with('*'),
    });
    Plugin {
        id: "com.example.test".into(),
        name: name.into(),
        publisher: "Example".into(),
        settings: vec![
            slider("strength", 100.0, 40.0),
            slider("radius", 50.0, 8.0),
            setting(
                "color",
                SettingKind::Color {
                    default: [255, 128, 0, 255],
                },
            ),
            setting(
                "note",
                SettingKind::Text {
                    default: "hello".into(),
                },
            ),
            setting("api_key", SettingKind::Secret),
        ],
        effects: effects.collect(),
        wasm,
    }
}

pub fn load(host: &PluginHost, fixture: &str, effects: &[&str]) -> LoadedPlugin {
    host.load(plugin("Warm Tint", source(wasm(fixture)), effects))
}

pub fn picture(width: u32, height: u32) -> Bitmap {
    let bytes = (0..width * height * 4).map(|i| (i.wrapping_mul(2_654_435_761) >> 24) as u8);
    Bitmap::from_rgba(width, height, bytes.collect()).unwrap()
}

pub fn wait_until(limit: Duration, mut test: impl FnMut() -> bool) -> bool {
    let end = Instant::now() + limit;
    while !test() {
        if Instant::now() > end {
            return false;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    true
}

pub fn invert(input: &Bitmap) -> Bitmap {
    let mut out = input.clone();
    for pixel in out.pixels_mut().as_chunks_mut::<4>().0 {
        pixel[..3].iter_mut().for_each(|v| *v = 255 - *v);
    }
    out
}

pub fn tint(input: &Bitmap, color: [u8; 3], strength: u32) -> Bitmap {
    let mut out = input.clone();
    for pixel in out.pixels_mut().as_chunks_mut::<4>().0 {
        for (value, color) in pixel.iter_mut().zip(color) {
            let sum = *value as u32 * (100 - strength) + color as u32 * strength;
            *value = (sum / 100) as u8;
        }
    }
    out
}

pub fn blur(input: &Bitmap, radius: i64) -> Bitmap {
    let along = |from: &Bitmap, dx: i64, dy: i64| {
        let (w, h) = (from.width() as i64, from.height() as i64);
        let mut out = Bitmap::new(from.width(), from.height());
        for (i, value) in out.pixels_mut().iter_mut().enumerate() {
            let (x, y, channel) = (i as i64 / 4 % w, i as i64 / 4 / w, i % 4);
            let sum: u32 = (-radius..=radius)
                .map(|k| {
                    let x = (x + k * dx).clamp(0, w - 1);
                    let y = (y + k * dy).clamp(0, h - 1);
                    from.pixels()[(y * w + x) as usize * 4 + channel] as u32
                })
                .sum();
            *value = (sum / (2 * radius as u32 + 1)) as u8;
        }
        out
    };
    along(&along(input, 1, 0), 0, 1)
}
