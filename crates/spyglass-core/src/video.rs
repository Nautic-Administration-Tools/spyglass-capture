//! How a video is recorded: the choices of the window before a recording. The settings remember
//! them and the recorder gets them.
use serde::{Deserialize, Serialize};

pub const FRAME_RATES: [u32; 3] = [15, 30, 60];

/// The balance between a sharp picture and a small file.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VideoQuality {
    Small,
    #[default]
    Normal,
    High,
}

/// The largest height of the video. A smaller area is never enlarged.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VideoSize {
    #[default]
    Original,
    P1080,
    P720,
}

impl VideoSize {
    pub fn height(self) -> Option<u32> {
        match self {
            Self::Original => None,
            Self::P1080 => Some(1080),
            Self::P720 => Some(720),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    #[default]
    BottomRight,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WebcamSize {
    Small,
    #[default]
    Medium,
    Large,
}

impl WebcamSize {
    /// The width of the box in parts of a hundred of the width of the video.
    pub fn percent(self) -> u32 {
        match self {
            Self::Small => 15,
            Self::Medium => 22,
            Self::Large => 32,
        }
    }
}

/// The picture of the webcam in a corner of the video.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Webcam {
    /// Off unless the user asks: privacy.
    pub on: bool,
    /// The id of a `Camera`. `None` is the first one that is there.
    pub camera: Option<String>,
    pub corner: Corner,
    pub size: WebcamSize,
}

/// A webcam that is plugged in.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Camera {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct VideoOptions {
    /// Pictures a second, one of `FRAME_RATES`.
    pub frame_rate: u32,
    pub quality: VideoQuality,
    pub size: VideoSize,
    /// The mouse pointer is in the video.
    pub cursor: bool,
    pub webcam: Webcam,
}

impl Default for VideoOptions {
    fn default() -> Self {
        Self {
            frame_rate: 30,
            quality: VideoQuality::default(),
            size: VideoSize::default(),
            cursor: true,
            webcam: Webcam::default(),
        }
    }
}

impl VideoOptions {
    /// A file that was changed by hand can hold any number.
    pub fn keep_in_range(&mut self) {
        if !FRAME_RATES.contains(&self.frame_rate) {
            self.frame_rate = Self::default().frame_rate;
        }
    }
}
