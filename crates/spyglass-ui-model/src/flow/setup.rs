//! The window before a video: what it shows, and what its controls change. Nothing is kept until
//! the user presses Record, and nothing opens a camera or a microphone before that.
use super::VideoTarget;
use spyglass_core::{
    audio::AudioSource,
    settings::Settings,
    video::{Camera, Corner, VideoOptions, VideoQuality, VideoSize, WebcamSize},
};

/// The choices for a video, as the settings remember them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VideoChoices {
    pub options: VideoOptions,
    /// Every source that can be switched here, and whether it is recorded. The speakers and the
    /// microphone of the system are always in the list.
    pub sounds: Vec<(AudioSource, bool)>,
    /// Seconds, 0 starts at once.
    pub countdown: u8,
    /// Show the window before each video.
    pub ask_first: bool,
    /// Write a transcript of the video afterwards.
    pub transcript: bool,
}

impl Default for VideoChoices {
    /// Without settings nothing asks, as in `Flow::new`.
    fn default() -> Self {
        Self {
            ask_first: false,
            ..Self::from(&Settings::default())
        }
    }
}

impl From<&Settings> for VideoChoices {
    fn from(settings: &Settings) -> Self {
        let mut sounds: Vec<_> = settings
            .video_sounds
            .iter()
            .map(|s| (s.clone(), true))
            .collect();
        for standard in [AudioSource::DefaultSpeakers, AudioSource::DefaultMicrophone] {
            if !settings.video_sounds.contains(&standard) {
                sounds.push((standard, false));
            }
        }
        Self {
            options: settings.video.clone(),
            sounds,
            countdown: settings.video_countdown,
            ask_first: settings.video_ask_first,
            transcript: settings.ai.transcribe_video,
        }
    }
}

impl VideoChoices {
    /// Puts the choices into the settings and leaves all other settings alone.
    pub fn apply(&self, settings: &mut Settings) {
        settings.video = self.options.clone();
        settings.video_sounds = self
            .sounds
            .iter()
            .filter(|(_, on)| *on)
            .map(|(source, _)| source.clone())
            .collect();
        settings.video_countdown = self.countdown;
        settings.video_ask_first = self.ask_first;
        settings.ai.transcribe_video = self.transcript;
    }
}

/// A control of the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SetupAction {
    /// The source at this place in `VideoChoices::sounds`, on or off.
    Sound(usize),
    /// All sources from this place on that are not of the system, when there is no room for each.
    SoundsFrom(usize),
    Webcam,
    NextCamera,
    Corner(Corner),
    WebcamSize(WebcamSize),
    Quality(VideoQuality),
    FrameRate(u32),
    Size(VideoSize),
    Cursor,
    Countdown(u8),
    AskFirst,
    Transcript,
    Record,
    Cancel,
}

/// Whether a source has a switch of its own with a fixed name.
pub fn is_standard(source: &AudioSource) -> bool {
    matches!(
        source,
        AudioSource::DefaultSpeakers | AudioSource::DefaultMicrophone
    )
}

/// The open window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VideoSetup {
    pub target: VideoTarget,
    pub choices: VideoChoices,
    /// `None` until the recorder answered.
    pub cameras: Option<Vec<Camera>>,
}

impl VideoSetup {
    pub fn new(target: VideoTarget, choices: VideoChoices) -> Self {
        Self {
            target,
            choices,
            cameras: None,
        }
    }

    pub fn found(&mut self, cameras: Vec<Camera>) {
        let webcam = &mut self.choices.options.webcam;
        if cameras.is_empty() {
            webcam.on = false;
        }
        // One that was unplugged: the first one, as the recorder does.
        if !cameras
            .iter()
            .any(|c| Some(&c.id) == webcam.camera.as_ref())
        {
            webcam.camera = None;
        }
        self.cameras = Some(cameras);
    }

    /// The camera that records when the webcam is on.
    pub fn camera(&self) -> Option<&Camera> {
        let cameras = self.cameras.as_deref()?;
        let chosen = &self.choices.options.webcam.camera;
        cameras
            .iter()
            .find(|c| Some(&c.id) == chosen.as_ref())
            .or(cameras.first())
    }

    /// Why the webcam cannot be turned on, if it cannot.
    pub fn webcam_note(&self) -> Option<&'static str> {
        match &self.cameras {
            None => Some("Looking for cameras..."),
            Some(found) if found.is_empty() => Some("No webcam found"),
            Some(_) => None,
        }
    }

    /// `Record` and `Cancel` belong to the flow.
    pub fn change(&mut self, action: SetupAction) {
        let note = self.webcam_note();
        let camera = self.camera().map(|c| c.id.clone());
        let choices = &mut self.choices;
        match action {
            SetupAction::Sound(i) => {
                if let Some((_, on)) = choices.sounds.get_mut(i) {
                    *on = !*on;
                }
            }
            SetupAction::SoundsFrom(from) => {
                let rest = |sounds: &mut Vec<(AudioSource, bool)>, set: bool| {
                    for (source, on) in sounds.iter_mut().skip(from) {
                        if !is_standard(source) {
                            *on = set;
                        }
                    }
                };
                let any = choices
                    .sounds
                    .iter()
                    .skip(from)
                    .any(|(s, on)| *on && !is_standard(s));
                rest(&mut choices.sounds, !any);
            }
            SetupAction::Webcam => {
                let webcam = &mut choices.options.webcam;
                webcam.on = !webcam.on && note.is_none();
            }
            SetupAction::NextCamera => {
                let cameras = self.cameras.as_deref().unwrap_or_default();
                let at = cameras.iter().position(|c| Some(&c.id) == camera.as_ref());
                if let Some(at) = at {
                    let next = &cameras[(at + 1) % cameras.len()];
                    choices.options.webcam.camera = Some(next.id.clone());
                }
            }
            SetupAction::Corner(corner) => choices.options.webcam.corner = corner,
            SetupAction::WebcamSize(size) => choices.options.webcam.size = size,
            SetupAction::Quality(quality) => choices.options.quality = quality,
            SetupAction::FrameRate(rate) => choices.options.frame_rate = rate,
            SetupAction::Size(size) => choices.options.size = size,
            SetupAction::Cursor => choices.options.cursor = !choices.options.cursor,
            SetupAction::Countdown(seconds) => choices.countdown = seconds,
            SetupAction::AskFirst => choices.ask_first = !choices.ask_first,
            SetupAction::Transcript => choices.transcript = !choices.transcript,
            SetupAction::Record | SetupAction::Cancel => {}
        }
    }
}
