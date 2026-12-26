//! The tray icon and its menu, built from the command list.
use anyhow::Result;
use spyglass_ui_model::{
    commands::{self, Available, CommandId, Group},
    hotkeys::CaptureKeys,
};

/// One line of the menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Line {
    Command(CommandId, String),
    /// "Start with Windows", with a check mark when that is so.
    StartWithSystem(bool),
    Separator,
}

/// What the user did with the tray.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    Run(CommandId),
    StartWithSystem,
    /// The pointer came over the icon, so the menu may open soon.
    Near,
}

const NAME: &str = "Spyglass Capture";
const START_ID: &str = "start-with-system";
const START_LABEL: &str = "Start with Windows";

/// What changes the menu.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct State {
    pub has_capture: bool,
    /// Whether the audio recording that runs is paused.
    pub audio_paused: Option<bool>,
    /// Whether Spyglass starts at sign-in. `None`: that cannot be chosen.
    pub starts: Option<bool>,
}

pub fn tooltip(state: State) -> &'static str {
    match state.audio_paused {
        None => NAME,
        Some(false) => "Spyglass Capture: audio is being recorded",
        Some(true) => "Spyglass Capture: the audio recording is paused",
    }
}

pub fn lines(available: Available, keys: &CaptureKeys, state: State) -> Vec<Line> {
    let key = |id| keys.working_key(id).map(commands::key_text);
    let with = |c: &commands::Command, key: Option<String>| {
        let text = key.map_or(c.label.to_owned(), |k| with_key(c.label, &k));
        Line::Command(c.id, text)
    };
    let line = |c: &commands::Command| with(c, key(c.id));
    // While recording, stopping comes first.
    let mut lines = Vec::new();
    if available.recording_now {
        lines.push(line(commands::get(CommandId::StopRecording)));
    }
    if let Some(paused) = state.audio_paused {
        // The key that stops a video stops audio when no video runs.
        let stops = (!available.recording_now)
            .then(|| key(CommandId::StopRecording))
            .flatten()
            .or_else(|| key(CommandId::ToggleAudio));
        lines.push(with(commands::get(CommandId::StopAudio), stops));
        let other = match paused {
            true => CommandId::ResumeAudio,
            false => CommandId::PauseAudio,
        };
        lines.push(line(commands::get(other)));
    }
    if !lines.is_empty() {
        lines.push(Line::Separator);
    }
    lines.extend(commands::in_group(Group::Capture, available).map(line));
    lines.push(Line::Separator);
    let app = |c: &&commands::Command| match c.id {
        CommandId::ShowPanel => state.has_capture,
        // At the top while recording. Starting at once is for keys and search.
        CommandId::StopRecording
        | CommandId::ToggleAudio
        | CommandId::StopAudio
        | CommandId::PauseAudio
        | CommandId::ResumeAudio => false,
        _ => true,
    };
    let (quit, rest): (Vec<_>, Vec<_>) = commands::in_group(Group::App, available)
        .filter(app)
        .partition(|c| c.id == CommandId::Quit);
    lines.extend(rest.into_iter().map(line));
    lines.extend(commands::in_group(Group::Help, available).map(line));
    lines.extend(state.starts.map(Line::StartWithSystem));
    lines.push(Line::Separator);
    lines.extend(quit.into_iter().map(line));
    lines
}

/// Windows puts the text after a tab at the right side of the menu. Other systems show it as it is.
fn with_key(label: &str, key: &str) -> String {
    if cfg!(windows) {
        format!("{label}\t{key}")
    } else {
        format!("{label} ({key})")
    }
}

#[cfg(windows)]
pub use system::Tray;

