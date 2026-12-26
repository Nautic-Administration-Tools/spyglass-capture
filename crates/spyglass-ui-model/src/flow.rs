//! The main flow as a state machine: freeze, choose, save, copy, next-step panel.
//! It holds no windows and starts no work. `handle` returns the effects, and the shell runs them.
mod messages;
pub mod panel_state;
pub mod runner;
mod setup;
#[cfg(test)]
mod tests;
mod unsaved;
mod video;
pub mod work;

use crate::{
    advice::Advice,
    commands::CommandId,
    hooks::Capture,
    selection::{Choice, Mode, Source},
};
pub use messages::{BarAction, Effect, Event, NoCapture, VideoTarget};
use panel_state::{Content, PanelState, Step};
pub use setup::{is_standard, SetupAction, VideoChoices, VideoSetup};
use spyglass_core::Rect;
use spyglass_platform::{Frame, Monitor, WindowInfo};
use std::sync::Arc;
use unsaved::Unsaved;
pub use video::Recording;

/// The frozen desktop with everything the overlay needs.
#[derive(Clone, Debug)]
pub struct Frozen {
    pub frame: Frame,
    pub monitors: Vec<Monitor>,
    /// Front to back. Empty when the system cannot list windows.
    pub windows: Vec<WindowInfo>,
}

#[derive(Clone, Debug, Default)]
pub enum Phase {
    #[default]
    Idle,
    Freezing(Mode),
    /// The user picks in a window of the system. This can take minutes, or never end.
    Picking,
    Choosing(Arc<Frozen>),
    /// Freezes the screen for an area that is already known, so no overlay opens.
    Taking(Direct),
    /// A delayed capture waits, so the user can open a menu.
    Counting,
    /// The window with the choices for a video.
    SettingUpVideo(Box<VideoSetup>),
    /// The countdown before a video.
    CountingVideo(Box<VideoTarget>),
    Recording(Box<Recording>),
}

/// A capture without a choice by the user.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direct {
    LastRegion,
    AllScreens,
}

/// What happens after a capture, from the settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Behaviour {
    /// Whether a store exists. Without one the panel must not claim that a file was saved.
    pub saves: bool,
    pub copies: bool,
    /// Without the panel, problems still show.
    pub shows_panel: bool,
    pub include_cursor: bool,
    /// See `ScreenCapture::only_picks`.
    pub only_picks: bool,
}

impl Default for Behaviour {
    fn default() -> Self {
        Self {
            saves: true,
            copies: true,
            shows_panel: true,
            include_cursor: false,
            only_picks: false,
        }
    }
}

#[derive(Debug, Default)]
pub struct Flow {
    pub phase: Phase,
    /// The last result. It stays here after the panel fades, so it can be shown again.
    pub panel: Option<PanelState>,
    pub panel_visible: bool,
    /// Counts how often the panel was shown, so the view restarts its timer.
    pub panel_shows: u64,
    pub behaviour: Behaviour,
    /// The remembered choices for videos, from the settings.
    pub video: VideoChoices,
    /// The shell keeps it for the next start.
    pub last_region: Option<Rect>,
    /// Captures that are on no disk yet, so that nothing is lost when another one follows.
    unsaved: Vec<Unsaved>,
    /// The user knows that quitting loses a capture.
    quit_warned: bool,
    /// Captures with an open "Save as" dialog.
    asking: Vec<u64>,
    next_id: u64,
}

pub fn mode_of(command: CommandId) -> Option<Mode> {
    Some(match command {
        CommandId::CaptureRegion => Mode::Region,
        CommandId::CaptureWindow => Mode::Window,
        CommandId::CaptureFullScreen => Mode::FullScreen,
        CommandId::CaptureText => Mode::Text,
        CommandId::CaptureVideo => Mode::Video,
        _ => return None,
    })
}

impl Flow {
    pub fn new(behaviour: Behaviour) -> Self {
        Self {
            behaviour,
            next_id: 1,
            ..Self::default()
        }
    }

    pub fn is_idle(&self) -> bool {
        matches!(self.phase, Phase::Idle)
    }

    /// The capture the panel shows. `None` for a message without an image.
    pub fn current(&self) -> Option<&Capture> {
        self.panel.as_ref().and_then(PanelState::capture)
    }

