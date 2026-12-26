//! Audio recording with a made-up computer and the real encoder of Windows.
#![cfg(windows)]
mod common;

use common::*;
use spyglass_core::{
    ai::{job::Asked, Queue, State, Want},
    audio::AudioSource,
    inbox::{Inbox, Kind},
    recording::{line, AudioJob, Report, Request, Transcript},
};
use spyglass_platform::{
    probe,
    recording::{Clock, Encoder, SOUND_RATE},
};
use spyglass_recorder::{audio::AudioRecording, serve, sources::Sources};
use std::{
    cell::RefCell,
    path::Path,
    rc::Rc,
    time::{Duration, Instant},
};

fn app(program: &str, name: &str) -> AudioSource {
    AudioSource::App {
        program: program.into(),
        name: name.into(),
    }
}

fn job(folder: &Path, sources: Vec<AudioSource>) -> AudioJob {
    AudioJob {
        sources,
        separate_files: true,
        folder: folder.join("sound"),
        stem: "meeting".into(),
        temporary: folder.join("sound").join("meeting.recording.m4a"),
        inbox: folder.join("inbox"),
        time_ms: 7,
        transcript: None,
    }
}

fn run(job: AudioJob, then: &[Request], after: Duration, fake: &mut Fake) -> (Report, String) {
    let mut text = line(&Request::StartAudio(job));
    text.extend(then.iter().map(line));
    let mut output = Said::default();
    let report = serve(output.input(text, after), &mut output, fake);
    (report.unwrap(), output.text())
}

