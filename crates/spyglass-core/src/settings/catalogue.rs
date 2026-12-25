//! The list behind the settings window and its search. A test checks that it is complete.

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Page {
    General,
    Capture,
    Keys,
    Saving,
    Sharing,
}

impl Page {
    pub const ALL: [Self; 5] = [
        Self::General,
        Self::Capture,
        Self::Keys,
        Self::Saving,
        Self::Sharing,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Capture => "Capture",
            Self::Keys => "Keys",
            Self::Saving => "Saving",
            Self::Sharing => "Sharing",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SettingInfo {
    /// The place in the settings file, such as `keys.region`.
    pub id: &'static str,
    pub label: &'static str,
    /// Everyday words for the same thing.
    pub synonyms: &'static [&'static str],
    pub page: Page,
    /// Shown only with the Advanced switch, and in search results.
    pub advanced: bool,
}

const fn basic(
    id: &'static str,
    page: Page,
    label: &'static str,
    synonyms: &'static [&'static str],
) -> SettingInfo {
    SettingInfo {
        id,
        label,
        synonyms,
        page,
        advanced: false,
    }
}

const fn advanced(
    id: &'static str,
    page: Page,
    label: &'static str,
    synonyms: &'static [&'static str],
) -> SettingInfo {
    SettingInfo {
        id,
        label,
        synonyms,
        page,
        advanced: true,
    }
}