    pub fn handle(&mut self, event: Event) -> Vec<Effect> {
        match event {
            Event::Run(command) => self.run(command),
            Event::Frozen(result) => self.frozen(result),
            Event::Picked { mode, result } => {
                if !matches!(self.phase, Phase::Picking) {
                    return Vec::new();
                }
                self.phase = Phase::Idle;
                match result {
                    Ok(capture) if mode == Mode::Text => self.captured_text(capture),
                    Ok(capture) => self.captured(capture),
                    Err(why) => self.no_capture(why),
                }
            }
            Event::Chosen(choice) => {
                let Phase::Choosing(frozen) = std::mem::take(&mut self.phase) else {
                    return Vec::new();
                };
                if choice.mode == Mode::Video {
                    return self.count_down_video(choice, &frozen.monitors);
                }
                // A window chosen while selecting a region counts: the user wants the same part again.
                if choice.mode == Mode::Region && choice.source != Source::AllScreens {
                    self.last_region = Some(choice.area);
                }
                vec![Effect::HideOverlay, self.cut(frozen, choice)]
            }
            Event::Cancelled => match std::mem::take(&mut self.phase) {
                Phase::Counting => vec![Effect::StopCountdown],
                Phase::CountingVideo(_) => Self::call_off_video(),
                // Nothing was opened or changed yet.
                Phase::SettingUpVideo(_) => Vec::new(),
                // Escape does not end a recording.
                phase @ Phase::Recording(_) => {
                    self.phase = phase;
                    Vec::new()
                }
                _ => vec![Effect::HideOverlay],
            },
            Event::CountedDown => match self.phase {
                Phase::Counting => self.start(Mode::Region),
                Phase::CountingVideo(_) => self.begin_recording(),
                _ => vec![Effect::StopCountdown],
            },
            Event::Cut {
                mode: Mode::Text,
                result: Ok(capture),
            } => self.captured_text(capture),
            Event::Cut {
                result: Ok(capture),
                ..
            } => self.captured(capture),
            Event::Cut {
                result: Err(why), ..
            } => {
                self.notice(
                    "Nothing was captured",
                    format!("{why}. Press the capture key to try again."),
                );
                Vec::new()
            }
            Event::Saved { id, result } => {
                self.saved(id, result);
                Vec::new()
            }
            Event::Copied { id, result } => {
                if let Some(panel) = self.panel_for(id) {
                    panel.clipboard = result.into();
                    if panel.clipboard.failed().is_some() {
                        self.show_panel();
                    }
                }
                Vec::new()
            }
            Event::TextRead { id, result } => self.text_read(id, result),
            Event::SavedAs { id, result } => {
                self.saved_as(id, result);
                Vec::new()
            }
            Event::PinReady(Ok(capture)) => vec![Effect::ShowPin(capture)],
            Event::PinReady(Err(why)) => {
                self.notice("The capture could not be pinned", format!("{why}."));
                Vec::new()
            }
            Event::Bar(action) => self.bar(action),
            Event::Setup(action) => self.set_up(action),
            Event::Cameras(found) => {
                if let Phase::SettingUpVideo(setup) = &mut self.phase {
                    setup.found(found);
                }
                Vec::new()
            }
            Event::Recorder(report) => self.recorder(report),
            Event::RecorderLost { kept } => self.recorder_lost(kept),
            Event::Interrupted => self.stop_recording(),
            Event::FileProblem(why) => {
                self.notice("The file could not be opened", format!("{why}."));
                Vec::new()
            }
            Event::PanelClosed => {
                self.panel_visible = false;
                self.free_pixels();
                Vec::new()
            }
        }
    }

    fn run(&mut self, command: CommandId) -> Vec<Effect> {
        if let Some(effects) = self.run_around_video(command) {
            return effects;
        }
        if let Some(mode) = mode_of(command) {
            return self.start(mode);
        }
        match command {
            CommandId::CaptureLastRegion if self.last_region.is_some() => {
                self.take(Direct::LastRegion)
            }
            // Nothing to repeat yet, so let the user choose it.
            CommandId::CaptureLastRegion => self.start(Mode::Region),
            CommandId::CaptureAllScreens => self.take(Direct::AllScreens),
            CommandId::CaptureDelayed => self.count_down(),
            CommandId::Copy if self.result_file().is_some() => self.copy_file(),
            CommandId::Copy => {
                let Some(panel) = &mut self.panel else {
                    return Vec::new();
                };
                panel.clipboard = Step::Working;
                match &panel.content {
                    Content::Image(capture) => vec![Effect::CopyImage(capture.clone())],
                    Content::Text {
                        capture,
                        text: Some(text),
                    } => {
                        vec![Effect::CopyText {
                            id: capture.id,
                            text: text.clone(),
                        }]
                    }
                    _ => Vec::new(),
                }
            }
            CommandId::SaveAs => self.save_as(),
            CommandId::Pin => self
                .current()
                .cloned()
                .map(Effect::PreparePin)
                .into_iter()
                .collect(),
            CommandId::ShowPanel if self.panel.is_some() => {
                self.show_panel();
                Vec::new()
            }
            _ => Vec::new(),
        }
    }

