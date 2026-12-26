//! Registers the capture keys and keeps what the user must know when a key is taken.
use crate::{
    advice::Advice,
    backend::{HotkeyStart, Wake},
    commands::{self, key_text, Available, Command, CommandId, Group, Need, COMMANDS},
    flow::work::sentence,
    icons::Icon,
};
use serde::{Deserialize, Serialize};
use spyglass_core::keyboard::Keyboard;
use spyglass_core::log;
use spyglass_core::settings::{CaptureKeys as CaptureKeySettings, CaptureMode};
use spyglass_platform::{Hotkeys, Shortcut};

/// The key of a command in the settings.
pub fn key_in(settings: &CaptureKeySettings, command: CommandId) -> Option<String> {
    let mode = match command {
        CommandId::CaptureRegion => CaptureMode::Region,
        CommandId::CaptureWindow => CaptureMode::Window,
        CommandId::CaptureFullScreen => CaptureMode::Screen,
        CommandId::CaptureText => CaptureMode::Text,
        CommandId::CaptureLastRegion => CaptureMode::LastRegion,
        CommandId::CaptureAllScreens => CaptureMode::AllScreens,
        CommandId::CaptureDelayed => CaptureMode::Delayed,
        CommandId::CaptureVideo => CaptureMode::Video,
        CommandId::RecordAudio => CaptureMode::Audio,
        CommandId::ToggleAudio => CaptureMode::AudioNow,
        CommandId::StopRecording => CaptureMode::StopRecording,
        _ => return None,
    };
    settings.get(mode).map(str::to_owned)
}

/// Offered when another program holds the main key.
pub const SPARE_KEY: &str = Keyboard::HERE.spare_key();

/// Ways out when the main key does not work.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum KeyFix {
    TryAgain,
    UseSpare,
    /// Changes the Windows setting that gives Print Screen to Snipping Tool.
    TakeFromSnippingTool,
    /// Opens the page or the question of the system about pictures of the screen.
    AllowCapture,
    /// Opens the dialog of the system that gives out the keys.
    ChooseInSystem,
}

impl KeyFix {
    pub fn icon(self) -> Icon {
        match self {
            Self::TakeFromSnippingTool | Self::AllowCapture => Icon::Check,
            Self::UseSpare | Self::ChooseInSystem => Icon::Keyboard,
            Self::TryAgain => Icon::TryAgain,
        }
    }

