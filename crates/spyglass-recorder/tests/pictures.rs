//! How the pictures of a video come to their file: the times of unchanged ones, waiting for `Go`,
//! going another way when one refuses, and the way that stays on the graphics card. Made-up
//! pictures only.
#![cfg(windows)]
mod common;

use anyhow::{bail, Result};
use common::*;
use spyglass_core::{
    audio::AudioSource,
    recording::{line, Job, Report, Request},
    Rect,
};
use spyglass_platform::{
    made_up_film, probe,
    recording::{Clock, Encoder, Film, Pictures, SoundSystem, SOUND_RATE},
    Shape,
};
use spyglass_recorder::{
    film::Plain, fit::Fit, recording::Recording, serve, sources::Sources, Devices,
};
use std::{
    cell::RefCell,
    io::{BufReader, Read, Write},
    path::Path,
    rc::Rc,
    sync::mpsc,
    time::{Duration, Instant},
};

fn close(a: [u8; 3], b: [u8; 3]) -> bool {
    a.iter().zip(b).all(|(a, b)| a.abs_diff(b) < 24)
}

/// Unchanged pictures are written twice a second, and every one has the right time.
#[test]
fn a_still_screen_keeps_its_times_and_stays_in_step_with_the_sound() {
    spyglass_platform::prepare_recording().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.mp4");
    let time = Time::default();
    let (pictures, colour) = Colour::new(128, 96);
    let system = System::new(Rc::new(time.clone()));
    let file = writer(&path, (128, 96), true, true).unwrap();
    let list = [AudioSource::DefaultSpeakers];
    let sounds = Sources::new(Rc::new(system), &list, time.now());
    let film = Box::new(Plain::new(Box::new(pictures), Fit::of(128, 96), file));
    let mut recording = Recording::start(Rc::new(time.clone()), film, sounds, || {}).unwrap();
    let mut run = |ms: i64| {
        for _ in 0..ms / 10 {
            // The clock is made up and the encoder is real, so it gets a moment.
            std::thread::sleep(Duration::from_millis(3));
            time.pass(10);
            recording.step().unwrap();
        }
    };
    run(5000);
    colour.set(BLUE);
    run(3000);
    recording.finish().unwrap();

    let found = probe(&path).unwrap();
    assert!(found.ms.abs_diff(8000) <= 100, "{} ms", found.ms);
    let times: Vec<u64> = found.pictures.iter().map(|p| p.0).collect();
    let longest = times.windows(2).map(|w| w[1] - w[0]).max().unwrap();
    assert!(longest <= 510, "{longest} ms without a picture: {times:?}");
    assert!(times.len() < 50, "{times:?}");
    // Nothing is left out at the end: the last picture begins within half a second of it.
    assert!(*times.last().unwrap() >= 7450, "{times:?}");
    let blue = found.pictures.iter().find(|p| close(p.1, BLUE)).unwrap().0;
    assert!(blue.abs_diff(5000) <= 50, "the change came at {blue} ms");
    let seconds = found.sound_frames as f64 / f64::from(SOUND_RATE);
    assert!((seconds - 8.0).abs() < 0.1, "{seconds} s of sound");
}

/// What the made-up computer does for the pictures.
#[derive(Clone, Copy, Default, PartialEq)]
enum Card {
    /// There is no way on the graphics card.
    #[default]
    None,
    Refuses,
    /// Writes this many pictures and then fails.
    Fails(u32),
}

struct Failing(Plain, u32);

impl Failing {
    fn count(&mut self) -> Result<()> {
        if self.1 == 0 {
            bail!("The graphics card was reset");
        }
        self.1 -= 1;
        Ok(())
    }
}

