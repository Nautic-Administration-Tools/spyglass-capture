//! Measurements of the audio side with made-up sources. Nothing of this computer is listened to.
//! Run them in a release build, one at a time:
//! `cargo test --release -p spyglass-recorder --test bench -- --ignored --nocapture <name>`
//! `scripts` outside measure processor time and memory of `ten_seconds_*`.
#![cfg(windows)]
mod common;

use common::*;
use spyglass_core::{
    audio::AudioSource,
    recording::{line, AudioJob, Request},
};
use spyglass_platform::recording::SECOND;
use spyglass_recorder::{serve, Devices};
use std::{
    io::Write,
    path::Path,
    time::{Duration, Instant},
};

fn sources() -> Vec<AudioSource> {
    vec![
        AudioSource::DefaultSpeakers,
        AudioSource::DefaultMicrophone,
        AudioSource::App {
            program: "made-up.exe".into(),
            name: "Made up".into(),
        },
    ]
}

/// Many made-up programs, as a busy computer has.
fn busy() -> Fake {
    let fake = Fake::new();
    let mut world = fake.system.world.borrow_mut();
    for n in 0..250 {
        world.run(1000 + n, 1, &format!("made-up-{n}.exe"));
    }
    world.run(7, 1, "made-up.exe");
    world.windowed = (1000..1015).collect();
    drop(world);
    fake
}

fn job(folder: &Path, separate: bool) -> AudioJob {
    AudioJob {
        sources: sources(),
        separate_files: separate,
        folder: folder.to_owned(),
        stem: "bench".into(),
        temporary: folder.join("bench.recording.m4a"),
        inbox: folder.join("inbox"),
        time_ms: 1,
        transcript: None,
    }
}

/// Notes when each report came.
struct Timed(Instant, Vec<(String, Duration)>);

impl Write for Timed {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        let text = String::from_utf8_lossy(bytes).chars().take(14).collect();
        self.1.push((text, self.0.elapsed()));
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn record(separate: bool, seconds: u64) {
    let dir = tempfile::tempdir().unwrap();
    let (read, mut write) = std::io::pipe().unwrap();
    let text = line(&Request::StartAudio(job(dir.path(), separate)));
    write.write_all(text.as_bytes()).unwrap();
    let stopper = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(seconds));
        let at = Instant::now();
        write.write_all(line(&Request::Stop).as_bytes()).unwrap();
        at
    });
    let mut output = Timed(Instant::now(), Vec::new());
    let start = output.0;
    serve(std::io::BufReader::new(read), &mut output, &mut busy());
    let asked = stopper.join().unwrap() - start;
    let of = |name: &str| output.1.iter().find(|r| r.0.contains(name)).map(|r| r.1);
    let started = of("started").unwrap();
    let saved = of("savedaudio").unwrap() - asked;
    let levels = output.1.iter().filter(|r| r.0.contains("levels")).count();
    println!(
        "start to Started {} ms, Stop to SavedAudio {} ms, {levels} levels",
        started.as_millis(),
        saved.as_millis()
    );
}

#[test]
#[ignore = "a measurement"]
fn ten_seconds_mixed() {
    record(false, 10);
}

#[test]
#[ignore = "a measurement"]
fn ten_seconds_separate() {
    record(true, 10);
}

#[test]
#[ignore = "a measurement"]
fn ten_seconds_listen() {
    let (read, mut write) = std::io::pipe().unwrap();
    let text = line(&Request::Listen { sources: sources() });
    write.write_all(text.as_bytes()).unwrap();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(10));
        drop(write);
    });
    let mut output = Timed(Instant::now(), Vec::new());
    serve(std::io::BufReader::new(read), &mut output, &mut busy());
    let levels = output.1.iter().filter(|r| r.0.contains("levels")).count();
    println!(
        "first report after {} ms, {levels} levels",
        output.1[0].1.as_millis()
    );
}

/// An hour of made-up sound goes through the encoder, then the file is completed and copied.
#[test]
#[ignore = "a measurement, takes a while"]
fn an_hour() {
    let dir = tempfile::tempdir().unwrap();
    let mut fake = Fake::new();
    fake.sounds().unwrap();
    let path = dir.path().join("hour.m4a");
    let mut file = fake.audio_file(&path).unwrap();
    let samples: Vec<i16> = (0..9_600)
        .flat_map(|i| {
            let value = ((i * 37) % 4001 - 2000) as i16;
            [value, value]
        })
        .collect();
    let made = Instant::now();
    for n in 0..18_000 {
        file.sound(&samples, n * SECOND / 5).unwrap();
    }
    println!("encoded an hour in {} ms", made.elapsed().as_millis());
    // The encoder takes the sound much later than it was given. A real recording gives it as it
    // comes, so wait until it has caught up before the end is timed.
    let mut size = 0;
    loop {
        std::thread::sleep(Duration::from_secs(3));
        let now = std::fs::metadata(&path).unwrap().len();
        if now == size && now > 0 {
            break;
        }
        size = now;
    }
    println!("caught up after {} ms", made.elapsed().as_millis());
    let done = Instant::now();
    file.finish().unwrap();
    println!("finish {} ms", done.elapsed().as_millis());
    let size = std::fs::metadata(&path).unwrap().len();
    let settled = Instant::now();
    spyglass_core::mp4::settle(&path).unwrap();
    println!(
        "index for {} MB in {} ms",
        size / 1_000_000,
        settled.elapsed().as_millis()
    );
}