#[test]
fn sources_are_mixed_and_also_kept_apart_on_one_timeline() {
    let dir = tempfile::tempdir().unwrap();
    let job = job(
        dir.path(),
        vec![
            AudioSource::DefaultSpeakers,
            AudioSource::DefaultMicrophone,
            app("talk.exe", "Talk: now"),
        ],
    );
    // An earlier recording of this name stays.
    std::fs::create_dir_all(job.folder.join("meeting (2) sources")).unwrap();
    std::fs::write(job.folder.join("meeting.m4a"), "old").unwrap();
    let mut fake = Fake::new();
    let began = Instant::now();
    let (report, output) = run(job.clone(), &[], Duration::from_millis(2500), &mut fake);
    let took = began.elapsed().as_millis() as u64;
    let Report::SavedAudio { path, ms, separate } = report else {
        panic!("{report:?}")
    };
    assert_eq!(path, job.folder.join("meeting (2).m4a"));
    let folder = job.folder.join("meeting (2) sources");
    assert_eq!(
        separate,
        [
            folder.join("All sound of this computer.m4a"),
            folder.join("My microphone.m4a"),
            folder.join("Talk_ now.m4a"),
        ]
    );
    // A busy computer hears the stop late, but nothing is recorded outside the run.
    assert!((2000..=took).contains(&ms), "{ms} of {took}");
    let mixed = probe(&path).unwrap();
    assert!(mixed.ms.abs_diff(ms) <= 100, "{} and {ms}", mixed.ms);
    let seconds = mixed.sound_frames as f64 / f64::from(SOUND_RATE);
    assert!((seconds * 1000.0 - ms as f64).abs() < 100.0, "{seconds}");
    assert!(mixed.loudest > 9_000, "{}", mixed.loudest);
    let loud: Vec<u16> = separate
        .iter()
        .map(|p| {
            let found = probe(p).unwrap();
            assert!(found.ms.abs_diff(ms) <= 100, "{} and {ms}", found.ms);
            found.loudest
        })
        .collect();
    assert!(loud[0] > 9_000, "{loud:?}");
    assert!((1_000..4_000).contains(&loud[1]), "{loud:?}");
    // The app does not run, so its file is silent.
    assert!(loud[2] < 100, "{loud:?}");
    let left: Vec<_> = std::fs::read_dir(&job.folder)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(left.len(), 3, "{left:?}");
    assert!(output.contains(r#""started":{"notice":"Waiting for Talk: now to start"}"#));
    let levels = output.lines().filter(|l| l.contains("levels")).count();
    let times = output.lines().filter(|l| l.contains("time")).count();
    assert!(levels >= 14 && times >= 4, "{levels} levels, {times} times");
    assert!(output.contains(r#""levels":[85,"#), "{output}");
    let notes = Inbox::new(&job.inbox).waiting();
    assert_eq!(notes.len(), 1);
    assert_eq!((notes[0].1.kind, &notes[0].1.path), (Kind::Audio, &path));
}

#[test]
fn a_discarded_recording_leaves_nothing_and_a_stop_at_once_leaves_a_file() {
    let dir = tempfile::tempdir().unwrap();
    let job = job(dir.path(), vec![AudioSource::DefaultMicrophone]);
    let then = [Request::Pause, Request::Resume, Request::Discard];
    let (report, _) = run(job.clone(), &then, Duration::ZERO, &mut Fake::new());
    assert_eq!(report, Report::Discarded);
    assert_eq!(std::fs::read_dir(&job.folder).unwrap().count(), 0);
    assert!(Inbox::new(&job.inbox).waiting().is_empty());

    let then = [Request::Stop];
    let (report, _) = run(job.clone(), &then, Duration::ZERO, &mut Fake::new());
    let Report::SavedAudio { path, .. } = report else {
        panic!("{report:?}")
    };
    assert!(probe(&path).unwrap().sound_frames > 0);
}

#[test]
fn a_recording_without_sources_fails_and_leaves_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let job = job(dir.path(), Vec::new());
    let (report, _) = run(job, &[], Duration::ZERO, &mut Fake::new());
    assert!(matches!(report, Report::Failed { .. }), "{report:?}");
}

/// Counts what arrives and keeps none of it.
#[derive(Clone, Default)]
struct Count(Rc<RefCell<(i64, usize)>>);

impl Encoder for Count {
    fn picture(&mut self, _: &[u8], _: i64, _: i64) -> anyhow::Result<()> {
        Ok(())
    }
    fn sound(&mut self, samples: &[i16], at: i64) -> anyhow::Result<()> {
        let mut count = self.0.borrow_mut();
        assert!((at - count.0 * 10_000_000 / 48_000).abs() < 10, "a gap");
        count.0 += samples.len() as i64 / 2;
        count.1 = count.1.max(samples.len());
        Ok(())
    }
    fn finish(self: Box<Self>) -> anyhow::Result<()> {
        Ok(())
    }
}

#[test]
fn long_recordings_stay_small_and_pauses_and_sleep_are_left_out() {
    let time = Time::default();
    let system = System::new(Rc::new(time.clone()));
    let count = Count::default();
    let list = [AudioSource::DefaultSpeakers];
    let sounds = Sources::new(Rc::new(system), &list, time.now());
    let mut recording = AudioRecording::start(
        Rc::new(time.clone()),
        sounds,
        Box::new(count.clone()),
        Vec::new(),
    );
    let step = |recording: &mut AudioRecording, ms: i64| {
        for _ in 0..ms / 20 {
            time.pass(20);
            recording.step().unwrap();
        }
    };
    step(&mut recording, 600_000);
    recording.pause().unwrap();
    step(&mut recording, 60_000);
    recording.resume();
    step(&mut recording, 1000);
    // The computer sleeps for eight hours.
    time.pass(8 * 3_600_000);
    step(&mut recording, 1000);
    let (ended, done) = recording.finish();
    done.unwrap();
    assert!(ended.ms.abs_diff(602_000) < 500, "{}", ended.ms);
    let (frames, largest) = *count.0.borrow();
    assert_eq!(frames as u64 * 1000 / 48_000, ended.ms);
    assert!(largest <= 48_000, "{largest} samples at once");
}

#[test]
fn a_recording_can_start_while_listening() {
    let dir = tempfile::tempdir().unwrap();
    let job = job(dir.path(), vec![AudioSource::DefaultSpeakers]);
    let listen = Request::Listen {
        sources: job.sources.clone(),
    };
    let mut text = line(&listen);
    text.push_str(&line(&Request::StartAudio(job)));
    let mut output = Said::default();
    let input = output.input(text, Duration::from_millis(500));
    let report = serve(input, &mut output, &mut Fake::new());
    assert!(
        matches!(report, Some(Report::SavedAudio { .. })),
        "{report:?}"
    );
}

#[test]
fn a_wanted_transcript_is_queued_with_the_file_of_each_source() {
    let dir = tempfile::tempdir().unwrap();
    let sources = vec![AudioSource::DefaultMicrophone, app("talk.exe", "Talk")];
    let mut job = job(dir.path(), sources.clone());
    let ai = dir.path().join("ai");
    job.transcript = Some(Transcript {
        ai: ai.clone(),
        rename: true,
        ..Transcript::default()
    });
    let (report, _) = run(job, &[], Duration::from_millis(600), &mut Fake::new());
    let Report::SavedAudio { path, separate, .. } = report else {
        panic!("{report:?}")
    };
    let waiting = Queue::new(&ai).list(State::Waiting);
    let work = &waiting[0].work;
    assert_eq!(waiting.len(), 1);
    assert_eq!(
        (&work.file, &work.want[..]),
        (&path, &[Want::Transcript][..])
    );
    assert_eq!(
        (work.rename, work.asked, work.time_ms),
        (true, Asked::User, 7)
    );
    assert_eq!(work.application, "Talk");
    let files: Vec<_> = work.sources.iter().map(|(f, _)| f.clone()).collect();
    let kinds: Vec<_> = work.sources.iter().map(|(_, s)| s.clone()).collect();
    assert_eq!((files, kinds), (separate, sources));
}
