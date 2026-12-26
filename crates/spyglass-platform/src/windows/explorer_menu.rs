//! Verbs under `SystemFileAssociations` in the registry of the user. The installer removes the same
//! keys, see `installer/spyglass.iss`.
use super::wide;
use std::path::Path;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, WIN32_ERROR};
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Shell::{SHChangeNotify, SHCNE_ASSOCCHANGED, SHCNF_IDLIST};

const BASE: &str = "Software\\Classes\\SystemFileAssociations";
/// Says that the key is ours.
const MARK: &str = "SpyglassCapture";

const PICTURES: [&str; 9] = [
    ".png", ".jpg", ".jpeg", ".bmp", ".gif", ".webp", ".tif", ".tiff", ".pdf",
];
const SOUNDS: [&str; 15] = [
    ".m4a", ".mp3", ".wav", ".flac", ".ogg", ".opus", ".aac", ".wma", ".mp4", ".mov", ".mkv",
    ".avi", ".webm", ".wmv", ".m4v",
];

/// Name of the key, which also sets the order, the words and what `spyglass-ai add` gets.
type Verb = (&'static str, &'static str, &'static str);
const TEXT: Verb = ("1text", "Get the text", "text");
const DESCRIBE: Verb = ("2describe", "Describe and tag", "describe");
const TRANSCRIBE: Verb = ("3transcribe", "Transcribe", "transcribe");
const ALL: Verb = ("4all", "Do everything", "all");

fn types() -> impl Iterator<Item = (&'static str, &'static [Verb])> {
    let pictures = PICTURES.map(|e| (e, &[TEXT, DESCRIBE, ALL] as &[_]));
    let sounds = SOUNDS.map(|e| (e, &[TRANSCRIBE, ALL] as &[_]));
    pictures.into_iter().chain(sounds)
}

fn icon(folder: &Path) -> String {
    format!("\"{}\",0", folder.join("spyglass.exe").display())
}

/// `root` is the registry of the user. Tests give a key of their own.
pub(crate) struct Menu {
    pub(crate) root: HKEY,
}

impl Menu {
    pub(crate) fn of_the_user() -> Self {
        Self {
            root: HKEY_CURRENT_USER,
        }
    }

    fn verb_key(extension: &str) -> String {
        format!("{BASE}\\{extension}\\shell\\Spyglass")
    }

    fn ours(&self, key: &str) -> bool {
        let (key, name) = (wide(key), wide(MARK));
        // SAFETY: zero-terminated names, and no value is read.
        let result = unsafe {
            RegGetValueW(
                self.root,
                PCWSTR(key.as_ptr()),
                PCWSTR(name.as_ptr()),
                RRF_RT_REG_SZ,
                None,
                None,
                None,
            )
        };
        result == ERROR_SUCCESS
    }

    pub(crate) fn is_on(&self) -> bool {
        types().any(|(extension, _)| self.ours(&Self::verb_key(extension)))
    }

    pub(crate) fn is_of(&self, program: &Path) -> bool {
        let folder = program.parent().unwrap_or(Path::new(""));
        let icon = icon(folder);
        types().any(|(extension, _)| {
            let key = Self::verb_key(extension);
            self.value(&key, "Icon")
                .is_some_and(|v| v.eq_ignore_ascii_case(&icon))
        })
    }

    fn value(&self, key: &str, name: &str) -> Option<String> {
        let (key, name) = (wide(key), wide(name));
        let mut text = [0u16; 1024];
        let mut size = size_of_val(&text) as u32;
        // SAFETY: `size` states the room of `text` in bytes.
        let result = unsafe {
            RegGetValueW(
                self.root,
                PCWSTR(key.as_ptr()),
                PCWSTR(name.as_ptr()),
                RRF_RT_REG_SZ,
                None,
                Some(text.as_mut_ptr().cast()),
                Some(&mut size),
            )
        };
        let length = (size as usize / 2).saturating_sub(1);
        (result == ERROR_SUCCESS).then(|| String::from_utf16_lossy(&text[..length]))
    }

    fn put(&self, key: &str, name: &str, value: &str) -> windows::core::Result<()> {
        let (key, name, value) = (wide(key), wide(name), wide(value));
        // SAFETY: the pointer and the size in bytes describe `value`, which ends with a zero.
        let result = unsafe {
            RegSetKeyValueW(
                self.root,
                PCWSTR(key.as_ptr()),
                PCWSTR(name.as_ptr()),
                REG_SZ.0,
                Some(value.as_ptr().cast()),
                (value.len() * 2) as u32,
            )
        };
        result.ok()
    }

    pub(crate) fn add(&self, program: &Path) -> windows::core::Result<()> {
        let folder = program.parent().unwrap_or(Path::new(""));
        let worker = folder.join("spyglass-ai.exe");
        let icon = icon(folder);
        for (extension, verbs) in types() {
            let key = Self::verb_key(extension);
            // Somebody else's menu of this name stays as it is.
            if self.exists(&key) && !self.ours(&key) {
                continue;
            }
            // Verbs of another version go.
            self.delete_tree(&key)?;
            self.put(&key, MARK, "1")?;
            self.put(&key, "MUIVerb", "Spyglass")?;
            self.put(&key, "Icon", &icon)?;
            self.put(&key, "SubCommands", "")?;
            // Without this Windows hides the menu for more than 15 files. With it up to 100, and
            // the program starts once for each.
            self.put(&key, "MultiSelectModel", "Player")?;
            for (id, label, what) in verbs {
                let verb = format!("{key}\\shell\\{id}");
                self.put(&verb, "MUIVerb", label)?;
                self.put(&verb, "MultiSelectModel", "Player")?;
                let command = format!("\"{}\" add {what} --beside \"%1\"", worker.display());
                self.put(&format!("{verb}\\command"), "", &command)?;
            }
        }
        Ok(())
    }

    pub(crate) fn remove(&self) -> windows::core::Result<()> {
        for (extension, _) in types() {
            let key = Self::verb_key(extension);
            if !self.ours(&key) {
                continue;
            }
            self.delete_tree(&key)?;
            // What we made on the way goes too, when nothing else is in it.
            self.delete_if_empty(&format!("{BASE}\\{extension}\\shell"));
            self.delete_if_empty(&format!("{BASE}\\{extension}"));
        }
        Ok(())
    }

    fn delete_tree(&self, key: &str) -> windows::core::Result<()> {
        let key = wide(key);
        // SAFETY: a zero-terminated name.
        ignore_missing(unsafe { RegDeleteTreeW(self.root, PCWSTR(key.as_ptr())) })
    }

    fn open(&self, key: &str) -> Option<HKEY> {
        let key = wide(key);
        let mut opened = HKEY::default();
        // SAFETY: a zero-terminated name, and `opened` receives the handle.
        let result =
            unsafe { RegOpenKeyExW(self.root, PCWSTR(key.as_ptr()), None, KEY_READ, &mut opened) };
        (result == ERROR_SUCCESS).then_some(opened)
    }

    fn exists(&self, key: &str) -> bool {
        let opened = self.open(key);
        if let Some(opened) = opened {
            // SAFETY: opened above.
            let _ = unsafe { RegCloseKey(opened) };
        }
        opened.is_some()
    }

    fn delete_if_empty(&self, key: &str) {
        let Some(opened) = self.open(key) else {
            return;
        };
        let (mut keys, mut values) = (0u32, 0u32);
        // SAFETY: the handle is open, and the two numbers receive the counts.
        let result = unsafe {
            RegQueryInfoKeyW(
                opened,
                None,
                None,
                None,
                Some(&mut keys),
                None,
                None,
                Some(&mut values),
                None,
                None,
                None,
                None,
            )
        };
        // SAFETY: opened above.
        let _ = unsafe { RegCloseKey(opened) };
        if result == ERROR_SUCCESS && keys == 0 && values == 0 {
            let key = wide(key);
            // SAFETY: a zero-terminated name. The key has nothing in it.
            let _ = unsafe { RegDeleteKeyW(self.root, PCWSTR(key.as_ptr())) };
        }
    }

    /// So open windows of the file manager see the change at once.
    pub(crate) fn tell_the_shell(&self) {
        // SAFETY: this event takes no items.
        unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
    }
}

fn ignore_missing(result: WIN32_ERROR) -> windows::core::Result<()> {
    match result {
        ERROR_FILE_NOT_FOUND => Ok(()),
        other => other.ok(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEST: &str = "Software\\Spyglass Capture Test";

    /// A key of its own below the test key, removed at the end.
    struct Private(Menu, String);

    impl Private {
        fn new() -> Self {
            let name = format!("{TEST}\\menu {}", std::process::id());
            let key = wide(&name);
            let mut root = HKEY::default();
            // SAFETY: a zero-terminated name, and `root` receives the handle.
            unsafe { RegCreateKeyW(HKEY_CURRENT_USER, PCWSTR(key.as_ptr()), &mut root) }
                .ok()
                .unwrap();
            Self(Menu { root }, name)
        }
    }

    impl Drop for Private {
        fn drop(&mut self) {
            // SAFETY: opened in `new`, and only the key of this test is removed.
            unsafe {
                let _ = RegCloseKey(self.0.root);
                let key = wide(&self.1);
                let _ = RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(key.as_ptr()));
                let test = wide(TEST);
                // Only when no other test uses it.
                let _ = RegDeleteKeyW(HKEY_CURRENT_USER, PCWSTR(test.as_ptr()));
            }
        }
    }

    #[test]
    fn the_menu_is_added_and_only_our_keys_are_removed() {
        let private = Private::new();
        let menu = &private.0;
        let foreign = format!("{BASE}\\.png\\shell\\Spyglass");
        let neighbour = format!("{BASE}\\.jpg\\shell\\Other");
        menu.put(&neighbour, "MUIVerb", "Other").unwrap();
        menu.put(&foreign, "MUIVerb", "Theirs").unwrap();
        assert!(!menu.is_on());

        let program = Path::new("C:\\Programs\\Spyglass é\\spyglass-studio.exe");
        menu.add(program).unwrap();
        menu.add(program).unwrap();
        assert!(menu.is_on() && menu.is_of(program));
        assert!(!menu.is_of(Path::new("D:\\other\\spyglass.exe")));
        let pdf = format!("{BASE}\\.pdf\\shell\\Spyglass");
        assert_eq!(
            menu.value(&format!("{pdf}\\shell\\1text\\command"), ""),
            Some("\"C:\\Programs\\Spyglass é\\spyglass-ai.exe\" add text --beside \"%1\"".into())
        );
        assert_eq!(
            menu.value(&pdf, "Icon"),
            Some("\"C:\\Programs\\Spyglass é\\spyglass.exe\",0".into())
        );
        let film = format!("{BASE}\\.mp4\\shell\\Spyglass\\shell");
        assert!(menu
            .value(&format!("{film}\\3transcribe"), "MUIVerb")
            .is_some());
        assert!(menu.value(&format!("{film}\\1text"), "MUIVerb").is_none());
        assert_eq!(menu.value(&foreign, "MUIVerb"), Some("Theirs".into()));

        menu.remove().unwrap();
        menu.remove().unwrap();
        assert!(!menu.is_on());
        assert!(!menu.exists(&format!("{BASE}\\.pdf")));
        assert!(menu.exists(&neighbour));
        assert_eq!(menu.value(&foreign, "MUIVerb"), Some("Theirs".into()));
    }
}
