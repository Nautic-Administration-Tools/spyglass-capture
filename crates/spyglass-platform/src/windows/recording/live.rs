//! A live look at process loopback, only against a helper of this test that plays a very quiet
//! tone. Run it by hand:
//! `cargo test -p spyglass-platform --features recording -- --ignored --nocapture loopback`
use super::{prepare_recording, SystemClock, SystemSound};
use crate::recording::{Clock, SoundSystem};
use std::{
    process::Command,
    time::{Duration, Instant},
};

#[test]
#[ignore = "plays a quiet tone and opens the sound of the helper process"]
fn process_loopback_hears_the_helper() {
    prepare_recording().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let wave = dir.path().join("tone.wav");
    std::fs::write(&wave, tone(8)).unwrap();
    let script = format!(
        "(New-Object Media.SoundPlayer '{}').PlaySync()",
        wave.display()
    );
    let mut helper = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .spawn()
        .unwrap();
    let system = SystemSound::new().unwrap();
    let mut sound = system.open_program(helper.id());
    let (mut packets, mut frames, mut loudest) = (0, 0, 0u16);
    // Frames after the tone was first heard, and how late the latest packet was.
    let (mut heard, mut late) = (0, 0);
    let start = Instant::now();
    while let Ok(stream) = sound.as_mut() {
        // The helper takes a few seconds to start.
        if start.elapsed() > Duration::from_secs(20) || heard > 3 * 48_000 {
            break;
        }
        while let Some(packet) = stream.read().unwrap() {
            packets += 1;
            frames += packet.samples.len() / 2;
            let peak = packet.samples.iter().map(|s| s.unsigned_abs()).max();
            loudest = loudest.max(peak.unwrap_or(0));
            if loudest > 20 {
                heard += packet.samples.len() / 2;
                late = SystemClock.now() - packet.time;
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let _ = helper.kill();
    let _ = helper.wait();
    if let Err(e) = &sound {
        panic!("not opened: {e:#}");
    }
    println!("{packets} packets, {frames} frames, {heard} heard, loudest {loudest}, late {late}");
    assert!(heard > 2 * 48_000, "{heard} of {frames} frames heard");
    assert!(loudest > 20, "{loudest}");
}

/// How long each part of the list of sources takes. It opens no sound and shows no names.
#[test]
#[ignore = "a measurement of this computer"]
fn the_list_of_sources_in_time() {
    use crate::recording::Flow;
    let mut since = Instant::now();
    let mut said = |what: &str, count: usize| {
        println!("{what}: {count} in {:?}", since.elapsed());
        since = Instant::now();
    };
    prepare_recording().unwrap();
    said("prepare", 1);
    let system = SystemSound::new().unwrap();
    said("enumerator", 1);
    for flow in [Flow::Speakers, Flow::Microphone] {
        said(
            "default",
            usize::from(system.default_device(flow).is_some()),
        );
        said("devices", system.devices(flow).unwrap().len());
    }
    said("programs", system.programs().unwrap().len());
    said("sessions", system.sessions().unwrap().len());
    let windowed = system.windowed().unwrap();
    said("windows", windowed.len());
    let titles = windowed.iter().filter_map(|p| system.title(*p)).count();
    said("titles", titles);
}

/// A very quiet 440 Hz tone as a wave file.
fn tone(seconds: u32) -> Vec<u8> {
    let rate = 48_000u32;
    let data = rate * seconds * 2;
    let mut out = Vec::new();
    out.extend(b"RIFF");
    out.extend((36 + data).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes());
    out.extend([1u16, 1].iter().flat_map(|v| v.to_le_bytes()));
    out.extend(rate.to_le_bytes());
    out.extend((rate * 2).to_le_bytes());
    out.extend([2u16, 16].iter().flat_map(|v| v.to_le_bytes()));
    out.extend(b"data");
    out.extend(data.to_le_bytes());
    for i in 0..rate * seconds {
        let value = (f64::from(i) * 440.0 * std::f64::consts::TAU / f64::from(rate)).sin() * 100.0;
        out.extend((value as i16).to_le_bytes());
    }
    out
}
