//! Reads key names such as "PrintScreen" and "Ctrl+Shift+4".
use anyhow::{bail, ensure, Context, Result};
use windows::Win32::UI::Input::KeyboardAndMouse::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Keys {
    pub modifiers: HOT_KEY_MODIFIERS,
    pub key: u32,
}

pub fn parse(text: &str) -> Result<Keys> {
    let mut modifiers = HOT_KEY_MODIFIERS(0);
    let mut key = None;
    for part in text.split('+').map(str::trim) {
        ensure!(
            !part.is_empty(),
            "\"{text}\" is not a complete shortcut. Example: Ctrl+Shift+4"
        );
        let name = part.to_ascii_lowercase().replace([' ', '_', '-'], "");
        let modifier = match name.as_str() {
            "ctrl" | "control" => MOD_CONTROL,
            "alt" => MOD_ALT,
            "shift" => MOD_SHIFT,
            "win" | "windows" | "super" | "meta" => MOD_WIN,
            _ => {
                let found =
                    find(&name).with_context(|| format!("\"{part}\" is not a known key"))?;
                ensure!(
                    key.replace(found).is_none(),
                    "\"{text}\" has more than one main key"
                );
                continue;
            }
        };
        modifiers |= modifier;
    }
    let Some((key, used_for_typing)) = key else {
        bail!("\"{text}\" needs a main key as well. Example: Ctrl+Shift+4")
    };
    // Such a shortcut would stop the key from working in every other program.
    ensure!(
        !used_for_typing || modifiers.0 & (MOD_CONTROL | MOD_ALT | MOD_WIN).0 != 0,
        "\"{text}\" is needed for typing. Add Ctrl, Alt or Win"
    );
    Ok(Keys {
        modifiers,
        key: u32::from(key.0),
    })
}

/// The key code, and whether people need the bare key for typing or moving around.
fn find(name: &str) -> Option<(VIRTUAL_KEY, bool)> {
    if let [c] = name.as_bytes() {
        if c.is_ascii_alphanumeric() {
            // Windows uses the capital letter or the digit as the code.
            return Some((VIRTUAL_KEY(c.to_ascii_uppercase().into()), true));
        }
    }
    if let Some(number) = name.strip_prefix('f').and_then(|n| n.parse::<u16>().ok()) {
        return (1..=24)
            .contains(&number)
            .then(|| (VIRTUAL_KEY(VK_F1.0 + number - 1), false));
    }
    if let Some(number) = name
        .strip_prefix("numpad")
        .and_then(|n| n.parse::<u16>().ok())
    {
        return (0..=9)
            .contains(&number)
            .then(|| (VIRTUAL_KEY(VK_NUMPAD0.0 + number), true));
    }
    let special = match name {
        "printscreen" | "prtsc" | "prtscn" | "print" | "snapshot" => VK_SNAPSHOT,
        "pause" | "break" => VK_PAUSE,
        "scrolllock" => VK_SCROLL,
        _ => {
            let typing = match name {
                "insert" | "ins" => VK_INSERT,
                "delete" | "del" => VK_DELETE,
                "home" => VK_HOME,
                "end" => VK_END,
                "pageup" | "pgup" => VK_PRIOR,
                "pagedown" | "pgdn" => VK_NEXT,
                "left" => VK_LEFT,
                "right" => VK_RIGHT,
                "up" => VK_UP,
                "down" => VK_DOWN,
                "space" => VK_SPACE,
                "tab" => VK_TAB,
                "enter" | "return" => VK_RETURN,
                "escape" | "esc" => VK_ESCAPE,
                "backspace" => VK_BACK,
                "plus" => VK_OEM_PLUS,
                "minus" => VK_OEM_MINUS,
                "comma" | "," => VK_OEM_COMMA,
                "period" | "." => VK_OEM_PERIOD,
                "numpadadd" => VK_ADD,
                "numpadsubtract" => VK_SUBTRACT,
                "numpadmultiply" => VK_MULTIPLY,
                "numpaddivide" => VK_DIVIDE,
                "numpaddecimal" => VK_DECIMAL,
                _ => return None,
            };
            return Some((typing, true));
        }
    };
    Some((special, false))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_read_in_any_order_and_case() {
        let read = |text| parse(text).map(|k| (k.modifiers.0, k.key)).unwrap();
        assert_eq!(read("PrintScreen"), (0, 0x2c));
        assert_eq!(read("Alt + Print Screen"), (MOD_ALT.0, 0x2c));
        assert_eq!(read("Ctrl+Shift+4"), (MOD_CONTROL.0 | MOD_SHIFT.0, 0x34));
        assert_eq!(read("shift+ctrl+4"), read("Ctrl+Shift+4"));
        assert_eq!(read("Win+Alt+r"), (MOD_WIN.0 | MOD_ALT.0, 0x52));
        assert_eq!(read("F1"), (0, 0x70));
        assert_eq!(read("Shift+F24"), (MOD_SHIFT.0, 0x87));
        assert_eq!(read("Ctrl+Numpad5"), (MOD_CONTROL.0, 0x65));
        assert_eq!(read("Ctrl+Plus"), (MOD_CONTROL.0, 0xbb));
    }

    #[test]
    fn mistakes_are_explained() {
        for (text, part) in [
            ("", "complete"),
            ("Ctrl+", "complete"),
            ("Ctrl+Shift", "main key"),
            ("Ctrl+A+B", "more than one"),
            ("Ctrl+Banana", "Banana"),
            ("F25", "F25"),
            ("Numpad10+Ctrl", "Numpad10"),
            ("a", "typing"),
            ("Shift+4", "typing"),
            ("Enter", "typing"),
            ("Ctrl+é", "é"),
        ] {
            let error = parse(text).unwrap_err().to_string();
            assert!(error.contains(part), "{text}: {error}");
        }
    }
}
