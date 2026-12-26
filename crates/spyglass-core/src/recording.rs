//! What the resident and `spyglass-recorder` say to each other: one JSON value per line, over the
//! standard input and output of the recorder.
use crate::{
    ai::{self, AiSettings, SpeechModel},
    audio::{AudioSource, FoundSource},
    files, naming,
    video::{Camera, VideoOptions},
    Rect,
};
use serde::{Deserialize, Serialize};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

/// A transcript is wanted after the recording. It travels in the job, so it is written also when
/// the resident is gone by then.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Transcript {
    /// `Paths::ai`.
    pub ai: PathBuf,
    pub model: SpeechModel,
    /// Empty: the model finds it.
    pub language: String,
    /// The recording gets a name from what was said.
    pub rename: bool,
}

impl Transcript {
    /// As the settings say. `ai` is `Paths::ai`.
    pub fn from_settings(ai: PathBuf, settings: &AiSettings) -> Self {
        let model = settings.speech_model;
        Self {
            ai,
            model,
            language: match model.takes_language() {
                true => settings.language.clone(),
                false => String::new(),
            },
            rename: settings.name_recordings,
        }
    }

    /// Writes the job. Start the worker after this.
    pub fn queue(
        &self,
        file: &Path,
        sources: Vec<(PathBuf, AudioSource)>,
        time_ms: i64,
        application: &str,
    ) -> io::Result<String> {
        ai::Queue::new(&self.ai).add(ai::Work {
            file: file.to_owned(),
            want: vec![ai::Want::Transcript],
            asked: ai::Asked::User,
            speech_model: Some(self.model),
            language: (!self.language.is_empty()).then(|| self.language.clone()),
            rename: self.rename,
            by_itself: true,
            sources,
            application: application.to_owned(),
            time_ms,
            ..ai::Work::default()
        })
    }
}

/// Everything the recorder needs, so it can finish alone when the resident is gone.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Job {
    /// Physical pixels of the virtual desktop, on one monitor.
    pub area: Rect,
    /// The folder of the finished file, and its name without number and extension.
    pub folder: PathBuf,
    pub stem: String,
    /// Written while recording, in `folder`. The resident chooses it, so it can keep what is
    /// there when the recorder stops unexpectedly.
    pub temporary: PathBuf,
    /// Where the note for the history goes.
    pub inbox: PathBuf,
    /// Milliseconds since 1970, UTC.
    pub time_ms: i64,
    pub app: String,
    pub window_title: String,
    /// Mixed into the video.
    pub sounds: Vec<AudioSource>,
    /// Open and warm up everything, report `Ready`, and record only from `Go` on. The resident asks
    /// this during the countdown, so the recording starts at once.
    #[serde(default)]
    pub wait: bool,
    /// The user turned the graphics card off for videos: convert and encode with the processor.
    #[serde(default)]
    pub processor_only: bool,
    #[serde(default)]
    pub options: VideoOptions,
    #[serde(default)]
    pub transcript: Option<Transcript>,
}

/// An audio recording. The finished files are `.m4a`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioJob {
    pub sources: Vec<AudioSource>,
    /// Also one file for each source, in the folder `<name of the recording> sources` beside it.
    pub separate_files: bool,
    /// As in `Job`.
    pub folder: PathBuf,
    pub stem: String,
    pub temporary: PathBuf,
    pub inbox: PathBuf,
    pub time_ms: i64,
    #[serde(default)]
    pub transcript: Option<Transcript>,
}

/// To the recorder. `Start`, `StartAudio` or `Listen` comes first. The end of the input means
/// `Stop`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Request {
    Start(Job),
    StartAudio(AudioJob),
    /// Records nothing: reports `Sources` at once and after each change, and `Levels` of these
    /// sources. Send it again for other sources. For the window where the user chooses.
    Listen {
        sources: Vec<AudioSource>,
    },
    /// Answered with one `Report::Cameras`, and then the recorder ends. Opens no camera.
    Cameras,
    /// Ends the waiting of `Job::wait`.
    Go,
    Pause,
    Resume,
    Stop,
    Discard,
}

/// From the recorder.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Report {
    /// Everything is open and waits for `Go`.
    Ready,
    /// The first picture is in the file. `notice` says what is missing, such as sound.
    Started {
        notice: Option<String>,
    },
    /// Recorded length so far. Also the sign of life, so it comes while paused too.
    Time {
        ms: u64,
    },
    Saved {
        path: PathBuf,
        width: u32,
        height: u32,
        ms: u64,
    },
    /// The finished audio, and the files of the separate sources.
    SavedAudio {
        path: PathBuf,
        ms: u64,
        separate: Vec<PathBuf>,
    },
    /// What can be chosen now, answered to `Listen`.
    Sources {
        found: Vec<FoundSource>,
    },
    /// The answer to `Request::Cameras`.
    Cameras {
        found: Vec<Camera>,
    },
    /// Loudest sample since the last report for each source of the request, 0 to 100. Several times
    /// a second, for `Listen` and `StartAudio`.
    Levels {
        levels: Vec<u8>,
    },
    /// Something is missing now, or `None` when all is well again. The recording goes on.
    Notice {
        text: Option<String>,
    },
    Discarded,
    /// One sentence without its full stop.
    Failed {
        message: String,
    },
}

