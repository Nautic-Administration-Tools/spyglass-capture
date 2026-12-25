//! What the resident and `spyglass-recorder` say to each other: one JSON value per line, over the
//! standard input and output of the recorder.
use crate::{
    audio::{AudioSource, FoundSource},
    files, naming, Rect,
};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};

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
}