#[cfg(windows)]
mod system {
    use super::*;
    use spyglass_ui_model::icons::app_icon_rgba;
    use std::sync::Arc;
    use tray_icon::{
        menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem},
        Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
    };

    pub struct Tray {
        icon: TrayIcon,
        lines: Vec<Line>,
        tooltip: &'static str,
    }

    impl Tray {
        /// Call it on the thread that runs the event loop. `on_press` may run on any thread. A
        /// taskbar that is not there yet gets the icon when Explorer says that it made one.
        pub fn new(
            lines: Vec<Line>,
            on_press: impl Fn(Press) + Send + Sync + 'static,
        ) -> Result<Self> {
            let send = Arc::new(on_press);
            let from_menu = send.clone();
            MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
                if event.id.as_ref() == START_ID {
                    from_menu(Press::StartWithSystem);
                } else if let Some(command) = commands::by_name(event.id.as_ref()) {
                    from_menu(Press::Run(command.id));
                }
            })));
            TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| match event {
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                } => send(Press::Run(CommandId::OpenHome)),
                TrayIconEvent::Enter { .. } => send(Press::Near),
                _ => {}
            }));
            // The icon of the program file. Test programs have none, so they draw it.
            let picture = Icon::from_resource(1, Some((32, 32)))
                .or_else(|_| Icon::from_rgba(app_icon_rgba(32), 32, 32))?;
            let icon = TrayIconBuilder::new()
                .with_tooltip(NAME)
                .with_icon(picture)
                .with_menu(Box::new(menu(&lines)?))
                .with_menu_on_left_click(false)
                .build()?;
            Ok(Self {
                icon,
                lines,
                tooltip: NAME,
            })
        }

        /// Whether the taskbar has the icon.
        pub fn shows(&self) -> bool {
            self.icon.rect().is_some()
        }

        /// Replaces the menu and the tooltip when something changed.
        pub fn update(&mut self, lines: Vec<Line>, tooltip: &'static str) {
            if tooltip != self.tooltip && self.icon.set_tooltip(Some(tooltip)).is_ok() {
                self.tooltip = tooltip;
            }
            if lines == self.lines {
                return;
            }
            if let Ok(menu) = menu(&lines) {
                self.icon.set_menu(Some(Box::new(menu)));
                self.lines = lines;
            }
        }

        /// The next `update` builds the menu again: a click changes a check mark by itself.
        pub fn forget(&mut self) {
            self.lines.clear();
        }
    }

    fn menu(lines: &[Line]) -> Result<Menu> {
        let menu = Menu::new();
        for line in lines {
            match line {
                Line::Command(id, text) => {
                    let name = commands::get(*id).name;
                    menu.append(&MenuItem::with_id(name, text, true, None))?;
                }
                Line::StartWithSystem(on) => {
                    let item = CheckMenuItem::with_id(START_ID, START_LABEL, true, *on, None);
                    menu.append(&item)?;
                }
                Line::Separator => menu.append(&PredefinedMenuItem::separator())?,
            }
        }
        Ok(menu)
    }
}

/// Linux and macOS follow with their backends. The home window covers everything until then.
#[cfg(not(windows))]
pub struct Tray;

#[cfg(not(windows))]
impl Tray {
    pub fn new(
        _lines: Vec<Line>,
        _on_press: impl Fn(Press) + Send + Sync + 'static,
    ) -> Result<Self> {
        anyhow::bail!("The tray is not available on this system yet")
    }
    pub fn shows(&self) -> bool {
        true
    }
    pub fn update(&mut self, _lines: Vec<Line>, _tooltip: &'static str) {}
    pub fn forget(&mut self) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(lines: Vec<Line>) -> Vec<Option<CommandId>> {
        let id = |line| match line {
            Line::Command(id, _) => Some(id),
            _ => None,
        };
        lines.into_iter().map(id).collect()
    }

    #[test]
    fn menu_follows_the_command_list() {
        let available = Available {
            screen_capture: true,
            ..Available::default()
        };
        let keys = CaptureKeys::default();
        use CommandId::*;
        assert_eq!(
            ids(lines(available, &keys, State::default())),
            [
                Some(CaptureRegion),
                Some(CaptureFullScreen),
                Some(CaptureLastRegion),
                Some(CaptureAllScreens),
                Some(CaptureDelayed),
                None,
                Some(OpenHome),
                Some(OpenHelp),
                Some(OpenLogFolder),
                None,
                Some(Quit)
            ]
        );
        let busy = Available {
            recording_now: true,
            ..Available::ALL
        };
        let busy = ids(lines(busy, &keys, State::default()));
        assert_eq!(busy[..2], [Some(StopRecording), None]);
        assert!(busy.contains(&Some(CaptureVideo)));
        let state = State {
            has_capture: true,
            starts: Some(true),
            ..State::default()
        };
        let all = lines(Available::ALL, &keys, state);
        assert!(all.contains(&Line::StartWithSystem(true)));
        let all = ids(all);
        assert!(all.contains(&Some(ShowPanel)) && all.contains(&Some(OpenSettings)));
        assert!(all.contains(&Some(RecordAudio)));
        for hidden in [Copy, ToggleAudio, StopAudio, PauseAudio, ResumeAudio] {
            assert!(!all.contains(&Some(hidden)), "{hidden:?}");
        }
    }

    #[test]
    fn an_audio_recording_is_stopped_and_paused_at_the_top() {
        let audio = Available {
            audio_now: true,
            ..Available::ALL
        };
        let keys = CaptureKeys::default();
        use CommandId::*;
        for (paused, other) in [(false, PauseAudio), (true, ResumeAudio)] {
            let state = State {
                audio_paused: Some(paused),
                ..State::default()
            };
            let top = ids(lines(audio, &keys, state));
            assert_eq!(top[..3], [Some(StopAudio), Some(other), None]);
            assert_eq!(top.iter().filter(|c| **c == Some(other)).count(), 1);
            assert!(tooltip(state).contains("audio"));
        }
    }
}
