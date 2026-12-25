//! Measures the worker with a 4K image. Build with `--release` and run on a quiet computer:
//! `cargo run --release -p spyglass-plugin-worker --example measure`
use spyglass_core::{
    job::JobContext,
    registry::{SettingKind, SettingSpec, Values},
    Bitmap,
};
use spyglass_plugin_client::{EffectInfo, Plugin, PluginHost, WorkerConfig};
use std::{
    path::Path,
    process::Command,
    sync::Arc,
    time::{Duration, Instant},
};

const RUNS: usize = 7;

fn main() {
    let folder = std::env::current_exe().unwrap();
    let folder = folder.parent().and_then(Path::parent).unwrap();
    let name = format!("spyglass-plugin-worker{}", std::env::consts::EXE_SUFFIX);
    let program = folder.join(name);
    let size = std::fs::metadata(&program).unwrap().len();
    println!("worker file: {size} bytes");
    let host = PluginHost::new(WorkerConfig {
        time_limit: Duration::from_secs(120),
        ..WorkerConfig::new(program)
    });
    let (width, height) = (3840, 2160);
    let bytes = (0..width * height * 4u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 24) as u8);
    let picture = Bitmap::from_rgba(width, height, bytes.collect()).unwrap();
    let small = Bitmap::new(1, 1);

    let first = |image: &Bitmap| {
        host.stop();
        let start = Instant::now();
        apply(&host, "invert", true, image);
        start.elapsed()
    };
    show(
        "start to first reply, 1 pixel",
        (0..RUNS).map(|_| first(&small)),
    );
    memory(&host, "after 1 pixel");
    show("start and 4K invert", (0..RUNS).map(|_| first(&picture)));
    for (effect, parallel) in [
        ("invert", false),
        ("invert", true),
        ("tint", false),
        ("tint", true),
        ("blur", false),
        ("blur", true),
    ] {
        host.stop();
        apply(&host, "invert", true, &small);
        let runs = if effect == "blur" { 3 } else { RUNS };
        let times = (0..runs).map(|_| {
            let start = Instant::now();
            apply(&host, effect, parallel, &picture);
            start.elapsed()
        });
        show(&format!("4K {effect}, parallel: {parallel}"), times);
        memory(&host, effect);
    }
}

fn apply(host: &PluginHost, effect: &str, parallel: bool, image: &Bitmap) {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("fixtures/{effect}.wat"));
    let wasm = wat::parse_file(file).unwrap();
    let slider = |id: &str, default: f64| SettingSpec {
        id: id.into(),
        label: id.into(),
        kind: SettingKind::Slider {
            min: 0.0,
            max: 100.0,
            default,
        },
    };
    let color = SettingSpec {
        id: "color".into(),
        label: "Color".into(),
        kind: SettingKind::Color {
            default: [255, 128, 0, 255],
        },
    };
    let plugin = host.load(Plugin {
        id: "com.example.measure".into(),
        name: "Measure".into(),
        publisher: "Example".into(),
        settings: vec![slider("radius", 8.0), slider("strength", 40.0), color],
        effects: vec![EffectInfo {
            id: effect.into(),
            label: effect.into(),
            parallel,
        }],
        wasm: Arc::new(move || Ok(wasm.clone())),
    });
    let result = plugin.effects()[0].run(image, &Values::new(), &JobContext::default());
    result.unwrap();
}

fn show(what: &str, times: impl Iterator<Item = Duration>) {
    let mut times: Vec<f64> = times.map(|t| t.as_secs_f64() * 1000.0).collect();
    times.sort_by(f64::total_cmp);
    let (low, middle, high) = (times[0], times[times.len() / 2], times[times.len() - 1]);
    println!("{what}: median {middle:.0} ms ({low:.0} to {high:.0})");
}

fn memory(host: &PluginHost, when: &str) {
    let Some(id) = host.worker_id().filter(|_| cfg!(windows)) else {
        return;
    };
    let script = format!(
        "$p = Get-Process -Id {id}; '{{0:N1}} MB private now, {{1:N1}} MB working set at most' -f \
         ($p.PrivateMemorySize64 / 1MB), ($p.PeakWorkingSet64 / 1MB)"
    );
    let output = Command::new("powershell")
        .args(["-NoProfile", "-Command", &script])
        .output();
    if let Ok(output) = output {
        let text = String::from_utf8_lossy(&output.stdout);
        println!("  memory, {when}: {}", text.trim());
    }
}