    fn start(&mut self, mode: Mode) -> Vec<Effect> {
        match &mut self.phase {
            Phase::Idle => vec![self.look(mode)],
            // Its window is open. A second one would only confuse.
            Phase::Picking => Vec::new(),
            // The key again, or the key of another mode: switch instead of starting over.
            Phase::Freezing(current) => {
                *current = mode;
                Vec::new()
            }
            Phase::Choosing(_) => vec![Effect::SwitchMode(mode)],
            // The picture is on its way and will be saved in a moment.
            Phase::Taking(_) => Vec::new(),
            Phase::Counting => self.after_countdown(|flow| flow.look(mode)),
            // `run_around_video` answers these.
            Phase::SettingUpVideo(_) | Phase::CountingVideo(_) | Phase::Recording(_) => Vec::new(),
        }
    }

    /// The same command again cancels.
    fn count_down(&mut self) -> Vec<Effect> {
        if matches!(self.phase, Phase::Picking) {
            return Vec::new();
        }
        match std::mem::replace(&mut self.phase, Phase::Counting) {
            Phase::Counting => {
                self.phase = Phase::Idle;
                vec![Effect::StopCountdown]
            }
            Phase::Choosing(_) => vec![Effect::HideOverlay, Effect::StartCountdown],
            // A picture that is on its way comes too early and is dropped.
            Phase::Idle
            | Phase::Freezing(_)
            | Phase::Picking
            | Phase::Taking(_)
            | Phase::SettingUpVideo(_)
            | Phase::CountingVideo(_)
            | Phase::Recording(_) => {
                self.panel_visible = false;
                self.free_pixels();
                vec![Effect::StartCountdown]
            }
        }
    }

    fn after_countdown(&mut self, look: impl FnOnce(&mut Self) -> Effect) -> Vec<Effect> {
        // The countdown must leave the screen first, as the panel must.
        self.panel_visible = true;
        vec![Effect::StopCountdown, look(self)]
    }

    /// Asks the system for a picture, in the way that it allows.
    fn look(&mut self, mode: Mode) -> Effect {
        if !self.behaviour.only_picks {
            self.phase = Phase::Freezing(mode);
            return self.freeze();
        }
        self.phase = Phase::Picking;
        let id = self.next_id;
        self.next_id += 1;
        let settle = std::mem::take(&mut self.panel_visible);
        self.free_pixels();
        Effect::Pick {
            id,
            mode,
            settle,
            include_cursor: self.behaviour.include_cursor,
        }
    }

    fn freeze(&mut self) -> Effect {
        let settle = std::mem::take(&mut self.panel_visible);
        self.free_pixels();
        Effect::Freeze {
            settle,
            include_cursor: self.behaviour.include_cursor,
        }
    }

    /// Captures at once, from the frozen screen when it is already there.
    fn take(&mut self, direct: Direct) -> Vec<Effect> {
        if self.behaviour.only_picks {
            // Only from the command line: menus do not offer it here.
            return self.start(Mode::Region);
        }
        match std::mem::take(&mut self.phase) {
            Phase::Idle => {
                self.phase = Phase::Taking(direct);
                vec![self.freeze()]
            }
            Phase::Freezing(_) | Phase::Picking | Phase::Taking(_) => {
                self.phase = Phase::Taking(direct);
                Vec::new()
            }
            Phase::Counting => {
                self.phase = Phase::Taking(direct);
                self.after_countdown(Self::freeze)
            }
            phase @ (Phase::SettingUpVideo(_) | Phase::CountingVideo(_) | Phase::Recording(_)) => {
                self.phase = phase;
                Vec::new()
            }
            Phase::Choosing(frozen) => match self.known_area(direct, &frozen) {
                Some(choice) => vec![Effect::HideOverlay, self.cut(frozen, choice)],
                None => {
                    self.phase = Phase::Choosing(frozen);
                    vec![Effect::SwitchMode(Mode::Region)]
                }
            },
        }
    }

    /// `None` when the last region is, also in part, on a monitor that is gone.
    fn known_area(&self, direct: Direct, frozen: &Frozen) -> Option<Choice> {
        let (area, source) = match direct {
            Direct::AllScreens => (frozen.frame.area, Source::AllScreens),
            Direct::LastRegion => {
                let area = self.last_region?;
                let shown = |m: &Monitor| m.area.intersect(&area).is_some();
                frozen.monitors.iter().find(|m| shown(m))?;
                let whole = area.intersect(&frozen.frame.area) == Some(area);
                (whole.then_some(area)?, Source::Region)
            }
        };
        Some(Choice {
            window: None,
            area,
            source,
            mode: Mode::Region,
        })
    }

