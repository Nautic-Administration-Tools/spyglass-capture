//! Reading, writing and playing sound, with tones that the tests make themselves.
#![cfg(all(windows, feature = "sound"))]
use spyglass_core::sound::{Edit, Peaks};
use spyglass_platform::sound::{Player, SoundFile, SoundWriter, Speaker, CHANNELS, RATE};
use std::{
    path::Path,
    time::{Duration, Instant},
};

/// A tone of 440 Hz, written by hand, so that the reader is not tested with our own writer.
fn tone(path: &Path, rate: u32, ms: u64) {
    let samples: Vec<i16> = (0..u64::from(rate) * ms / 1000)
        .map(|i| ((i as f32 * 440.0 * std::f32::consts::TAU / rate as f32).sin() * 16_000.0) as i16)
        .collect();
    let data = samples.len() as u32 * 2;
    let mut bytes = Vec::from(*b"RIFF");
    bytes.extend((data + 36).to_le_bytes());
    bytes.extend(b"WAVEfmt ");
    bytes.extend(16u32.to_le_bytes());
    for part in [1u16, 1] {
        bytes.extend(part.to_le_bytes());
    }
    bytes.extend(rate.to_le_bytes());
    bytes.extend((rate * 2).to_le_bytes());
    for part in [2u16, 16] {
        bytes.extend(part.to_le_bytes());
    }
    bytes.extend(b"data");
    bytes.extend(data.to_le_bytes());
    bytes.extend(samples.iter().flat_map(|s| s.to_le_bytes()));
    std::fs::write(path, bytes).unwrap();
}

fn all(sound: &mut SoundFile) -> Vec<f32> {
    let mut all = Vec::new();
    while let Some(more) = sound.read().unwrap() {
        all.extend(more);
    }
    all
}

fn loudest(samples: &[f32]) -> f32 {
    samples.iter().fold(0.0, |most, s| most.max(s.abs()))
}

#[test]
fn a_file_is_read_at_the_rate_that_is_asked() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("tone.wav");
    tone(&path, 44_100, 2_000);
    let mut sound = SoundFile::open(&path, 16_000, 1).unwrap();
    assert!(
        sound.length_ms().abs_diff(2_000) < 50,
        "{}",
        sound.length_ms()
    );
    let samples = all(&mut sound);
    assert!(samples.len().abs_diff(32_000) < 800, "{}", samples.len());
    assert!((loudest(&samples) - 0.49).abs() < 0.05);
    sound.seek(1_500).unwrap();
    let rest = all(&mut sound);
    assert!(rest.len().abs_diff(8_000) < 400, "{}", rest.len());
    sound.seek(0).unwrap();
    assert!(all(&mut sound).len().abs_diff(samples.len()) < 100);
}

#[test]
fn m4a_and_wav_are_written_and_read_back() {
    let folder = tempfile::tempdir().unwrap();
    let samples: Vec<f32> = (0..RATE * 2)
        .flat_map(|i| {
            let s = (i as f32 * 440.0 * std::f32::consts::TAU / RATE as f32).sin() * 0.5;
            [s, s]
        })
        .collect();
    for name in ["out.m4a", "out.wav"] {
        let path = folder.path().join(name);
        let mut writer = SoundWriter::create(&path).unwrap();
        for chunk in samples.chunks(4_000) {
            writer.write(chunk).unwrap();
        }
        writer.finish().unwrap();
        let mut sound = SoundFile::open(&path, RATE, CHANNELS).unwrap();
        assert!(
            sound.length_ms().abs_diff(2_000) < 100,
            "{name} {}",
            sound.length_ms()
        );
        let back = all(&mut sound);
        assert!((back.len() / 2).abs_diff(96_000) < 4_800, "{name}");
        assert!((loudest(&back) - 0.5).abs() < 0.1, "{name}");
        // Also a place in the middle of a compressed file.
        sound.seek(1_000).unwrap();
        assert!(
            (all(&mut sound).len() / 2).abs_diff(48_000) < 4_800,
            "{name}"
        );
    }
}

#[test]
fn a_file_without_sound_says_so_in_a_sentence() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("notes.m4a");
    std::fs::write(&path, "not sound").unwrap();
    let why = SoundFile::open(&path, RATE, 2).err().unwrap();
    assert!(why.contains("sound"), "{why}");
    let why = SoundFile::open(&folder.path().join("gone.wav"), RATE, 2)
        .err()
        .unwrap();
    assert_eq!(why, "The file is not there");
}

/// Plays silence, so that nobody hears the test.
#[test]
fn the_player_goes_along_pauses_and_stops() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("tone.wav");
    tone(&path, RATE, 3_000);
    let mut edit = Edit::new(3_000);
    edit.silence(0, 3_000);
    let mut player = Player::new(&path);
    player.play(&edit, 500);
    let start = Instant::now();
    while player.now().position_ms < 900 {
        if let Some(problem) = player.now().problem {
            return eprintln!("skipped, no speaker: {problem}");
        }
        assert!(start.elapsed() < Duration::from_secs(10));
        std::thread::sleep(Duration::from_millis(10));
    }
    player.pause();
    let at = player.now().position_ms;
    std::thread::sleep(Duration::from_millis(80));
    assert_eq!(player.now().position_ms, at);
    player.play(&edit, 2_900);
    let start = Instant::now();
    while player.now().playing {
        assert!(start.elapsed() < Duration::from_secs(10), "the end");
        std::thread::sleep(Duration::from_millis(10));
    }
    player.stop();
    assert_eq!(player.now().position_ms, 2_900);
}

/// `cargo test -p spyglass-platform --features sound --release --test sound -- --ignored --nocapture`
#[test]
#[ignore = "a measurement"]
fn peaks_of_an_hour() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("hour.m4a");
    let mut writer = SoundWriter::create(&path).unwrap();
    let second: Vec<f32> = (0..RATE)
        .flat_map(|i| {
            let s = (i as f32 * 440.0 * std::f32::consts::TAU / RATE as f32).sin() * 0.5;
            [s, s]
        })
        .collect();
    let start = Instant::now();
    for _ in 0..3_600 {
        writer.write(&second).unwrap();
    }
    writer.finish().unwrap();
    let size = std::fs::metadata(&path).unwrap().len();
    println!("written in {:?}, {} MB", start.elapsed(), size / 1_000_000);
    let before = memory();
    let start = Instant::now();
    let mut sound = SoundFile::open(&path, 16_000, 1).unwrap();
    let mut peaks = Peaks::new(16_000, 1);
    while let Some(more) = sound.read().unwrap() {
        peaks.push(&more);
    }
    peaks.finish();
    println!(
        "read in {:?}, {} ms long, peaks {} KB, private memory {} -> {} MB",
        start.elapsed(),
        peaks.length_ms(),
        peaks.bytes() / 1_000,
        before,
        memory(),
    );
    drop((sound, peaks));
    println!("after closing {} MB", memory());
}

fn memory() -> usize {
    use windows::Win32::System::{
        ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS},
        Threading::GetCurrentProcess,
    };
    let mut counters = PROCESS_MEMORY_COUNTERS::default();
    // SAFETY: the out pointer is a local of the size that is given.
    let _ = unsafe {
        K32GetProcessMemoryInfo(
            GetCurrentProcess(),
            &mut counters,
            size_of_val(&counters) as u32,
        )
    };
    counters.PagefileUsage / 1_000_000
}