impl Film for Failing {
    fn size(&self) -> (u32, u32) {
        self.0.size()
    }
    fn take(&mut self) -> Result<bool> {
        self.0.take()
    }
    fn write(&mut self, at: i64, duration: i64) -> Result<bool> {
        self.count()?;
        self.0.write(at, duration)
    }
    fn repeat(&mut self, at: i64, duration: i64) -> Result<bool> {
        self.count()?;
        self.0.repeat(at, duration)
    }
    fn sound(&mut self, samples: &[i16], at: i64) -> Result<()> {
        self.0.sound(samples, at)
    }
    fn finish(self: Box<Self>) -> Result<()> {
        Box::new(self.0).finish()
    }
}

/// `Fake`, with a way on the graphics card as the test wants it, and a note of what was asked.
struct Computer {
    fake: Fake,
    card: Card,
    asked: Rc<RefCell<Vec<String>>>,
}

impl Computer {
    fn new(card: Card) -> Self {
        Self {
            fake: Fake::new(),
            card,
            asked: Rc::default(),
        }
    }
}

impl Devices for Computer {
    fn clock(&mut self) -> Rc<dyn Clock> {
        self.fake.clock()
    }
    fn sounds(&mut self) -> Result<Rc<dyn SoundSystem>> {
        self.fake.sounds()
    }
    fn pictures(&mut self, job: &Job) -> Result<Box<dyn Pictures>> {
        self.fake.pictures(job)
    }
    fn fast_film(&mut self, job: &Job, sound: bool) -> Option<Result<Box<dyn Film>>> {
        self.asked.borrow_mut().push("card".into());
        match self.card {
            Card::None => None,
            Card::Refuses => Some(Err(anyhow::anyhow!("The driver says no"))),
            Card::Fails(after) => Some((|| {
                let file = writer(&job.temporary, (128, 96), sound, true)?;
                let pictures = Box::new(Colour::new(128, 96).0);
                let film = Failing(Plain::new(pictures, Fit::of(128, 96), file), after);
                Ok(Box::new(film) as Box<dyn Film>)
            })()),
        }
    }
    fn video_file(
        &mut self,
        job: &Job,
        size: (u32, u32),
        sound: bool,
        hardware: bool,
    ) -> Result<Box<dyn Encoder>> {
        self.asked
            .borrow_mut()
            .push(format!("memory, hardware {hardware}"));
        self.fake.video_file(job, size, sound, hardware)
    }
    fn audio_file(&mut self, path: &Path) -> Result<Box<dyn Encoder>> {
        self.fake.audio_file(path)
    }
}

fn job(folder: &Path) -> Job {
    Job {
        area: Rect::new(0, 0, 128, 96),
        folder: folder.join("videos"),
        stem: "harbour".into(),
        temporary: folder.join("videos").join("harbour.recording.mp4"),
        inbox: folder.join("inbox"),
        ..Job::default()
    }
}

/// The input of a recorder that the test writes to while it runs.
struct Wire(mpsc::Receiver<String>, Vec<u8>);

impl Read for Wire {
    fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
        if self.1.is_empty() {
            match self.0.recv() {
                Ok(text) => self.1 = text.into_bytes(),
                Err(_) => return Ok(0),
            }
        }
        let n = into.len().min(self.1.len());
        into[..n].copy_from_slice(&self.1[..n]);
        self.1.drain(..n);
        Ok(n)
    }
}

struct Lines(mpsc::Sender<(Instant, Report)>);