pub fn line(value: &impl Serialize) -> String {
    let mut text = serde_json::to_string(value).unwrap_or_default();
    text.push('\n');
    text
}

/// "0:07", "12:30", "1:02:03".
pub fn length_text(ms: u64) -> String {
    let s = ms / 1000;
    let (h, m, s) = (s / 3600, s / 60 % 60, s % 60);
    match h {
        0 => format!("{m}:{s:02}"),
        _ => format!("{h}:{m:02}:{s:02}"),
    }
}

/// Where the recorder writes source `number`, counted from 1, until the recording has its name.
pub fn separate_stem(temporary: &Path, number: usize) -> String {
    let stem = temporary.file_stem().unwrap_or_default().to_string_lossy();
    format!("{stem}.source {number}")
}

/// As `place_separate`, but keeps which source each file has, for who said what.
pub fn place_sources(
    recording: &Path,
    singles: Vec<(PathBuf, AudioSource)>,
) -> Vec<(PathBuf, AudioSource)> {
    let place = |(file, source): (PathBuf, AudioSource)| {
        let single = [(file, source.label().to_owned())];
        let placed = place_separate(recording, &single).pop()?;
        Some((placed, source))
    };
    singles.into_iter().filter_map(place).collect()
}

/// The files of the single sources beside a finished recording. Only their names tell which source
/// they were, which is enough for who said what.
pub fn sources_beside(recording: &Path) -> Vec<(PathBuf, AudioSource)> {
    let stem = recording.file_stem().unwrap_or_default().to_string_lossy();
    let folder = recording.with_file_name(format!("{stem} sources"));
    let known = [AudioSource::DefaultMicrophone, AudioSource::DefaultSpeakers];
    let of = |file: PathBuf| {
        let name = file.file_stem()?.to_string_lossy().into_owned();
        let sound = file
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("m4a"));
        let source = known.iter().find(|s| s.label() == name).cloned();
        sound.then(|| {
            let program = name.clone();
            (file, source.unwrap_or(AudioSource::App { program, name }))
        })
    };
    let files = fs::read_dir(folder).into_iter().flatten().flatten();
    let mut found: Vec<_> = files.filter_map(|f| of(f.path())).collect();
    found.sort_by(|a, b| a.0.cmp(&b.0));
    found
}

/// Moves each separate file, with the label of its source, to the folder `<recording> sources`. One
/// that cannot move stays where it is.
pub fn place_separate(recording: &Path, singles: &[(PathBuf, String)]) -> Vec<PathBuf> {
    let useful = |from: &Path| fs::metadata(from).is_ok_and(|m| m.len() > 0);
    let stem = recording.file_stem().unwrap_or_default().to_string_lossy();
    let folder = recording.with_file_name(format!("{stem} sources"));
    let place = |(from, label): &(PathBuf, String)| {
        let name = naming::safe_name(label);
        fs::create_dir_all(&folder)
            .and_then(|()| files::name_new(from, &folder, &name, "m4a"))
            .unwrap_or_else(|_| from.clone())
    };
    singles.iter().filter(|s| useful(&s.0)).map(place).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_are_one_value_each_and_lengths_read_like_a_clock() {
        for request in [Request::Start(Job::default()), Request::Stop] {
            let text = line(&request);
            assert_eq!(text.matches('\n').count(), 1);
            assert_eq!(serde_json::from_str::<Request>(&text).unwrap(), request);
        }
        assert_eq!(length_text(7_900), "0:07");
        assert_eq!(length_text(750_000), "12:30");
        assert_eq!(length_text(3_723_000), "1:02:03");
    }

    #[test]
    fn a_transcript_that_starts_by_itself_goes_online_only_when_that_is_allowed() {
        let mut settings = AiSettings::default();
        settings.online.service = Some(ai::OnlineService::ChatGpt);
        settings.online.first = true;
        let place = tempfile::tempdir().unwrap();
        let transcript = Transcript::from_settings(place.path().into(), &settings);
        let id = transcript
            .queue(Path::new("a.m4a"), Vec::new(), 0, "")
            .unwrap();
        let work = ai::Queue::new(place.path()).find(&id).unwrap().1.work;
        let service = |settings: &AiSettings| settings.online_for(work.by_hand(), work.online);
        assert_eq!(service(&settings), None);
        settings.online.automatic = true;
        assert!(service(&settings).is_some());
        // Turned off again while the job waits, also when the job itself says online.
        settings.online.automatic = false;
        assert_eq!(service(&settings), None);
        assert_eq!(settings.online_for(false, Some(true)), None);
    }

    #[test]
    fn the_sources_of_a_finished_recording_are_found_by_their_names() {
        let place = tempfile::tempdir().unwrap();
        let recording = place.path().join("call.m4a");
        assert!(sources_beside(&recording).is_empty());
        let folder = place.path().join("call sources");
        fs::create_dir(&folder).unwrap();
        for name in ["My microphone.m4a", "Teams.m4a", "notes.txt"] {
            fs::write(folder.join(name), "x").unwrap();
        }
        let found = sources_beside(&recording);
        let labels: Vec<_> = found.iter().map(|(_, s)| s.label()).collect();
        assert_eq!(labels, ["My microphone", "Teams"]);
        assert_eq!(found[0].1, AudioSource::DefaultMicrophone);
    }
}
