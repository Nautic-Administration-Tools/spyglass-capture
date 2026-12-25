//! What differs between the keyboards of a PC and a Mac. No operating-system calls, only a table.
use crate::settings::CaptureKeys;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keyboard {
    /// Windows and Linux. Print Screen exists, and Ctrl is the key for shortcuts.
    Pc,
    /// No Print Screen, and Command is the key for shortcuts.
    Mac,
}

impl Keyboard {
    /// The usual one for the system this program was built for.
    pub const HERE: Self = if cfg!(target_os = "macos") {
        Self::Mac
    } else {
        Self::Pc
    };

    pub const fn has_print_screen(self) -> bool {
        matches!(self, Self::Pc)
    }

    /// The modifier of shortcuts inside a program, such as copy, as people read it.
    pub const fn main_modifier(self) -> &'static str {
        match self {
            Self::Pc => "Ctrl",
            Self::Mac => "Command",
        }
    }

    /// The capture keys of a new user. The Mac ones follow the numbers of macOS itself, with Control
    /// in place of Command, so that both keep working.
    pub fn capture_keys(self) -> CaptureKeys {
        let [region, window, screen, last_region] = match self {
            Self::Pc => [
                "PrintScreen",
                "Alt+PrintScreen",
                "Ctrl+PrintScreen",
                "Shift+PrintScreen",
            ],
            Self::Mac => [
                "Ctrl+Shift+4",
                "Ctrl+Shift+5",
                "Ctrl+Shift+3",
                "Ctrl+Shift+6",
            ],
        }
        .map(|keys| Some(keys.to_owned()));
        CaptureKeys {
            region,
            window,
            screen,
            all_screens: None,
            last_region,
            delayed: None,
            text: None,
            video: None,
            audio: None,
            audio_now: None,
            stop_recording: None,
        }
    }

    /// Offered when another program holds the key for a region.
    pub const fn spare_key(self) -> &'static str {
        match self {
            Self::Pc => "Ctrl+Shift+PrintScreen",
            Self::Mac => "Ctrl+Alt+4",
        }
    }

    /// Stored key names as people know them: "Ctrl + Print Screen", or "Control + Shift + 4".
    pub fn text(self, keys: &str) -> String {
        let words = match self {
            Self::Pc => keys.replace("PrintScreen", "Print Screen"),
            Self::Mac => {
                let names = [
                    ("Ctrl+", "Control+"),
                    ("Alt+", "Option+"),
                    ("Win+", "Command+"),
                    ("Super+", "Command+"),
                ];
                (names.iter()).fold(keys.to_owned(), |text, (from, to)| text.replace(from, to))
            }
        };
        words.replace('+', " + ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_keyboard_starts_without_conflicts_and_a_mac_needs_no_print_screen() {
        for keyboard in [Keyboard::Pc, Keyboard::Mac] {
            let mut keys = keyboard.capture_keys();
            assert!(keys.conflicts().is_empty());
            let all = serde_json::to_string(&keys).unwrap() + keyboard.spare_key();
            assert_eq!(all.contains("PrintScreen"), keyboard.has_print_screen());
            keys.text = Some(keyboard.spare_key().into());
            assert!(keys.conflicts().is_empty());
        }
    }

    #[test]
    fn keys_have_the_names_of_their_keyboard() {
        let text = |keyboard: Keyboard, keys| keyboard.text(keys);
        assert_eq!(text(Keyboard::Pc, "Alt+PrintScreen"), "Alt + Print Screen");
        assert_eq!(text(Keyboard::Mac, "Ctrl+Alt+4"), "Control + Option + 4");
        assert_eq!(text(Keyboard::Mac, "Super+Shift+R"), "Command + Shift + R");
    }
}
