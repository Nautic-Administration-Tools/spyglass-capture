//! The choices of the window before a video: webcams and the frame rate. No camera is opened.
#![cfg(windows)]
mod common;

use anyhow::Result;
use common::*;
use spyglass_core::{
    recording::{line, Job, Report, Request},
    video::{Camera, VideoOptions, Webcam},
};
use spyglass_platform::{
    probe,
    recording::{Clock, Encoder, Pictures, SoundSystem},
};
use spyglass_recorder::{
    film::Plain, fit::Fit, recording::Recording, serve, sources::Sources, Devices,
};
use std::{path::Path, rc::Rc, time::Duration};

/// The made-up computer with a webcam that does not work.
struct WithWebcam {
    fake: Fake,
    opened: Vec<Webcam>,
}

impl WithWebcam {
    fn new() -> Self {
        Self {
            fake: Fake::new(),
            opened: Vec::new(),
        }
    }
}

impl Devices for WithWebcam {
    fn clock(&mut self) -> Rc<dyn Clock> {
        self.fake.clock()
    }
    fn sounds(&mut self) -> Result<Rc<dyn SoundSystem>> {
        self.fake.sounds()
    }
    fn cameras(&mut self) -> Result<Vec<Camera>> {
        Ok(vec![Camera {
            id: "one".into(),
            name: "Test webcam".into(),
        }])
    }
    fn open_webcam(&mut self, webcam: &Webcam) {
        self.opened.push(webcam.clone());
    }
    fn webcam_trouble(&self) -> Option<String> {
        (!self.opened.is_empty()).then(|| "No webcam was found".into())
    }
    fn pictures(&mut self, job: &Job) -> Result<Box<dyn Pictures>> {
        self.fake.pictures(job)
    }
    fn video_file(
        &mut self,
        job: &Job,
        size: (u32, u32),
        sound: bool,
        hardware: bool,
    ) -> Result<Box<dyn Encoder>> {
        self.fake.video_file(job, size, sound, hardware)
    }
    fn audio_file(&mut self, path: &Path) -> Result<Box<dyn Encoder>> {
        self.fake.audio_file(path)
    }
}

#[test]
fn the_webcams_are_listed_once_and_none_is_opened() {
    let mut said = Said::default();
    let input = std::io::Cursor::new(line(&Request::Cameras).into_bytes());
    let mut computer = WithWebcam::new();
    let report = serve(input, &mut said, &mut computer).unwrap();
    assert!(matches!(&report, Report::Cameras { found } if found[0].name == "Test webcam"));
    assert_eq!(said.text(), line(&report));
    assert!(computer.opened.is_empty());
}

/// A webcam is asked for only when the user turned it on, and the video goes on without it.
#[test]
fn a_webcam_that_does_not_work_is_told_and_the_video_is_saved() {
    for on in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let webcam = Webcam {
            on,
            ..Webcam::default()
        };
        let job = Job {
            folder: dir.path().to_owned(),
            stem: "quay".into(),
            temporary: dir.path().join("quay.recording-1.mp4"),
            inbox: dir.path().join("inbox"),
            options: VideoOptions {
                webcam,
                ..VideoOptions::default()
            },
            ..Job::default()
        };
        let mut said = Said::default();
        let input = said.input(line(&Request::Start(job)), Duration::from_millis(600));
        let mut computer = WithWebcam::new();
        let report = serve(input, &mut said, &mut computer);
        assert!(matches!(report, Some(Report::Saved { .. })), "{report:?}");
        assert_eq!(computer.opened.len(), usize::from(on));
        let text = said.text();
        assert_eq!(text.contains("No webcam was found"), on, "{text}");
    }
}

#[test]
fn a_video_has_as_many_pictures_a_second_as_was_asked() {
    spyglass_platform::prepare_recording().unwrap();
    let dir = tempfile::tempdir().unwrap();
    for fps in [15, 60] {
        let path = dir.path().join(format!("{fps}.mp4"));
        let time = Time::default();
        let (pictures, colour) = Colour::new(128, 96);
        let system = Rc::new(System::new(Rc::new(time.clone())));
        let file = writer(&path, (128, 96), false, false).unwrap();
        let film = Box::new(Plain::new(Box::new(pictures), Fit::of(128, 96), file));
        let sounds = Sources::new(system, &[], time.now());
        let clock = Rc::new(time.clone());
        let mut recording = Recording::start_at(fps, clock, film, sounds, || {}).unwrap();
        for turn in 0..1000 {
            // The clock is made up and the encoder is real, so it gets a moment.
            std::thread::sleep(Duration::from_millis(2));
            time.pass(2);
            // Another one each time, so that no picture is left out as unchanged.
            colour.set([(turn % 250) as u8, 90, 160]);
            recording.step().unwrap();
        }
        recording.finish().unwrap();
        let found = probe(&path).unwrap();
        let count = found.pictures.len() as u32;
        assert!(count.abs_diff(fps * 2) <= fps / 7, "{count} at {fps}");
        assert!(found.ms.abs_diff(2000) <= 100, "{} ms", found.ms);
    }
}
