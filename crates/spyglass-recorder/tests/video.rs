//! The real encoder with made-up pictures and sound, read back with the reader of Windows. Nothing
//! of the screen, the microphone or the speakers is used, except in the last test, which records a
//! small window that it makes itself.
#![cfg(windows)]
mod common;

use common::*;
use spyglass_core::{
    audio::AudioSource,
    inbox::{Inbox, Kind},
    mp4,
    recording::{line, Job, Report, Request},
    Rect,
};
use spyglass_platform::{
    probe,
    recording::{Clock, Pictures, SOUND_RATE},
};
use spyglass_recorder::{film::Plain, fit::Fit, recording::Recording, serve, sources::Sources};
use std::{path::Path, rc::Rc, time::Duration};

fn close(a: [u8; 3], b: [u8; 3]) -> bool {
    a.iter().zip(b).all(|(a, b)| a.abs_diff(b) < 24)
}

fn start(time: &Time, pictures: Colour, system: &System, path: &Path, sound: bool) -> Recording {
    let list = match sound {
        true => vec![AudioSource::DefaultSpeakers],
        false => Vec::new(),
    };
    let system = Rc::new(system.clone());
    let fit = Fit::of(pictures.size().0, pictures.size().1);
    let file = writer(path, fit.size, sound, true).unwrap();
    Recording::start(
        Rc::new(time.clone()),
        Box::new(Plain::new(Box::new(pictures), fit, file)),
        Sources::new(system, &list, time.now()),
        || {},
    )
    .unwrap()
}

/// Steps the recording through `ms` of its clock.
fn run(recording: &mut Recording, time: &Time, ms: i64) {
    for _ in 0..ms / 10 {
        // The clock is made up and the encoder is real, so it gets a moment.
        std::thread::sleep(Duration::from_millis(3));
        time.pass(10);
        recording.step().unwrap();
    }
}

#[test]
fn pictures_and_sound_come_back_with_their_size_length_and_colours() {
    spyglass_platform::prepare_recording().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.mp4");
    let time = Time::default();
    let (pictures, colour) = Colour::new(321, 241);
    let system = System::new(Rc::new(time.clone()));
    let mut recording = start(&time, pictures, &system, &path, true);
    assert_eq!(recording.size(), (320, 240));
    run(&mut recording, &time, 1000);
    colour.set(BLUE);
    // The tone stops after one second, the video goes on.
    system
        .world
        .borrow_mut()
        .volume
        .insert("speakers".into(), 0);
    run(&mut recording, &time, 2000);
    recording.finish().unwrap();

    let found = probe(&path).unwrap();
    assert_eq!((found.width, found.height), (320, 240));
    assert!(found.ms.abs_diff(3000) <= 100, "{} ms", found.ms);
    // Each change is written for a moment, and then twice a second.
    assert!(
        (18..45).contains(&found.pictures.len()),
        "{}",
        found.pictures.len()
    );
    let at = |ms: u64| found.pictures.iter().rev().find(|p| p.0 <= ms).unwrap().1;
    assert!(close(at(300), RED), "{:?}", at(300));
    assert!(close(at(2500), BLUE), "{:?}", at(2500));
    let seconds = found.sound_frames as f64 / f64::from(SOUND_RATE);
    assert!((seconds - 3.0).abs() < 0.1, "{seconds} s of sound");
    assert!(found.loudest > 6_000, "{}", found.loudest);
}

#[test]
fn a_pause_is_left_out_and_a_video_without_sound_works() {
    spyglass_platform::prepare_recording().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.mp4");
    let time = Time::default();
    let (pictures, colour) = Colour::new(128, 96);
    let system = System::new(Rc::new(time.clone()));
    let mut recording = start(&time, pictures, &system, &path, false);
    run(&mut recording, &time, 1000);
    recording.pause().unwrap();
    colour.set(BLUE);
    run(&mut recording, &time, 5000);
    colour.set(RED);
    recording.resume();
    run(&mut recording, &time, 1000);
    assert!(recording.ms().abs_diff(2000) <= 100);
    recording.finish().unwrap();
    let found = probe(&path).unwrap();
    assert!(found.ms.abs_diff(2000) <= 100, "{} ms", found.ms);
    assert!(
        found.pictures.iter().all(|p| close(p.1, RED)),
        "no pause picture"
    );
    assert_eq!(found.sound_frames, 0);
}

/// The reason for fragments: a stop in the middle of writing still leaves a video.
#[test]
fn a_file_that_was_never_completed_still_plays() {
    spyglass_platform::prepare_recording().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.mp4");
    let time = Time::default();
    let (pictures, _) = Colour::new(320, 240);
    let system = System::new(Rc::new(time.clone()));
    let mut recording = start(&time, pictures, &system, &path, false);
    run(&mut recording, &time, 8000);
    // Encoding runs on threads of Windows.
    std::thread::sleep(Duration::from_millis(1500));
    let copy = dir.path().join("b.mp4");
    std::fs::copy(&path, &copy).unwrap();
    recording.finish().unwrap();
    let found = probe(&copy).unwrap();
    println!(
        "unfinished: {} pictures, {} ms",
        found.pictures.len(),
        found.ms
    );
    assert!(found.pictures.len() > 12, "{}", found.pictures.len());
    assert!(close(found.pictures[10].1, RED));
}

