//! The list behind the settings window and its search. A test checks that it is complete.

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Page {
    General,
    Capture,
    Keys,
    Saving,
    Ai,
    Sharing,
}

impl Page {
    pub const ALL: [Self; 6] = [
        Self::General,
        Self::Capture,
        Self::Keys,
        Self::Saving,
        Self::Ai,
        Self::Sharing,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Capture => "Capture",
            Self::Keys => "Keys",
            Self::Saving => "Saving",
            Self::Ai => "Text and AI",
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
        "video_ask_first",
        Page::Capture,
        "Ask before each video",
        &[
            "record",
            "settings window",
            "setup",
            "dialog",
            "choose",
            "options",
        ],
    ),
    advanced(
        "video.webcam.on",
        Page::Capture,
        "Webcam in videos",
        &[
            "camera",
            "face",
            "picture in picture",
            "corner",
            "overlay",
            "record",
        ],
    ),
    advanced(
        "video.quality",
        Page::Capture,
        "Video quality",
        &[
            "record",
            "compression",
            "file size",
            "smaller",
            "sharpness",
            "bitrate",
        ],
    ),
    advanced(
        "video.frame_rate",
        Page::Capture,
        "Video frame rate",
        &["fps", "smooth", "pictures a second", "record", "frames"],
    ),
    advanced(
        "video.size",
        Page::Capture,
        "Largest video size",
        &["resolution", "1080p", "720p", "scale", "smaller", "record"],
    ),
    advanced(
        "video.cursor",
        Page::Capture,
        "Mouse pointer in videos",
        &["cursor", "arrow", "record", "hide"],
    ),
    advanced(
        "video_countdown",
        Page::Capture,
        "Countdown before a video",
        &["timer", "wait", "delay", "seconds", "record"],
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
    advanced(
        "ai.speech_model",
        Page::Ai,
        "Model for transcripts",
        &[
            "parakeet",
            "whisper",
            "speech",
            "transcribe",
            "voice",
            "dictation",
        ],
    ),
    advanced(
        "ai.language",
        Page::Ai,
        "Language of recordings",
        &[
            "dutch", "german", "french", "spanish", "italian", "english", "whisper",
        ],
    ),
    advanced(
        "ai.transcribe_audio",
        Page::Ai,
        "Write a transcript of audio recordings",
        &[
            "transcribe",
            "speech",
            "subtitles",
            "meeting",
            "notes",
            "minutes",
        ],
    ),
    advanced(
        "ai.transcribe_video",
        Page::Ai,
        "Write a transcript of videos",
        &["transcribe", "speech", "subtitles", "captions", "notes"],
    ),
    advanced(
        "ai.tell_speakers",
        Page::Ai,
        "Tell speakers apart",
        &["who", "meeting", "speaker", "voice", "diarization", "names"],
    ),
    advanced(
        "ai.remember_voices",
        Page::Ai,
        "Remember voices",
        &[
            "speaker",
            "recognise",
            "recognize",
            "people",
            "names",
            "forget",
            "privacy",
            "print",
        ],
    ),
    advanced(
        "ai.name_recordings",
        Page::Ai,
        "Name recordings after what was said",
        &["rename", "title", "automatic", "transcribe", "file name"],
    ),
    advanced(
        "ai.transcript_folder",
        Page::Ai,
        "Also save transcripts somewhere else",
        &["export", "directory", "elsewhere", "subtitles", "copy"],
    ),
    advanced(
        "ai.text_level",
        Page::Ai,
        "How carefully text is read",
        &[
            "ocr",
            "recognise",
            "recognize",
            "table",
            "headings",
            "careful",
            "quick",
        ],
    ),
    advanced(
        "ai.format",
        Page::Ai,
        "Format of files with text",
        &["markdown", "json", "xml", "md", "export", "ocr"],
    ),
    advanced(
        "ai.new_pictures",
        Page::Ai,
        "Read new captures by themselves",
        &["ocr", "automatic", "describe", "tags", "screenshot"],
    ),
    advanced(
        "ai.describe_in",
        Page::Ai,
        "Language of descriptions and tags",
        &["translate", "dutch", "english", "describe", "category"],
    ),
    advanced(
        "ai.categories",
        Page::Ai,
        "Categories to choose from",
        &["sort", "group", "kind", "tags", "invoice"],
    ),
    advanced(
        "ai.speed_asked",
        Page::Ai,
        "Speed of work that I ask for",
        &[
            "cpu",
            "processor",
            "priority",
            "fast",
            "performance",
            "background",
        ],
    ),
    advanced(
        "ai.speed_automatic",
        Page::Ai,
        "Speed of work in the background",
        &[
            "cpu",
            "processor",
            "priority",
            "quiet",
            "slow",
            "performance",
        ],
    ),
    advanced(
        "ai.keep_loaded_minutes",
        Page::Ai,
        "Keep a model ready after use",
        &["memory", "ram", "unload", "minutes", "faster"],
    ),
    advanced(
        "ai.pause_on_battery",
        Page::Ai,
        "Wait while on battery",
        &["power", "laptop", "pause", "energy", "background"],
    ),
    advanced(
        "ai.pause_while_recording",
        Page::Ai,
        "Wait while a video is recorded",
        &["pause", "smooth", "record", "background"],
    ),
    advanced(
        "ai.use_graphics_card",
        Page::Ai,
        "Use the graphics card for AI",
        &["gpu", "vulkan", "hardware", "acceleration", "driver"],
    ),
    advanced(
        "ai.explorer_menu",
        Page::Ai,
        "Spyglass in the right-click menu of Explorer",
        &[
            "context menu",
            "shell",
            "files",
            "pdf",
            "windows",
            "right click",
        ],
    ),
    advanced(
        "ai.watched",
        Page::Ai,
        "Convert new files by the rules of their folder",
        &[
            "watch",
            "automatic",
            "convert",
            "recipe",
            "train",
            "invoice",
            "hot folder",
        ],
    ),
    advanced(
        "ai.online.service",
        Page::Ai,
        "Online service",
        &[
            "chatgpt",
            "claude",
            "openai",
            "anthropic",
            "subscription",
            "cloud",
            "internet",
            "api key",
        ],
    ),
    advanced(
        "ai.online.model",
        Page::Ai,
        "Model of the online service",
        &["gpt", "opus", "sonnet", "haiku", "chatgpt", "claude"],
    ),
    advanced(
        "ai.online.first",
        Page::Ai,
        "Read and describe online",
        &["chatgpt", "claude", "cloud", "instead", "internet"],
    ),
    advanced(
        "ai.online.automatic",
        Page::Ai,
        "Also send files from folders and new captures",
        &["chatgpt", "claude", "cloud", "watch", "internet"],
    ),
    advanced(
        "ai.agents.on",
        Page::Ai,
        "Let AI assistants use Spyglass",
        &[
            "mcp",
            "claude",
            "codex",
            "agent",
            "chatgpt",
            "copilot",
            "automation",
        ],
    ),
    advanced(
        "ai.agents.look",
        Page::Ai,
        "Assistants may look at captures and text",
        &["mcp", "agent", "search", "read", "permission"],
    ),
    advanced(
        "ai.agents.work",
        Page::Ai,
        "Assistants may read and transcribe files",
        &["mcp", "agent", "ocr", "permission"],
    ),
    advanced(
        "ai.agents.capture",
        Page::Ai,
        "Assistants may capture and record",
        &["mcp", "agent", "screenshot", "permission"],
    ),
    advanced(
        "ai.agents.change",
        Page::Ai,
        "Assistants may change and delete",
        &["mcp", "agent", "tags", "rename", "permission"],
    ),
    advanced(
        "ai.agents.folders",
        Page::Ai,
        "Other files that assistants may read",
        &["mcp", "agent", "files", "directory", "permission"],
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
        // Chosen in the window before a video, which knows the cameras and shows the picture.
        for id in ["camera", "corner", "size"] {
            stored.remove(&format!("video.webcam.{id}"));
        }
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
