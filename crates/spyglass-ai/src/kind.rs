//! What a file is, by its name. The engines look at the content.
use spyglass_core::{ai::Want, inbox};
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Picture,
    Pdf,
    Sound,
    Video,
}

const PICTURES: [&str; 9] = [
    "png", "jpg", "jpeg", "jfif", "webp", "gif", "bmp", "tif", "tiff",
];
const SOUNDS: [&str; 7] = ["m4a", "mp3", "wav", "wma", "flac", "aac", "3gp"];
const VIDEOS: [&str; 6] = ["mp4", "mov", "m4v", "wmv", "avi", "mkv"];

pub fn of(path: &Path) -> Option<Kind> {
    let extension = path.extension()?.to_string_lossy().to_lowercase();
    let is = |list: &[&str]| list.contains(&extension.as_str());
    match () {
        () if extension == "pdf" => Some(Kind::Pdf),
        () if is(&PICTURES) => Some(Kind::Picture),
        () if is(&SOUNDS) => Some(Kind::Sound),
        () if is(&VIDEOS) => Some(Kind::Video),
        () => None,
    }
}

impl Kind {
    pub fn is_heard(self) -> bool {
        matches!(self, Self::Sound | Self::Video)
    }

    /// Everything that can be done with it.
    pub fn all(self) -> Vec<Want> {
        match self.is_heard() {
            true => vec![Want::Transcript],
            false => vec![Want::Text, Want::Describe],
        }
    }

    pub fn in_history(self) -> inbox::Kind {
        match self {
            Self::Picture => inbox::Kind::Image,
            Self::Pdf => inbox::Kind::Document,
            Self::Sound => inbox::Kind::Audio,
            Self::Video => inbox::Kind::Video,
        }
    }
}