static CATALOGUE: &[SettingInfo] = &[
    basic(
        "start_with_system",
        Page::General,
        "Start Spyglass when I sign in",
        &[
            "startup",
            "autostart",
            "boot",
            "launch",
            "login",
            "automatic start",
        ],
    ),
    basic(
        "theme",
        Page::General,
        "Theme",
        &[
            "dark mode",
            "light mode",
            "colour",
            "color",
            "appearance",
            "night",
            "look",
        ],
    ),
    basic(
        "copy_after_capture",
        Page::Capture,
        "Copy each capture to the clipboard",
        &["paste", "ctrl+v", "automatic copy"],
    ),
    basic(
        "show_panel",
        Page::Capture,
        "Show a small panel after each capture",
        &[
            "next steps",
            "popup",
            "pop-up",
            "notification",
            "preview",
            "thumbnail",
            "toast",
        ],
    ),
    basic(
        "include_cursor",
        Page::Capture,
        "Include the mouse pointer",
        &["cursor", "arrow", "show mouse"],
    ),
    basic(
        "keys.region",
        Page::Keys,
        "Capture an area",
        &[
            "region",
            "selection",
            "snip",
            "crop",
            "print screen",
            "hotkey",
            "shortcut",
            "keyboard",
        ],
    ),
    basic(
        "keys.window",
        Page::Keys,
        "Capture a window",
        &[
            "active window",
            "program",
            "app",
            "hotkey",
            "shortcut",
            "keyboard",
        ],
    ),
    basic(
        "keys.screen",
        Page::Keys,
        "Capture the full screen",
        &[
            "full screen",
            "fullscreen",
            "monitor",
            "display",
            "hotkey",
            "shortcut",
            "keyboard",
        ],
    ),
    basic(
        "capture_folder",
        Page::Saving,
        "Save captures in",
        &[
            "folder",
            "directory",
            "location",
            "path",
            "where",
            "pictures",
            "storage",
        ],
    ),
    basic(
        "image_format",
        Page::Saving,
        "Picture type",
        &[
            "format",
            "image",
            "png",
            "jpg",
            "jpeg",
            "webp",
            "file type",
            "extension",
        ],
    ),
    basic(
        "default_destination",
        Page::Sharing,
        "Share to",
        &[
            "upload",
            "destination",
            "server",
            "link",
            "send",
            "cloud",
            "online",
        ],
    ),
    advanced(
        "keys.all_screens",
        Page::Keys,
        "Capture all screens",
        &[
            "every monitor",
            "desktop",
            "displays",
            "hotkey",
            "shortcut",
            "keyboard",
        ],
    ),
    advanced(
        "keys.last_region",
        Page::Keys,
        "Capture the last area again",
        &[
            "repeat",
            "previous",
            "same region",
            "hotkey",
            "shortcut",
            "keyboard",
        ],
    ),
    advanced(
        "keys.delayed",
        Page::Keys,
        "Capture after a delay",
        &[
            "timer",
            "countdown",
            "wait",
            "menu",
            "hotkey",
            "shortcut",
            "keyboard",
        ],
    ),
    advanced(
        "keys.text",
        Page::Keys,
        "Copy text from screen",
        &[
            "ocr",
            "recognise",
            "recognize",
            "read",
            "hotkey",
            "shortcut",
            "keyboard",
        ],
    ),
    advanced(
        "advanced.delay_seconds",
        Page::Capture,
        "Seconds to wait before a delayed capture",
        &["timer", "countdown", "delay"],
    ),
    advanced(
        "advanced.panel_seconds",
        Page::Capture,
        "Seconds the panel stays visible",
        &[
            "panel",
            "popup",
            "duration",
            "hide",
            "timeout",
            "notification",
        ],
    ),
    advanced(
        "video_sounds",
        Page::Capture,
        "Sound in videos",
        &[
            "record",
            "video",
            "audio",
            "microphone",
            "voice",
            "speakers",
            "system sound",
            "source",
        ],
    ),
    advanced(
        "video_on_graphics_card",
        Page::Capture,
        "Use the graphics card for videos",
        &[
            "gpu",
            "hardware",
            "acceleration",
            "encoder",
            "driver",
            "fast",
            "processor",
            "cpu",
        ],
    ),
    advanced(
        "audio.sources",
        Page::Capture,
        "Sources of audio recordings",
        &[
            "record",
            "microphone",
            "voice",
            "speakers",
            "teams",
            "meeting",
            "call",
            "source",
            "m4a",
        ],
    ),
    advanced(
        "audio.separate_files",
        Page::Capture,
        "Also keep each source of an audio recording in its own file",
        &["separate", "split", "tracks", "voice", "speakers", "m4a"],
    ),
    basic(
        "keys.video",
        Page::Keys,
        "Record a video",
        &["movie", "film", "mp4", "hotkey", "shortcut", "keyboard"],
    ),
    advanced(
        "keys.audio",
        Page::Keys,
        "Record audio",
        &[
            "sound",
            "microphone",
            "teams",
            "meeting",
            "call",
            "hotkey",
            "shortcut",
            "keyboard",
        ],
    ),
    basic(
        "keys.audio_now",
        Page::Keys,
        "Start or stop audio at once",
        &[
            "sound",
            "microphone",
            "teams",
            "meeting",
            "toggle",
            "hotkey",
            "shortcut",
            "keyboard",
        ],
    ),
    advanced(
        "keys.stop_recording",
        Page::Keys,
        "Stop recording",
        &[
            "finish", "end", "video", "audio", "hotkey", "shortcut", "keyboard",
        ],
    ),
    advanced(
        "advanced.programs",
        Page::Capture,
        "Run a program with the capture",
        &[
            "action",
            "command",
            "script",
            "external",
            "open with",
            "automation",
            "exe",
        ],
    ),
    advanced(
        "advanced.file_name",
        Page::Saving,
        "File name",
        &[
            "pattern", "naming", "rename", "date", "title", "template", "counter",
        ],
    ),
    advanced(
        "advanced.subfolder",
        Page::Saving,
        "Sort captures into subfolders",
        &[
            "month",
            "year",
            "organise",
            "organize",
            "directory",
            "group",
        ],
    ),
    advanced(
        "advanced.jpeg_quality",
        Page::Saving,
        "JPEG quality",
        &["jpg", "compression", "file size", "smaller", "sharpness"],
    ),
    advanced(
        "advanced.searchable_text",
        Page::Saving,
        "Find captures by the text in them",
        &[
            "ocr",
            "history",
            "search",
            "recognise",
            "recognize",
            "index",
        ],
    ),
];

