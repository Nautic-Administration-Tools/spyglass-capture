//! User settings: one JSON file, written safely and never reset without the user.
mod catalogue;
pub use catalogue::{catalogue, search, Page, SettingInfo};

use crate::ai::AiSettings;
use crate::audio::{AudioSettings, AudioSource};
use crate::keyboard::Keyboard;
use crate::{files, naming, registry::Problem, video::VideoOptions};
use serde::{Deserialize, Serialize};
use std::{
    ffi::OsString,
    fmt,
    fs::{self, File, TryLockError},
    io::ErrorKind,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

/// Raise this only when an older program would misread the file. New settings with a default do
/// not need it.
pub const VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ImageFormat {
    #[default]
    Png,
    Jpeg,
    WebP,
}

impl ImageFormat {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpg",
            Self::WebP => "webp",
        }
    }
    pub fn media_type(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
            Self::WebP => "image/webp",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Theme {
    #[default]
    Light,
    Dark,
    System,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum CaptureMode {
    Region,
    Window,
    Screen,
    AllScreens,
    LastRegion,
    Delayed,
    Text,
    /// The last ones start or stop recordings.
    Video,
    /// Opens the window where the sources are chosen.
    Audio,
    /// Starts at once with the sources of last time, and stops.
    AudioNow,
    StopRecording,
}

impl CaptureMode {
    pub const ALL: [Self; 11] = [
        Self::Region,
        Self::Window,
        Self::Screen,
        Self::AllScreens,
        Self::LastRegion,
        Self::Delayed,
        Self::Text,
        Self::Video,
        Self::Audio,
        Self::AudioNow,
        Self::StopRecording,
    ];
}

/// Key names as the platform crate reads them, such as `Ctrl+Shift+4`. `None` means no key.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CaptureKeys {
    pub region: Option<String>,
    pub window: Option<String>,
    pub screen: Option<String>,
    pub all_screens: Option<String>,
    pub last_region: Option<String>,
    pub delayed: Option<String>,
    pub text: Option<String>,
    pub video: Option<String>,
    pub audio: Option<String>,
    pub audio_now: Option<String>,
    pub stop_recording: Option<String>,
}

impl Default for CaptureKeys {
    fn default() -> Self {
        Keyboard::HERE.capture_keys()
    }
}

impl CaptureKeys {
    pub fn get(&self, mode: CaptureMode) -> Option<&str> {
        match mode {
            CaptureMode::Region => &self.region,
            CaptureMode::Window => &self.window,
            CaptureMode::Screen => &self.screen,
            CaptureMode::AllScreens => &self.all_screens,
            CaptureMode::LastRegion => &self.last_region,
            CaptureMode::Delayed => &self.delayed,
            CaptureMode::Text => &self.text,
            CaptureMode::Video => &self.video,
            CaptureMode::Audio => &self.audio,
            CaptureMode::AudioNow => &self.audio_now,
            CaptureMode::StopRecording => &self.stop_recording,
        }
        .as_deref()
        .filter(|key| !key.trim().is_empty())
    }

    /// Pairs of modes that share a key. The order of Ctrl, Alt and Shift does not matter.
    pub fn conflicts(&self) -> Vec<(CaptureMode, CaptureMode)> {
        let keys: Vec<_> = CaptureMode::ALL
            .into_iter()
            .filter_map(|mode| Some((mode, same_order(self.get(mode)?))))
            .collect();
        let mut found = Vec::new();
        for (i, (mode, key)) in keys.iter().enumerate() {
            found.extend(
                keys[i + 1..]
                    .iter()
                    .filter(|(_, k)| k == key)
                    .map(|(m, _)| (*mode, *m)),
            );
        }
        found
    }
}

fn same_order(key: &str) -> Vec<String> {
    let mut parts: Vec<_> = key.split('+').map(|p| p.trim().to_lowercase()).collect();
    parts.sort();
    parts
}

/// Runs a program of the user's choice with the capture. No command shell is involved.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RunProgram {
    pub name: String,
    pub program: PathBuf,
    /// `{file}` stands for the capture. Without it, the capture is added as the last argument.
    pub arguments: Vec<String>,
    /// Off: only when chosen from the menu.
    pub after_every_capture: bool,
}