    fn cut(&mut self, frozen: Arc<Frozen>, choice: Choice) -> Effect {
        let id = self.next_id;
        self.next_id += 1;
        Effect::Cut { id, frozen, choice }
    }

    fn frozen(&mut self, result: Result<Arc<Frozen>, NoCapture>) -> Vec<Effect> {
        let mode = match self.phase {
            Phase::Freezing(mode) => mode,
            Phase::Taking(direct) => {
                let known = result.as_ref().ok();
                let choice = known.and_then(|frozen| self.known_area(direct, frozen));
                if let (Ok(frozen), Some(choice)) = (&result, choice) {
                    self.phase = Phase::Idle;
                    return vec![self.cut(frozen.clone(), choice)];
                }
                Mode::Region
            }
            _ => return Vec::new(),
        };
        match result {
            Ok(frozen) => {
                self.phase = Phase::Choosing(frozen.clone());
                vec![Effect::ShowOverlay { frozen, mode }]
            }
            Err(why) => {
                self.phase = Phase::Idle;
                self.no_capture(why)
            }
        }
    }

    fn no_capture(&mut self, why: NoCapture) -> Vec<Effect> {
        match why {
            NoCapture::Cancelled => {}
            NoCapture::NotAllowed => self.show(PanelState::advice(Advice::AllowCapture)),
            NoCapture::Failed(why) => self.notice(
                "The screen could not be captured",
                format!("{why}. Press the capture key to try again."),
            ),
        }
        Vec::new()
    }

    fn captured(&mut self, capture: Capture) -> Vec<Effect> {
        let Behaviour {
            saves,
            copies,
            shows_panel,
            ..
        } = self.behaviour;
        let step = |on| if on { Step::Working } else { Step::Off };
        // The original goes first. The clipboard does not wait for the encoder.
        let effects = [
            saves.then(|| Effect::Save(capture.clone())),
            copies.then(|| Effect::CopyImage(capture.clone())),
        ];
        let mut effects: Vec<_> = effects.into_iter().flatten().collect();
        if saves {
            // There may be room on the disk again.
            effects.extend(self.save_again());
            self.unsaved.push(Unsaved {
                capture: capture.clone(),
                failed: false,
                trying: true,
            });
        }
        self.panel = Some(PanelState::image(capture, step(saves), step(copies)));
        if shows_panel || !(saves || copies) {
            self.show_panel();
        }
        effects
    }

    /// Starts text recognition instead of an image capture.
    fn captured_text(&mut self, capture: Capture) -> Vec<Effect> {
        self.panel = Some(PanelState::text(capture.clone()));
        self.show_panel();
        vec![Effect::ReadText(capture)]
    }

    fn text_read(&mut self, id: u64, result: Result<String, String>) -> Vec<Effect> {
        let Some(panel) = self.panel_for(id) else {
            return Vec::new();
        };
        let Content::Text { text, .. } = &mut panel.content else {
            return Vec::new();
        };
        match result {
            Ok(found) if !found.trim().is_empty() => {
                *text = Some(found.clone());
                vec![Effect::CopyText { id, text: found }]
            }
            Ok(_) => {
                self.notice(
                    "No text found",
                    "Select a larger area, or an area with sharper text. The clipboard did not change."
                        .into(),
                );
                Vec::new()
            }
            Err(why) => {
                self.notice(
                    "The text could not be read",
                    format!("{why}. The clipboard did not change."),
                );
                Vec::new()
            }
        }
    }

    /// Shows a message that is not about a capture.
    pub fn notice(&mut self, title: &str, body: String) {
        self.show(PanelState::notice(title, body));
    }

    /// A notice that fades like a normal panel.
    pub fn good_news(&mut self, title: &str, body: String) {
        self.show(PanelState {
            good: true,
            ..PanelState::notice(title, body)
        });
    }

    pub fn show(&mut self, state: PanelState) {
        self.panel = Some(state);
        self.show_panel();
    }

    /// A closed panel keeps only the thumbnail, once the file exists. This keeps idle memory low.
    fn free_pixels(&mut self) {
        if let Some(PanelState {
            content: Content::Image(capture),
            save: Step::Done,
            ..
        }) = &mut self.panel
        {
            if capture.file.is_some() {
                capture.image = None;
            }
        }
    }

    fn show_panel(&mut self) {
        self.panel_visible = true;
        self.panel_shows += 1;
    }

    fn panel_for(&mut self, id: u64) -> Option<&mut PanelState> {
        self.panel.as_mut().filter(|p| p.id() == Some(id))
    }
}
