//! Reads a key combination from the keyboard, and says why one cannot be used.
use crate::theme::controls::trouble;
use eframe::egui::{Event, InputState, Key, Modifiers, Ui};
use spyglass_core::settings::{CaptureKeys, CaptureMode};
use spyglass_ui_model::{commands::key_text, hotkeys};

/// Windows keeps Print Screen away from most programs, so these can also be picked from a list.
pub const PRINT_SCREEN: [&str; 5] = [
    "PrintScreen",
    "Alt+PrintScreen",
    "Ctrl+PrintScreen",
    "Shift+PrintScreen",
    "Ctrl+Shift+PrintScreen",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pressed {
    Keys(String),
    /// Why this combination cannot be used.
    No(String),
    Cancel,
}

/// The name that the platform crate reads, and whether people need the bare key for typing.
fn name(key: Key) -> Option<(&'static str, bool)> {
    use Key::*;
    Some(match key {
        PrintScreen => ("PrintScreen", false),
        Pause => ("Pause", false),
        ScrollLock => ("ScrollLock", false),
        ArrowLeft => ("Left", true),
        ArrowRight => ("Right", true),
        ArrowUp => ("Up", true),
        ArrowDown => ("Down", true),
        Insert => ("Insert", true),
        Delete => ("Delete", true),
        Home => ("Home", true),
        End => ("End", true),
        PageUp => ("PageUp", true),
        PageDown => ("PageDown", true),
        Space => ("Space", true),
        Tab => ("Tab", true),
        Enter => ("Enter", true),
        Backspace => ("Backspace", true),
        Plus | Equals => ("Plus", true),
        Minus => ("Minus", true),
        Comma => ("Comma", true),
        Period => ("Period", true),
        _ => {
            let name = key.name();
            let function = name
                .strip_prefix('F')
                .and_then(|n| n.parse::<u32>().ok())
                .is_some_and(|n| (1..=24).contains(&n));
            let plain = name.len() == 1 && name.chars().all(|c| c.is_ascii_alphanumeric());
            return (function || plain).then_some((name, !function));
        }
    })
}

/// Combinations that would stop something people need every day in all other programs.
const NEEDED: [&str; 12] = [
    "Ctrl+A", "Ctrl+C", "Ctrl+F", "Ctrl+N", "Ctrl+O", "Ctrl+P", "Ctrl+S", "Ctrl+V", "Ctrl+X",
    "Ctrl+Y", "Ctrl+Z", "Alt+Tab",
];

fn combination(key: Key, modifiers: Modifiers) -> Pressed {
    let Some((name, typing)) = name(key) else {
        return Pressed::No("This key cannot be used. Try another one.".into());
    };
    let mut keys = String::new();
    for (on, text) in [
        (modifiers.ctrl, "Ctrl+"),
        (modifiers.alt, "Alt+"),
        (modifiers.shift, "Shift+"),
    ] {
        if on {
            keys += text;
        }
    }
    keys += name;
    let shown = key_text(&keys);
    if typing && !modifiers.ctrl && !modifiers.alt {
        return Pressed::No(format!(
            "You need {shown} for typing. Hold Ctrl or Alt as well."
        ));
    }
    if NEEDED.contains(&keys.as_str()) || keys == "Alt+F4" {
        let why = match hotkeys::system_use(&keys) {
            Some(used) if used.windows => {
                format!("Windows uses {shown} to {}.", used.to)
            }
            Some(used) => format!("Other programs need {shown} to {}.", used.to),
            None => format!("Other programs need {shown}."),
        };
        return Pressed::No(format!("{why} Choose another combination."));
    }
    Pressed::Keys(keys)
}

/// Under a key that is in use although Windows or most programs use it for something else.
pub fn warn(ui: &mut Ui, keys: Option<&str>) {
    if let Some(warning) = keys.and_then(hotkeys::system_warning) {
        trouble(ui, &warning);
    }
}

/// What the user pressed since the last pass. Takes the keys away from the rest of the window.
pub fn read(input: &mut InputState) -> Option<Pressed> {
    let mut found = None;
    input.events.retain(|event| {
        // Tab still moves, and Enter and Space still press the buttons beside the field. None of
        // them can start a capture anyway.
        if let Event::Key { key, modifiers, .. } = event {
            let moves = matches!(key, Key::Tab | Key::Enter | Key::Space);
            if moves && !modifiers.ctrl && !modifiers.alt {
                return true;
            }
        }
        // These three arrive as commands, not as keys.
        let command = |key| combination(key, Modifiers::CTRL);
        let pressed = match event {
            Event::Copy => command(Key::C),
            Event::Cut => command(Key::X),
            Event::Paste(_) => command(Key::V),
            Event::Key {
                key: Key::Escape,
                pressed: true,
                ..
            } => Pressed::Cancel,
            // Windows reports only the release of Print Screen.
            Event::Key {
                key,
                pressed,
                modifiers,
                ..
            } if *pressed || *key == Key::PrintScreen => {
                let is_modifier = matches!(
                    key,
                    Key::ShiftLeft
                        | Key::ShiftRight
                        | Key::ControlLeft
                        | Key::ControlRight
                        | Key::AltLeft
                        | Key::AltRight
                        | Key::SuperLeft
                        | Key::SuperRight
                );
                if is_modifier {
                    return false;
                }
                combination(*key, *modifiers)
            }
            Event::Key { .. } | Event::Text(_) => return false,
            _ => return true,
        };
        found = Some(pressed);
        false
    });
    found
}

/// The place in the settings.
pub fn slot(keys: &mut CaptureKeys, mode: CaptureMode) -> &mut Option<String> {
    match mode {
        CaptureMode::Region => &mut keys.region,
        CaptureMode::Window => &mut keys.window,
        CaptureMode::Screen => &mut keys.screen,
        CaptureMode::AllScreens => &mut keys.all_screens,
        CaptureMode::LastRegion => &mut keys.last_region,
        CaptureMode::Delayed => &mut keys.delayed,
        CaptureMode::Text => &mut keys.text,
        CaptureMode::Video => &mut keys.video,
        CaptureMode::Audio => &mut keys.audio,
        CaptureMode::AudioNow => &mut keys.audio_now,
        CaptureMode::StopRecording => &mut keys.stop_recording,
    }
}

pub fn mode(id: &str) -> Option<CaptureMode> {
    Some(match id.strip_prefix("keys.")? {
        "region" => CaptureMode::Region,
        "window" => CaptureMode::Window,
        "screen" => CaptureMode::Screen,
        "all_screens" => CaptureMode::AllScreens,
        "last_region" => CaptureMode::LastRegion,
        "delayed" => CaptureMode::Delayed,
        "text" => CaptureMode::Text,
        "video" => CaptureMode::Video,
        "audio" => CaptureMode::Audio,
        "audio_now" => CaptureMode::AudioNow,
        "stop_recording" => CaptureMode::StopRecording,
        _ => return None,
    })
}

/// The other capture that has this combination already.
pub fn taken_by(keys: &CaptureKeys, mode: CaptureMode, new: &str) -> Option<CaptureMode> {
    let mut with_new = keys.clone();
    *slot(&mut with_new, mode) = Some(new.into());
    let pairs = with_new.conflicts();
    pairs.into_iter().find_map(|(a, b)| match mode {
        _ if a == mode => Some(b),
        _ if b == mode => Some(a),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(key: Key, modifiers: Modifiers) -> Option<Pressed> {
        let mut input = InputState::default();
        input.events.push(Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        });
        read(&mut input)
    }

    #[test]
    fn combinations_get_the_names_that_the_resident_reads() {
        let both = Modifiers::CTRL | Modifiers::SHIFT;
        let keys = |text: &str| Some(Pressed::Keys(text.into()));
        assert_eq!(press(Key::Num4, both), keys("Ctrl+Shift+4"));
        assert_eq!(press(Key::F9, Modifiers::NONE), keys("F9"));
        assert_eq!(press(Key::ArrowUp, Modifiers::ALT), keys("Alt+Up"));
        assert_eq!(press(Key::PrintScreen, both), keys(PRINT_SCREEN[4]));
        assert_eq!(press(Key::Escape, Modifiers::NONE), Some(Pressed::Cancel));
        assert_eq!(press(Key::ShiftLeft, Modifiers::SHIFT), None);
        for key in [Key::Tab, Key::Enter, Key::Space] {
            assert_eq!(
                press(key, Modifiers::NONE),
                None,
                "the keyboard is not caught"
            );
        }
        assert_eq!(press(Key::Space, Modifiers::ALT), keys("Alt+Space"));
    }

    #[test]
    fn keys_that_people_need_are_refused_with_a_reason() {
        let why = |answer| match answer {
            Some(Pressed::No(why)) => why,
            other => panic!("{other:?}"),
        };
        assert!(why(press(Key::A, Modifiers::NONE)).contains("typing"));
        assert!(why(press(Key::Num4, Modifiers::SHIFT)).contains("Hold Ctrl or Alt"));
        assert!(why(press(Key::S, Modifiers::CTRL)).contains("Other programs need Ctrl + S"));
        assert!(why(press(Key::F4, Modifiers::ALT)).contains("Windows uses Alt + F4 to close"));
        assert!(why(press(Key::MediaStop, Modifiers::NONE)).contains("cannot be used"));
        let mut input = InputState::default();
        input.events.push(Event::Copy);
        assert!(why(read(&mut input)).contains("Ctrl + C"));
    }

    #[test]
    fn a_double_key_names_the_other_capture() {
        let keys = CaptureKeys::default();
        let taken = taken_by(&keys, CaptureMode::Text, "PrintScreen+Alt");
        assert_eq!(taken, Some(CaptureMode::Window));
        assert_eq!(taken_by(&keys, CaptureMode::Text, "Ctrl+Shift+T"), None);
        assert_eq!(
            taken_by(&keys, CaptureMode::Region, "PrintScreen"),
            None,
            "its own key"
        );
    }
}