impl RunProgram {
    pub fn arguments_for(&self, file: &Path) -> Vec<OsString> {
        let mut used = false;
        let mut all: Vec<OsString> = Vec::new();
        for argument in &self.arguments {
            let mut out = OsString::new();
            for (i, piece) in argument.split("{file}").enumerate() {
                if i > 0 {
                    out.push(file);
                    used = true;
                }
                out.push(piece);
            }
            all.push(out);
        }
        if !used {
            all.push(file.into());
        }
        all
    }
}

/// Shown only with the Advanced switch. They always apply, whatever the switch says.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Advanced {
    /// See `naming::TOKENS`.
    pub file_name: String,
    /// Folder inside the capture folder. Empty for none.
    pub subfolder: String,
    /// 1 to 100.
    pub jpeg_quality: u8,
    /// Wait before a delayed capture, 1 to 60.
    pub delay_seconds: u8,
    /// How long the panel stays, 1 to 60.
    pub panel_seconds: u8,
    /// Reads the text in captures on this computer, so the history can be searched by it.
    pub searchable_text: bool,
    pub programs: Vec<RunProgram>,
}

impl Default for Advanced {
    fn default() -> Self {
        Self {
            file_name: naming::DEFAULT_PATTERN.into(),
            subfolder: naming::DEFAULT_SUBFOLDER.into(),
            jpeg_quality: 90,
            delay_seconds: 3,
            panel_seconds: 8,
            searchable_text: false,
            programs: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub version: u32,
    /// `None` is Pictures/Spyglass. See `Paths::captures`.
    pub capture_folder: Option<PathBuf>,
    pub image_format: ImageFormat,
    pub copy_after_capture: bool,
    pub show_panel: bool,
    pub include_cursor: bool,
    pub start_with_system: bool,
    /// Sound in videos. No microphone unless the user asks: privacy.
    pub video_sounds: Vec<AudioSource>,
    /// Converts and encodes videos on the graphics card. Off for a card or driver that gives trouble.
    pub video_on_graphics_card: bool,
    /// As chosen last in the window before a video.
    pub video: VideoOptions,
    /// Countdown before a video, 0 to 10 seconds.
    pub video_countdown: u8,
    /// Shows the window with these choices before a video. Without it the last ones count.
    pub video_ask_first: bool,
    /// Reading, describing and transcribing on this computer.
    pub ai: AiSettings,
    pub audio: AudioSettings,
    pub theme: Theme,
    /// Id in the registry. `None`: nothing is shared until the user picks one.
    pub default_destination: Option<String>,
    pub keys: CaptureKeys,
    pub advanced: Advanced,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            version: VERSION,
            capture_folder: None,
            image_format: ImageFormat::default(),
            copy_after_capture: true,
            show_panel: true,
            include_cursor: false,
            start_with_system: false,
            video_sounds: vec![AudioSource::DefaultSpeakers],
            video_on_graphics_card: true,
            video: VideoOptions::default(),
            video_countdown: 3,
            video_ask_first: true,
            ai: AiSettings::default(),
            audio: AudioSettings::default(),
            theme: Theme::default(),
            default_destination: None,
            keys: CaptureKeys::default(),
            advanced: Advanced::default(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SettingsError {
    /// The file exists but cannot be used. It was not changed.
    Unreadable {
        path: PathBuf,
        detail: String,
    },
    /// Written by a newer Spyglass. It was not changed.
    Newer {
        path: PathBuf,
        version: u64,
    },
    CannotSave {
        path: PathBuf,
        detail: String,
    },
}

impl fmt::Display for SettingsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unreadable { path, .. } => write!(
                f,
                "The settings file {} cannot be read. It was left unchanged. Repair it, or start with new settings and keep it as a backup.",
                path.display()
            ),
            Self::Newer { path, .. } => write!(
                f,
                "The settings file {} was made by a newer version of Spyglass. It was left unchanged. Update Spyglass to use it.",
                path.display()
            ),
            Self::CannotSave { path, .. } => write!(
                f,
                "The settings could not be saved to {}. The earlier settings are still there.",
                path.display()
            ),
        }
    }
}
impl std::error::Error for SettingsError {}

impl From<SettingsError> for Problem {
    fn from(error: SettingsError) -> Self {
        let detail = match &error {
            SettingsError::Unreadable { detail, .. } | SettingsError::CannotSave { detail, .. } => {
                detail.clone()
            }
            SettingsError::Newer { version, .. } => format!("settings version {version}"),
        };
        Problem::new(error.to_string(), detail)
    }
}

impl Settings {
    /// Default settings when there is no file yet. Any other trouble is an error.
    pub fn load(path: &Path) -> Result<Self, SettingsError> {
        let unreadable = |detail: String| SettingsError::Unreadable {
            path: path.to_path_buf(),
            detail,
        };
        let bytes = match files::read(path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(unreadable(e.to_string())),
        };
        // Some Windows editors put a byte-order mark in front.
        let json = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes);
        let value: serde_json::Value =
            serde_json::from_slice(json).map_err(|e| unreadable(e.to_string()))?;
        // Serde would accept a list as well and fill in defaults.
        if !value.is_object() {
            return Err(unreadable("the file does not hold settings".into()));
        }
        // Read first, because a newer file may not fit today's types.
        if let Some(version) = value.get("version").and_then(|v| v.as_u64()) {
            if version > u64::from(VERSION) {
                return Err(SettingsError::Newer {
                    path: path.to_path_buf(),
                    version,
                });
            }
        }
        let sounds = sounds_of_0_2_0(&value);
        let mut settings: Self =
            serde_json::from_value(value).map_err(|e| unreadable(e.to_string()))?;
        if let Some(sounds) = sounds {
            settings.video_sounds = sounds;
        }
        settings.version = VERSION;
        settings.keep_in_range();
        Ok(settings)
    }