fn job(folder: &Path) -> Job {
    Job {
        area: Rect::new(0, 0, 128, 96),
        folder: folder.join("videos"),
        stem: "harbour".into(),
        temporary: folder.join("videos").join("harbour.recording.mp4"),
        inbox: folder.join("inbox"),
        time_ms: 5,
        ..Job::default()
    }
}

fn serve_colour(job: Job, then: &[Request], after: Duration) -> (Report, String) {
    let mut text = line(&Request::Start(job));
    text.extend(then.iter().map(line));
    let mut output = Said::default();
    let report = serve(output.input(text, after), &mut output, &mut Fake::new());
    (report.unwrap(), output.text())
}

#[test]
fn a_closed_input_still_gives_a_seekable_file_and_a_history_note() {
    let dir = tempfile::tempdir().unwrap();
    let mut job = job(dir.path());
    job.sounds = vec![AudioSource::Microphone {
        id: "mic gone".into(),
        name: "Desk mic".into(),
    }];
    let (report, output) = serve_colour(job.clone(), &[], Duration::from_secs(3));
    let Report::Saved { path, ms, .. } = report else {
        panic!("{report:?}")
    };
    assert_eq!(path, job.folder.join("harbour.mp4"));
    assert!(!job.temporary.exists());
    assert_eq!(std::fs::read_dir(&job.folder).unwrap().count(), 1);
    let found = probe(&path).unwrap();
    assert!(found.ms.abs_diff(ms) <= 100, "{} and {ms}", found.ms);
    assert!((2500..4000).contains(&ms), "{ms}");
    assert!(is_normal(&path), "still fragmented");
    assert!(output.contains(r#""started":{"notice":"No sound from Desk mic"}"#));
    assert!(output.contains(r#""time":{"ms""#));
    let notes = Inbox::new(&job.inbox).waiting();
    assert_eq!(notes.len(), 1);
    assert_eq!((notes[0].1.kind, &notes[0].1.path), (Kind::Video, &path));
}

/// A file without movie fragments.
fn is_normal(path: &Path) -> bool {
    !std::fs::read(path)
        .unwrap()
        .windows(4)
        .any(|w| w == b"moof")
}

/// The same colours at the same times. A thirtieth of a second is no whole number of milliseconds.
fn same(a: &[(u64, [u8; 3])], b: &[(u64, [u8; 3])]) -> bool {
    type Picture = (u64, [u8; 3]);
    let alike = |(a, b): (&Picture, &Picture)| a.0.abs_diff(b.0) <= 1 && a.1 == b.1;
    a.len() <= b.len() && a.iter().zip(b).all(alike)
}

#[test]
fn the_index_changes_nothing_that_windows_reads() {
    spyglass_platform::prepare_recording().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.mp4");
    let time = Time::default();
    let (pictures, _) = Colour::new(128, 96);
    let system = System::new(Rc::new(time.clone()));
    let mut recording = start(&time, pictures, &system, &path, true);
    run(&mut recording, &time, 3000);
    recording.finish().unwrap();
    assert!(!is_normal(&path));
    let cut = dir.path().join("cut.mp4");
    let whole = std::fs::read(&path).unwrap();
    std::fs::write(&cut, &whole[..whole.len() * 2 / 3]).unwrap();
    let before = probe(&path).unwrap();
    let ms = mp4::settle(&path).unwrap();
    let after = probe(&path).unwrap();
    assert!(is_normal(&path));
    assert!(same(&after.pictures, &before.pictures));
    assert_eq!(after.pictures.len(), before.pictures.len());
    assert_eq!(after.sound_frames, before.sound_frames);
    assert_eq!(after.loudest, before.loudest);
    assert!(after.ms.abs_diff(3000) <= 100 && after.ms.abs_diff(ms) <= 1);
    assert!(after.pictures.len() > 6 && close(after.pictures.last().unwrap().1, RED));

    // As after a crash: what was written plays, with its own length.
    let ms = mp4::settle(&cut).unwrap();
    let part = probe(&cut).unwrap();
    assert!(is_normal(&cut) && (500..3000).contains(&ms), "{ms} ms");
    assert!(part.ms.abs_diff(ms) <= 1);
    assert!(part.pictures.len() > 3 && same(&part.pictures, &before.pictures));
}

#[test]
fn a_discarded_recording_leaves_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let job = job(dir.path());
    let then = [Request::Discard];
    let (report, _) = serve_colour(job.clone(), &then, Duration::ZERO);
    assert_eq!(report, Report::Discarded);
    assert_eq!(std::fs::read_dir(&job.folder).unwrap().count(), 0);
    assert!(Inbox::new(&job.inbox).waiting().is_empty());
}
