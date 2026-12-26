//! An audio recording.
use super::{ask_for, files, notice, Every, Tell, BEAT, LEVELS};
use crate::{
    audio::{AudioRecording, Single},
    sources::Sources,
    Devices,
};
use anyhow::{ensure, Context, Result};
use spyglass_core::{
    audio::AudioSource,
    files::{name_new, write_new},
    inbox::{Inbox, Kind, NewEntry},
    recording::{place_sources, separate_stem, AudioJob, Report, Request},
};
use std::{
    fs,
    path::PathBuf,
    sync::mpsc::{Receiver, RecvTimeoutError},
};

/// The one program among the sources, which names the recording too.
fn only_app(job: &AudioJob) -> &str {
    let mut apps = job.sources.iter().filter_map(|s| match s {
        AudioSource::App { name, .. } => Some(name.as_str()),
        _ => None,
    });
    match (apps.next(), apps.next()) {
        (Some(name), None) => name,
        _ => "",
    }
}

/// One file for each source, beside the temporary file. They move when the name is known.
fn singles(job: &AudioJob, devices: &mut dyn Devices) -> Result<Vec<Single>> {
    (1..=job.sources.len())
        .map(|number| {
            let name = separate_stem(&job.temporary, number);
            let path = write_new(&job.folder, &name, "m4a", &[])
                .context("The file of one source cannot be made")?;
            let file = devices.audio_file(&path)?;
            Ok(Single::new(file, path))
        })
        .collect()
}

pub(crate) fn audio(
    job: &AudioJob,
    requests: &Receiver<Request>,
    tell: &mut Tell,
    devices: &mut dyn Devices,
) -> Result<Report> {
    ensure!(!job.sources.is_empty(), "Choose at least one sound source");
    fs::create_dir_all(&job.folder).context("The folder for recordings cannot be made")?;
    let clock = devices.clock();
    let asked = clock.now();
    let system = devices.sounds()?;
    // Before the files are made, so the first words are not lost: a device keeps a second of them.
    let sounds = Sources::new(system, &job.sources, clock.now());
    let file = devices.audio_file(&job.temporary)?;
    let separate = match job.separate_files {
        true => singles(job, devices)?,
        false => Vec::new(),
    };
    let mut said = sounds.missing();
    let mut recording = AudioRecording::start(clock.clone(), sounds, file, separate).since(asked);
    tell(&Report::Started {
        notice: said.clone(),
    });
    let (mut beat, mut levels) = (Every::new(&clock, BEAT), Every::new(&clock, LEVELS));
    let mut discard = false;
    let trouble = loop {
        // As seldom as the levels are due. The devices keep the sound meanwhile.
        match requests.recv_timeout(levels.left()) {
            Ok(Request::Pause) => {
                if let Err(e) = recording.pause() {
                    break Some(e);
                }
            }
            Ok(Request::Resume) => recording.resume(),
            Ok(Request::Stop) | Err(RecvTimeoutError::Disconnected) => break None,
            Ok(Request::Discard) => {
                discard = true;
                break None;
            }
            Ok(Request::Start(_) | Request::StartAudio(_) | Request::Listen { .. })
            | Ok(Request::Cameras)
            | Ok(Request::Go)
            | Err(RecvTimeoutError::Timeout) => {}
        }
        if let Err(e) = recording.step() {
            break Some(e);
        }
        notice(&mut said, recording.sources().missing(), tell);
        if levels.due() {
            tell(&Report::Levels {
                levels: recording.sources().levels(),
            });
        }
        if beat.due() {
            tell(&Report::Time { ms: recording.ms() });
        }
    };
    if let Some(e) = &trouble {
        eprintln!("The recording stopped: {e:#}");
    }
    let (ended, completed) = recording.finish();
    if discard {
        for path in ended.singles.iter().chain([&job.temporary]) {
            fs::remove_file(path).context("The discarded recording could not be removed")?;
        }
        return Ok(Report::Discarded);
    }
    if fs::metadata(&job.temporary).map_or(0, |m| m.len()) == 0 {
        completed?;
    } else if let Err(e) = completed {
        eprintln!("{e:#}");
    }
    save(job, ended.ms, ended.singles)
}

fn save(job: &AudioJob, ms: u64, singles: Vec<PathBuf>) -> Result<Report> {
    let all = singles.iter().map(PathBuf::as_path);
    files::settle(all.chain([job.temporary.as_path()]));
    let path = name_new(&job.temporary, &job.folder, &job.stem, "m4a")
        .with_context(|| format!("The recording is kept as {}", job.temporary.display()))?;
    let sources = singles
        .into_iter()
        .zip(job.sources.iter().cloned())
        .collect();
    let sources = place_sources(&path, sources);
    let separate = sources.iter().map(|(file, _)| file.clone()).collect();
    let entry = NewEntry {
        path: path.clone(),
        time_ms: job.time_ms,
        kind: Kind::Audio,
        ..NewEntry::default()
    };
    if let Err(e) = Inbox::new(&job.inbox).leave(&entry) {
        eprintln!("The recording could not be added to the history: {e}");
    }
    if let Some(transcript) = &job.transcript {
        let app = only_app(job);
        ask_for(transcript, &path, sources, job.time_ms, app);
    }
    Ok(Report::SavedAudio { path, ms, separate })
}