    /// The offers for one situation, the best first, with their labels.
    pub fn offers(snipping_tool_has_key: bool) -> Vec<(Self, String)> {
        let spare = (Self::UseSpare, format!("Use {}", key_text(SPARE_KEY)));
        let again = (Self::TryAgain, "Try again".to_owned());
        let take = (Self::TakeFromSnippingTool, "Use it for Spyglass".to_owned());
        match snipping_tool_has_key {
            true => vec![take, spare],
            false => vec![spare, again],
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Binding {
    pub command: CommandId,
    pub keys: String,
    /// Why the key does not work.
    pub problem: Option<String>,
}

/// The message about a main key that does not work: title and explanation.
pub fn problem_text(binding: &Binding, snipping_tool_has_key: bool) -> (String, String) {
    let key = key_text(&binding.keys);
    let why = binding
        .problem
        .as_deref()
        .unwrap_or_default()
        .replace(&binding.keys, &key);
    let body = if snipping_tool_has_key {
        "Windows uses it to open Snipping Tool. Spyglass can turn that off in your Windows \
         settings. You may have to sign out once."
            .to_owned()
    } else {
        format!("{why}. Close that program and try again, or use another key.")
    };
    (format!("The {key} key does not work yet"), body)
}

/// What a combination already does outside Spyglass.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SystemUse {
    /// Windows itself does it. Otherwise it is the habit of most programs.
    pub windows: bool,
    /// Ends the sentence "... uses these keys to".
    pub to: &'static str,
}

/// Keys with their modifiers in the order Ctrl, Alt, Shift, Win.
const WINDOWS_KEYS: [(&str, &str); 17] = [
    (
        "Win+Shift+S",
        "take a picture of the screen with Snipping Tool",
    ),
    ("Win+PrintScreen", "save a picture of the screen"),
    ("Alt+Win+R", "record the screen with Game Bar"),
    ("Win+G", "open Game Bar"),
    ("Win+L", "lock the computer"),
    ("Win+D", "show the desktop"),
    ("Win+E", "open File Explorer"),
    ("Win+R", "open Run"),
    ("Win+V", "show the clipboard history"),
    ("Alt+Tab", "switch between windows"),
    ("Ctrl+Alt+Tab", "switch between windows"),
    ("Alt+F4", "close a window"),
    ("Alt+Space", "open the menu of a window"),
    ("Alt+Escape", "go to the next window"),
    ("Ctrl+Escape", "open Start"),
    ("Ctrl+Shift+Escape", "open Task Manager"),
    ("Ctrl+Alt+Delete", "open the security screen"),
];

const PROGRAM_KEYS: [(&str, &str); 22] = [
    ("Ctrl+A", "select everything"),
    ("Ctrl+C", "copy"),
    ("Ctrl+F", "search"),
    ("Ctrl+N", "start something new"),
    ("Ctrl+O", "open a file"),
    ("Ctrl+P", "print"),
    ("Ctrl+R", "reload"),
    ("Ctrl+S", "save"),
    ("Ctrl+T", "open a new tab"),
    ("Ctrl+V", "paste"),
    ("Ctrl+W", "close a tab"),
    ("Ctrl+X", "cut"),
    ("Ctrl+Y", "redo"),
    ("Ctrl+Z", "undo"),
    ("Ctrl+Tab", "go to the next tab"),
    ("Ctrl+Shift+T", "reopen a closed tab"),
    ("Ctrl+Shift+V", "paste without formatting"),
    ("Alt+Left", "go back"),
    ("F1", "show help"),
    ("F2", "rename"),
    ("F5", "reload"),
    ("F11", "fill the screen"),
];

/// Looks up a well-known shortcut. The order of the modifiers and the case do not matter.
pub fn system_use(keys: &str) -> Option<SystemUse> {
    let ordered = |keys: &str| {
        let mut parts: Vec<String> = keys.split('+').map(str::to_ascii_lowercase).collect();
        parts.sort();
        parts
    };
    let wanted = ordered(keys);
    let find = |list: &[(&str, &'static str)], windows| {
        let found = list.iter().find(|(known, _)| ordered(known) == wanted);
        found.map(|&(_, to)| SystemUse { windows, to })
    };
    find(&WINDOWS_KEYS, true).or_else(|| find(&PROGRAM_KEYS, false))
}

/// The warning about a key that is allowed, but that already does something.
pub fn system_warning(keys: &str) -> Option<String> {
    let used = system_use(keys)?;
    let who = match used.windows {
        true => "Windows uses",
        false => "Most programs use",
    };
    Some(format!("{who} {} to {}.", key_text(keys), used.to))
}

#[derive(Default)]
pub struct CaptureKeys {
    service: Option<Box<dyn Hotkeys>>,
    pub bindings: Vec<Binding>,
    /// The studio records a key now.
    paused: bool,
    recorded: Option<String>,
    /// The system gives out the keys. These are the actions it knows, in the order of their ids.
    offered: Option<Vec<CommandId>>,
}

/// Heard while the studio records. Other keys reach its window by themselves.
const RECORDED: [&str; 8] = [
    "PrintScreen",
    "Alt+PrintScreen",
    "Ctrl+PrintScreen",
    "Shift+PrintScreen",
    "Ctrl+Alt+PrintScreen",
    "Ctrl+Shift+PrintScreen",
    "Alt+Shift+PrintScreen",
    "Ctrl+Alt+Shift+PrintScreen",
];
const HAS_PRINT_SCREEN: bool = Keyboard::HERE.has_print_screen();
/// Their ids, above those of the bindings.
const FIRST_RECORDED: u32 = 1000;

fn bindings(keys: &CaptureKeySettings, available: Available) -> Vec<Binding> {
    COMMANDS
        .iter()
        .filter(|c| may_need_key(c, available))
        .filter_map(|c| {
            Some(Binding {
                command: c.id,
                keys: key_in(keys, c.id)?,
                problem: None,
            })
        })
        .collect()
}

/// The key that stops a recording is taken before the recording starts: the keys are not
/// registered again at that moment. With nothing to stop it does nothing.
fn may_need_key(command: &Command, available: Available) -> bool {
    match command.need {
        Need::WhileRecording => available.has(Need::Recorder) || available.has(Need::AudioRecorder),
        need => available.has(need),
    }
}

/// Every action that starts or stops a capture, also those without a key: the user may want to give
/// them one.
fn shortcuts(keys: &CaptureKeySettings, available: Available) -> (Vec<CommandId>, Vec<Shortcut>) {
    // The ids are the places in this list, so new ones go to the end.
    let other = [CommandId::ToggleAudio, CommandId::StopRecording];
    let commands = commands::in_group(Group::Capture, available).chain(
        other
            .into_iter()
            .map(commands::get)
            .filter(|c| may_need_key(c, available)),
    );
    let shortcut = |(id, c): (usize, &Command)| {
        let shortcut = Shortcut {
            id: id as u32,
            name: c.name.into(),
            label: c.label.into(),
            keys: key_in(keys, c.id),
        };
        (c.id, shortcut)
    };
    commands.enumerate().map(shortcut).unzip()
}

const NO_KEYS: &str = "Capture keys do not work on this system";

impl CaptureKeys {
    pub fn start(
        start: Option<HotkeyStart>,
        wake: Wake,
        available: Available,
        keys: &CaptureKeySettings,
    ) -> Self {
        let Some(start) = start else {
            return Self::default();
        };
        let mut this = Self {
            bindings: bindings(keys, available),
            ..Self::default()
        };
        match start(wake) {
            Ok(mut service) if service.system_decides() => {
                this.bindings.clear();
                let (offered, shortcuts) = shortcuts(keys, available);
                this.offered = Some(offered);
                if let Err(e) = service.offer(&shortcuts) {
                    log::failed("Offering the capture keys", format!("{e:#}"));
                }
                this.service = Some(service);
            }
            Ok(service) => {
                this.service = Some(service);
                for i in 0..this.bindings.len() {
                    this.register(i);
                }
            }
            Err(why) => {
                for binding in &mut this.bindings {
                    binding.problem = Some(sentence(&why));
                }
            }
        }
        this
    }

    fn register(&mut self, index: usize) {
        let Some(service) = &mut self.service else {
            return;
        };
        let binding = &mut self.bindings[index];
        binding.problem = service
            .register(index as u32, &binding.keys)
            .err()
            .map(sentence);
    }

    pub fn pressed(&mut self) -> Vec<CommandId> {
        let Some(service) = &mut self.service else {
            return Vec::new();
        };
        let ids = service.pressed();
        if let Some(offered) = &self.offered {
            if let Some(assigned) = service.assigned() {
                let binding = |(id, keys): (u32, String)| {
                    Some(Binding {
                        command: *offered.get(id as usize)?,
                        keys,
                        problem: None,
                    })
                };
                self.bindings = assigned.into_iter().filter_map(binding).collect();
            }
            return ids
                .iter()
                .filter_map(|id| offered.get(*id as usize).copied())
                .collect();
        }
        if self.paused {
            let mut heard = ids.iter().rev().filter_map(|id| {
                let i = id.checked_sub(FIRST_RECORDED)?;
                RECORDED.get(i as usize)
            });
            if let Some(keys) = heard.next() {
                self.recorded = Some((*keys).to_owned());
            }
            return Vec::new();
        }
        ids.iter()
            .filter_map(|id| self.bindings.get(*id as usize))
            .map(|b| b.command)
            .collect()
    }

    /// What the user should know about the keys. `problem_text` is for keys that are in use.
    pub fn advice(&self) -> Option<Advice> {
        if self.service.is_none() && self.bindings.is_empty() {
            return Some(Advice::OwnShortcut);
        }
        let missing = self.system_decides() && self.binding(CommandId::CaptureRegion).is_none();
        missing.then_some(Advice::ChooseKeys)
    }

    pub fn system_decides(&self) -> bool {
        self.offered.is_some()
    }

    pub fn choose_in_system(&mut self) -> Result<(), String> {
        match &mut self.service {
            Some(service) => service.choose_in_system().map_err(sentence),
            None => Err(NO_KEYS.into()),
        }
    }

    pub fn binding(&self, command: CommandId) -> Option<&Binding> {
        self.bindings.iter().find(|b| b.command == command)
    }

    /// The key that works now, for buttons and menus.
    pub fn working_key(&self, command: CommandId) -> Option<&str> {
        self.binding(command)
            .filter(|b| b.problem.is_none())
            .map(|b| b.keys.as_str())
    }

    /// The main key does not work. This is worth a message at start-up.
    pub fn main_problem(&self) -> Option<&Binding> {
        self.binding(CommandId::CaptureRegion)
            .filter(|b| b.problem.is_some())
    }

    /// Lets go of all keys, so they reach the studio. Listens for Print Screen, which no window gets.
    pub fn pause(&mut self) {
        let Some(service) = self.service.as_mut().filter(|_| self.offered.is_none()) else {
            return;
        };
        if std::mem::replace(&mut self.paused, true) {
            return;
        }
        self.recorded = None;
        for id in 0..self.bindings.len() {
            let _ = service.unregister(id as u32);
        }
        for (i, keys) in RECORDED.iter().enumerate().filter(|_| HAS_PRINT_SCREEN) {
            // A key of another program cannot be recorded. The studio also has a list.
            let _ = service.register(FIRST_RECORDED + i as u32, keys);
        }
    }

    pub fn resume(&mut self) {
        let Some(service) = &mut self.service else {
            return;
        };
        if !std::mem::replace(&mut self.paused, false) {
            return;
        }
        for i in 0..RECORDED.len() {
            let _ = service.unregister(FIRST_RECORDED + i as u32);
        }
        // Presses from the pause must not start a capture.
        let _ = service.pressed();
        self.recorded = None;
        for i in 0..self.bindings.len() {
            self.register(i);
        }
    }

    /// The Print Screen key that was pressed during the pause, once.
    pub fn take_recorded(&mut self) -> Option<String> {
        self.recorded.take()
    }

    pub fn try_again(&mut self) {
        self.resume();
        for i in 0..self.bindings.len() {
            if self.bindings[i].problem.is_some() {
                self.register(i);
            }
        }
    }

    /// Takes over changed settings.
    pub fn apply(&mut self, keys: &CaptureKeySettings, available: Available) {
        if self.system_decides() {
            return;
        }
        self.resume();
        if let Some(service) = &mut self.service {
            for id in 0..self.bindings.len() {
                let _ = service.unregister(id as u32);
            }
            self.bindings = bindings(keys, available);
            for i in 0..self.bindings.len() {
                self.register(i);
            }
        }
    }

    /// Moves a command to another key. The old key stays when the new one is taken too.
    pub fn use_key(&mut self, command: CommandId, keys: &str) -> Result<(), String> {
        if self.system_decides() {
            return Err("Your system decides which keys Spyglass gets".into());
        }
        self.resume();
        let index = self.bindings.iter().position(|b| b.command == command);
        let (Some(index), Some(service)) = (index, &mut self.service) else {
            return Err(NO_KEYS.into());
        };
        service.register(index as u32, keys).map_err(sentence)?;
        self.bindings[index] = Binding {
            command,
            keys: keys.into(),
            problem: None,
        };
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fakes;
    use std::sync::Arc;

    fn start(taken: &[&str]) -> (CaptureKeys, fakes::KeyPress) {
        let (hotkeys, press) = fakes::FakeHotkeys::new(taken);
        let start: HotkeyStart = Box::new(|_| Ok(Box::new(hotkeys)));
        let keys = CaptureKeySettings::default();
        (
            CaptureKeys::start(Some(start), Arc::new(|| {}), Available::ALL, &keys),
            press,
        )
    }

    #[test]
    fn well_known_shortcuts_are_named() {
        assert_eq!(
            system_warning("Shift+Win+S").unwrap(),
            "Windows uses Shift + Win + S to take a picture of the screen with Snipping Tool."
        );
        assert_eq!(
            system_warning("Ctrl+W").unwrap(),
            "Most programs use Ctrl + W to close a tab."
        );
        assert!(system_use("alt+f4").unwrap().windows);
        for free in ["Ctrl+Shift+4", "PrintScreen", "Alt+PrintScreen", "F9"] {
            assert_eq!(system_use(free), None, "{free}");
        }
    }

    #[test]
    fn keys_reach_their_command() {
        let (mut keys, press) = start(&[]);
        assert!(keys.main_problem().is_none());
        press.press("Alt+PrintScreen");
        press.press("PrintScreen");
        assert_eq!(
            keys.pressed(),
            [CommandId::CaptureWindow, CommandId::CaptureRegion]
        );
        assert!(keys.pressed().is_empty());
    }

    #[test]
    fn a_taken_key_is_reported_and_can_be_replaced() {
        let (mut keys, press) = start(&["PrintScreen"]);
        assert!(keys
            .main_problem()
            .unwrap()
            .problem
            .as_ref()
            .unwrap()
            .contains("another program"));
        assert_eq!(keys.working_key(CommandId::CaptureRegion), None);
        assert!(keys.working_key(CommandId::CaptureWindow).is_some());
        keys.use_key(CommandId::CaptureRegion, SPARE_KEY).unwrap();
        assert!(keys.main_problem().is_none());
        press.press(SPARE_KEY);
        assert_eq!(keys.pressed(), [CommandId::CaptureRegion]);
    }

    #[test]
    fn a_pause_records_print_screen_and_starts_no_capture() {
        let (mut keys, press) = start(&[]);
        keys.pause();
        keys.pause();
        press.press("Alt+PrintScreen");
        assert!(keys.pressed().is_empty());
        assert_eq!(keys.take_recorded().as_deref(), Some("Alt+PrintScreen"));
        assert_eq!(keys.take_recorded(), None);
        press.press("PrintScreen");
        keys.resume();
        assert!(
            keys.pressed().is_empty(),
            "a press from the pause is dropped"
        );
        press.press("Alt+PrintScreen");
        press.press("Ctrl+Shift+PrintScreen");
        assert_eq!(keys.pressed(), [CommandId::CaptureWindow]);
    }

    #[test]
    fn try_again_works_after_the_other_program_closes() {
        let (mut keys, press) = start(&["PrintScreen"]);
        keys.try_again();
        assert!(keys.main_problem().is_some());
        press.release_taken();
        keys.try_again();
        assert!(keys.main_problem().is_none());
    }

    #[test]
    fn changed_settings_take_over() {
        let (mut keys, press) = start(&[]);
        let new = CaptureKeySettings {
            region: Some("Ctrl+Shift+4".into()),
            window: None,
            ..CaptureKeySettings::default()
        };
        keys.apply(&new, Available::ALL);
        press.press("PrintScreen");
        press.press("Alt+PrintScreen");
        press.press("Ctrl+Shift+4");
        assert_eq!(keys.pressed(), [CommandId::CaptureRegion]);
    }

    #[test]
    fn the_keys_for_recordings_arrive_also_when_nothing_is_recorded() {
        let (mut keys, press) = start(&[]);
        let new = CaptureKeySettings {
            video: Some("Ctrl+1".into()),
            audio: Some("Ctrl+2".into()),
            audio_now: Some("Ctrl+3".into()),
            stop_recording: Some("Ctrl+4".into()),
            ..CaptureKeySettings::default()
        };
        keys.apply(&new, Available::ALL);
        for key in ["Ctrl+1", "Ctrl+2", "Ctrl+3", "Ctrl+4"] {
            press.press(key);
        }
        use CommandId::*;
        assert_eq!(
            keys.pressed(),
            [CaptureVideo, RecordAudio, ToggleAudio, StopRecording]
        );
        // A system that gives out the keys hears of them too.
        let (ids, offered) = shortcuts(&new, Available::ALL);
        for command in [CaptureVideo, RecordAudio, ToggleAudio, StopRecording] {
            let i = ids.iter().position(|id| *id == command).expect("offered");
            assert_eq!(offered[i].id as usize, i);
            assert!(offered[i].keys.is_some());
        }
    }

    #[test]
    fn a_failed_start_marks_every_key() {
        let start: HotkeyStart = Box::new(|_| Err(anyhow::anyhow!("No keyboard access.")));
        let keys = CaptureKeySettings::default();
        let keys = CaptureKeys::start(Some(start), Arc::new(|| {}), Available::ALL, &keys);
        assert_eq!(
            keys.main_problem().unwrap().problem.as_deref(),
            Some("No keyboard access")
        );
    }
}