pub fn catalogue() -> &'static [SettingInfo] {
    CATALOGUE
}

/// Settings that match every word, best first. Includes advanced ones, whatever the Advanced
/// switch says. An empty search gives the whole list.
pub fn search(query: &str) -> Vec<&'static SettingInfo> {
    let query = query.trim().to_lowercase();
    let words: Vec<_> = query.split_whitespace().collect();
    let mut found: Vec<_> = CATALOGUE
        .iter()
        .filter_map(|item| {
            let label = item.label.to_lowercase();
            let mut score = 0;
            for word in &words {
                score += if label.split_whitespace().any(|w| w.starts_with(word)) {
                    0
                } else if item.synonyms.iter().any(|s| s.starts_with(word)) {
                    1
                } else if item.synonyms.iter().any(|s| s.contains(word)) || label.contains(word) {
                    2
                } else if item.page.label().to_lowercase().starts_with(word) {
                    3
                } else {
                    return None;
                };
            }
            let exact = !query.is_empty()
                && (label.starts_with(&query) || item.synonyms.contains(&query.as_str()));
            Some((!exact, score, item.advanced, item))
        })
        .collect();
    found.sort_by_key(|(inexact, score, advanced, _)| (*inexact, *score, *advanced));
    found.into_iter().map(|(.., item)| item).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Settings;
    use std::collections::BTreeSet;

    fn leaves(prefix: &str, value: &serde_json::Value, out: &mut BTreeSet<String>) {
        match value {
            serde_json::Value::Object(fields) => {
                for (name, value) in fields {
                    let dot = if prefix.is_empty() { "" } else { "." };
                    leaves(&format!("{prefix}{dot}{name}"), value, out);
                }
            }
            _ => {
                out.insert(prefix.to_owned());
            }
        }
    }

    #[test]
    fn every_setting_is_listed_once() {
        let mut stored = BTreeSet::new();
        leaves(
            "",
            &serde_json::to_value(Settings::default()).unwrap(),
            &mut stored,
        );
        stored.remove("version");
        // An answer, not a choice to change later.
        stored.remove("audio.consent_read");
        let listed: BTreeSet<_> = CATALOGUE.iter().map(|i| i.id.to_owned()).collect();
        assert_eq!(listed, stored);
        assert_eq!(listed.len(), CATALOGUE.len());
        let labels: BTreeSet<_> = CATALOGUE.iter().map(|i| i.label).collect();
        assert_eq!(labels.len(), CATALOGUE.len());
    }

    #[test]
    fn at_most_thirteen_settings_are_basic() {
        let basics = CATALOGUE.iter().filter(|i| !i.advanced).count();
        assert!((1..=13).contains(&basics), "{basics} basic settings");
        assert!(CATALOGUE
            .iter()
            .all(|i| i.advanced || !i.id.starts_with("advanced.")));
    }

    #[test]
    fn every_setting_is_found_by_its_label_and_each_synonym() {
        for item in CATALOGUE {
            assert_eq!(search(item.label)[0].id, item.id, "{}", item.label);
            assert!(item.synonyms.len() >= 3, "{}", item.id);
            for word in item.synonyms {
                assert_eq!(*word, word.to_lowercase());
                assert!(search(&word.to_uppercase()).contains(&item), "{word}");
            }
        }
    }

    #[test]
    fn everyday_words_lead_to_the_right_setting() {
        for (query, id) in [
            ("dark mode", "theme"),
            ("  OCR ", "keys.text"),
            ("folder", "capture_folder"),
            ("jpeg", "advanced.jpeg_quality"),
            ("upload", "default_destination"),
            ("autostart", "start_with_system"),
        ] {
            assert_eq!(search(query)[0].id, id, "{query}");
        }
        assert!(search("zebra").is_empty());
        assert!(search("dark zebra").is_empty());
        assert_eq!(search("").len(), CATALOGUE.len());
    }
}