    /// Refuses to replace a file that `load` cannot read.
    pub fn save(&self, path: &Path) -> Result<(), SettingsError> {
        Self::load(path)?;
        let failed = |detail: String| SettingsError::CannotSave {
            path: path.to_path_buf(),
            detail,
        };
        let mut settings = self.clone();
        settings.version = VERSION;
        settings.keep_in_range();
        let json = serde_json::to_vec_pretty(&settings).map_err(|e| failed(e.to_string()))?;
        files::write_atomic(path, &json).map_err(|e| failed(e.to_string()))
    }

    /// The way to change the file: it is read again and written while no other program can do the
    /// same, so nothing that was changed meanwhile gets lost. Fails when the turn does not come
    /// within `wait`. Returns the settings as they are now.
    pub fn change<E: From<SettingsError>>(
        path: &Path,
        wait: Duration,
        change: impl FnOnce(&mut Self) -> Result<(), E>,
    ) -> Result<Self, E> {
        let _turn = lock(path, wait)?;
        let mut settings = Self::load(path)?;
        change(&mut settings)?;
        settings.save(path)?;
        Ok(Self::load(path)?)
    }

    /// The same for a thread that draws windows: it waits only a moment, and goes on without its
    /// turn rather than lose what the user asked for.
    pub fn change_soon(path: &Path, change: impl FnOnce(&mut Self)) -> Result<Self, SettingsError> {
        let _turn = lock(path, A_MOMENT);
        let mut settings = Self::load(path)?;
        change(&mut settings);
        settings.save(path)?;
        Self::load(path)
    }

    fn keep_in_range(&mut self) {
        self.video.keep_in_range();
        self.ai.keep_in_range();
        self.video_countdown = self.video_countdown.min(10);
        let a = &mut self.advanced;
        a.jpeg_quality = a.jpeg_quality.clamp(1, 100);
        a.delay_seconds = a.delay_seconds.clamp(1, 60);
        a.panel_seconds = a.panel_seconds.clamp(1, 60);
    }
}

/// How long a thread that draws windows waits for its turn.
pub const A_MOMENT: Duration = Duration::from_millis(100);