impl Write for Lines {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        let report = serde_json::from_slice(bytes).unwrap();
        let _ = self.0.send((Instant::now(), report));
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

type Resident = (mpsc::Sender<String>, mpsc::Receiver<(Instant, Report)>);

/// Runs the recorder on this thread, and `play` as the resident on another.
fn talk(computer: &mut Computer, play: impl FnOnce(Resident) + Send + 'static) -> Report {
    let (say, input) = mpsc::channel();
    let (heard, reports) = mpsc::channel();
    let resident = std::thread::spawn(move || play((say, reports)));
    let input = BufReader::new(Wire(input, Vec::new()));
    let report = serve(input, Lines(heard), computer).unwrap();
    resident.join().unwrap();
    report
}

fn until(reports: &mpsc::Receiver<(Instant, Report)>, wanted: impl Fn(&Report) -> bool) -> Instant {
    loop {
        let (at, report) = reports.recv_timeout(Duration::from_secs(30)).unwrap();
        if wanted(&report) {
            return at;
        }
    }
}

fn started(report: &Report) -> bool {
    matches!(report, Report::Started { .. })
}

/// Records for `length` after the start and stops.
fn record(job: Job, computer: &mut Computer, length: Duration) -> Report {
    talk(computer, move |(say, reports)| {
        say.send(line(&Request::Start(job))).unwrap();
        until(&reports, started);
        std::thread::sleep(length);
        say.send(line(&Request::Stop)).unwrap();
    })
}

fn saved(report: &Report) -> (u64, spyglass_platform::recording::Probe) {
    let Report::Saved { path, ms, .. } = report else {
        panic!("{report:?}")
    };
    spyglass_platform::prepare_recording().unwrap();
    (*ms, probe(path).unwrap())
}

#[test]
fn a_waiting_recorder_begins_with_go_and_keeps_nothing_from_before() {
    for processor_only in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let mut job = job(dir.path());
        job.wait = true;
        job.processor_only = processor_only;
        job.sounds = vec![AudioSource::DefaultSpeakers];
        let report = talk(&mut Computer::new(Card::None), move |(say, reports)| {
            say.send(line(&Request::Start(job))).unwrap();
            until(&reports, |r| *r == Report::Ready);
            // A pause means nothing while waiting.
            say.send(line(&Request::Pause)).unwrap();
            std::thread::sleep(Duration::from_millis(2500));
            assert!(reports.try_recv().is_err(), "it did not hold");
            let go = Instant::now();
            say.send(line(&Request::Go)).unwrap();
            let took = until(&reports, started) - go;
            println!("Go to the first picture {took:?}");
            assert!(took < Duration::from_millis(500), "{took:?}");
            std::thread::sleep(Duration::from_secs(1));
            say.send(line(&Request::Stop)).unwrap();
        });
        let (ms, found) = saved(&report);
        assert!((900..1600).contains(&ms), "{ms}");
        assert!(found.ms.abs_diff(ms) <= 100, "{} and {ms}", found.ms);
        let seconds = found.sound_frames as f64 / f64::from(SOUND_RATE);
        assert!(
            (seconds - ms as f64 / 1000.0).abs() < 0.15,
            "{seconds} s of sound"
        );
    }
}

#[test]
fn go_before_ready_is_remembered() {
    let dir = tempfile::tempdir().unwrap();
    let mut job = job(dir.path());
    job.wait = true;
    let report = talk(&mut Computer::new(Card::None), move |(say, reports)| {
        say.send(line(&Request::Start(job)) + &line(&Request::Go))
            .unwrap();
        until(&reports, started);
        std::thread::sleep(Duration::from_millis(500));
        say.send(line(&Request::Stop)).unwrap();
    });
    saved(&report);
}

#[test]
fn a_recording_that_is_not_wanted_while_waiting_leaves_no_file() {
    // The end of the input is the third way to say so.
    for last in [Some(Request::Stop), Some(Request::Discard), None] {
        let dir = tempfile::tempdir().unwrap();
        let mut job = job(dir.path());
        job.wait = true;
        let folder = job.folder.clone();
        let report = talk(&mut Computer::new(Card::None), move |(say, reports)| {
            say.send(line(&Request::Start(job))).unwrap();
            until(&reports, |r| *r == Report::Ready);
            if let Some(last) = last {
                say.send(line(&last)).unwrap();
                until(&reports, |r| *r == Report::Discarded);
            }
        });
        assert_eq!(report, Report::Discarded);
        assert_eq!(std::fs::read_dir(folder).unwrap().count(), 0);
    }
}

#[test]
fn another_way_takes_over_when_the_graphics_card_refuses_or_fails() {
    for card in [Card::None, Card::Refuses, Card::Fails(0), Card::Fails(4)] {
        let dir = tempfile::tempdir().unwrap();
        let mut computer = Computer::new(card);
        let report = record(job(dir.path()), &mut computer, Duration::from_secs(2));
        let (ms, found) = saved(&report);
        assert!(found.ms.abs_diff(ms) <= 100, "{} and {ms}", found.ms);
        assert!(found.pictures.len() > 8 && close(found.pictures[8].1, RED));
        assert_eq!(*computer.asked.borrow(), ["card", "memory, hardware true"]);
    }
}

#[test]
fn with_the_graphics_card_turned_off_it_is_never_asked() {
    let dir = tempfile::tempdir().unwrap();
    let mut job = job(dir.path());
    job.processor_only = true;
    let mut computer = Computer::new(Card::Fails(100));
    let report = record(job, &mut computer, Duration::from_secs(1));
    saved(&report);
    assert_eq!(*computer.asked.borrow(), ["memory, hardware false"]);
}

/// The whole way on the graphics card, where there is one that can.
#[test]
fn textures_become_a_video_without_leaving_the_graphics_card() {
    spyglass_platform::prepare_recording().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.mp4");
    // Odd sizes lose a row and a column.
    let shape = Shape {
        path: &path,
        size: (640, 360),
        shown: (640, 360),
        rate: 30.into(),
        sound: false,
    };
    let mut film = match made_up_film((641, 361), true, shape) {
        Ok(film) => film,
        Err(e) => {
            println!("not tested, no way on this graphics card: {e:#}");
            return;
        }
    };
    let second = spyglass_platform::recording::SECOND;
    let frame = second / 30;
    for n in 0..45 {
        std::thread::sleep(Duration::from_millis(33));
        film.take().unwrap();
        assert!(film.write(n * frame, frame).unwrap());
    }
    // Then it stands still.
    assert!(film.repeat(45 * frame, 15 * frame).unwrap());
    Box::new(film).finish().unwrap();
    let found = probe(&path).unwrap();
    assert_eq!((found.width, found.height), (640, 360));
    assert_eq!(found.pictures.len(), 46);
    assert!(found.ms.abs_diff(2000) <= 50, "{} ms", found.ms);
}

/// A crash while nothing moves must not cost more than a moment, also of the sound.
#[test]
fn a_still_recording_that_was_never_completed_keeps_almost_all() {
    spyglass_platform::prepare_recording().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.mp4");
    let time = Time::default();
    let (pictures, _) = Colour::new(320, 240);
    let system = System::new(Rc::new(time.clone()));
    let file = writer(&path, (320, 240), true, true).unwrap();
    let list = [AudioSource::DefaultSpeakers];
    let sounds = Sources::new(Rc::new(system), &list, time.now());
    let film = Box::new(Plain::new(Box::new(pictures), Fit::of(320, 240), file));
    let mut recording = Recording::start(Rc::new(time.clone()), film, sounds, || {}).unwrap();
    for _ in 0..1500 {
        std::thread::sleep(Duration::from_millis(3));
        time.pass(10);
        recording.step().unwrap();
    }
    // Encoding runs on threads of Windows.
    std::thread::sleep(Duration::from_millis(1500));
    let copy = dir.path().join("b.mp4");
    std::fs::copy(&path, &copy).unwrap();
    recording.finish().unwrap();
    let found = probe(&copy).unwrap();
    let last = found.pictures.last().unwrap().0;
    let sound = found.sound_frames as f64 / f64::from(SOUND_RATE);
    println!("unfinished after 15 s: pictures up to {last} ms, {sound:.1} s of sound");
    assert!(last >= 11_000 && sound >= 11.0, "{last} ms, {sound} s");
}