/// The turn to change the settings file. The system ends it when the program ends in any way.
#[derive(Debug)]
pub struct Turn(#[allow(dead_code)] File);

/// Takes the turn to change the settings file at `path`, with a lock file beside it. Every program
/// that reads the settings, changes them and writes them back needs it for all three steps.
pub fn lock(path: &Path, wait: Duration) -> Result<Turn, SettingsError> {
    let failed = |detail: String| SettingsError::CannotSave {
        path: path.to_path_buf(),
        detail,
    };
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder).map_err(|e| failed(e.to_string()))?;
    }
    let file = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path.with_extension("lock"))
        .map_err(|e| failed(e.to_string()))?;
    let end = Instant::now() + wait;
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(Turn(file)),
            Err(TryLockError::Error(e)) => return Err(failed(e.to_string())),
            Err(TryLockError::WouldBlock) => {}
        }
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(failed("another program is changing the settings".into()));
        }
        std::thread::sleep(left.min(Duration::from_millis(10)));
    }
}

/// Version 0.2.0 had two switches for the sound in videos. `None` when the file has none of them, or
/// has the list that replaced them.
fn sounds_of_0_2_0(file: &serde_json::Value) -> Option<Vec<AudioSource>> {
    let switch = |name: &str| file.get(name).and_then(serde_json::Value::as_bool);
    let (system, microphone) = (switch("record_system_sound"), switch("record_microphone"));
    if file.get("video_sounds").is_some() || (system.is_none() && microphone.is_none()) {
        return None;
    }
    let chosen = [
        (system.unwrap_or(true), AudioSource::DefaultSpeakers),
        (microphone.unwrap_or(false), AudioSource::DefaultMicrophone),
    ];
    Some(chosen.into_iter().filter(|c| c.0).map(|c| c.1).collect())
}

/// Moves an unreadable settings file to a backup beside it, after the user agreed to start with
/// new settings. Returns the backup's path.
pub fn set_aside(path: &Path) -> Result<PathBuf, SettingsError> {
    files::set_aside(path).map_err(|e| SettingsError::CannotSave {
        path: path.to_path_buf(),
        detail: format!("moving it aside failed: {e}"),
    })
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod turns {
    use super::*;

    #[test]
    fn a_change_waits_for_its_turn_and_loses_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let other = lock(&path, Duration::ZERO).unwrap();
        let short = Duration::from_millis(30);
        let refused = Settings::change(&path, short, |_| Ok::<_, SettingsError>(()));
        assert!(matches!(refused, Err(SettingsError::CannotSave { .. })));
        assert!(!path.exists());

        std::thread::scope(|s| {
            let late = s.spawn(|| {
                Settings::change(&path, Duration::from_secs(20), |settings| {
                    assert!(!settings.ai.agents.on, "read before its turn");
                    settings.video_countdown = 7;
                    Ok::<_, SettingsError>(())
                })
            });
            // The one with the turn turns assistants off.
            let mut settings = Settings::default();
            settings.ai.agents.on = true;
            settings.save(&path).unwrap();
            std::thread::sleep(short);
            settings.ai.agents.on = false;
            settings.save(&path).unwrap();
            drop(other);
            assert_eq!(late.join().unwrap().unwrap().video_countdown, 7);
        });
        assert!(!Settings::load(&path).unwrap().ai.agents.on);
    }

    #[test]
    fn a_window_waits_only_a_moment() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let _other = lock(&path, Duration::ZERO).unwrap();
        let start = Instant::now();
        Settings::change_soon(&path, |s| s.show_panel = false).unwrap();
        assert!(start.elapsed() >= A_MOMENT);
        assert!(!Settings::load(&path).unwrap().show_panel);
    }

    #[test]
    fn a_refused_change_writes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let done = Settings::change(&path, A_MOMENT, |settings| {
            settings.show_panel = false;
            Err(SettingsError::CannotSave {
                path: path.clone(),
                detail: "no".into(),
            })
        });
        assert!(done.is_err() && !path.exists());
    }
}
