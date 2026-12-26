//! The resident without its windows: settings, keys, flow and the answers to the studio.
mod ai;
mod audio;
pub(crate) mod sign_in;
mod video;
use crate::{recorder::Recorder, save_as::Saver, store::Store};
use anyhow::{Context, Result};
use spyglass_core::{
    log,
    paths::Paths,
    settings::{Settings, SettingsError},
};
use spyglass_platform::{Access, Monitor, ScreenCapture};
use spyglass_ui_model::{
    advice::Advice,
    backend::{HotkeyStart, Services, SnippingKey, Wake},
    commands::{self, Available, CommandId},
    flow::{
        panel_state::{Audio, PanelAction, PanelState, STILL_SAVING},
        runner::Runner,
        work::sentence,
        Behaviour, Effect, Event, Flow, Phase, VideoChoices,
    },
    hooks::{CaptureStore, Extensions, SaveAs},
    hotkeys::{CaptureKeys, KeyFix, SPARE_KEY},
    studio::{self, Question, Status, View},
};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

/// How long one `PauseKeys` lasts.
const PAUSE: Duration = Duration::from_secs(3);

/// What the windows must do.
#[derive(Debug)]
// A few at a time, and `Record` carries the job of the recorder.
#[allow(clippy::large_enum_variant)]
pub enum Task {
    Show(Effect),
    OpenStudio(View),
    OpenLogs,
    OpenHelp,
    Quit,
}

pub struct Session {
    pub flow: Flow,
    pub runner: Runner,
    pub keys: CaptureKeys,
    pub settings: Settings,
    pub available: Available,
    pub has_tray: bool,
    /// The settings file cannot be used, so it must not be written either.
    settings_problem: Option<String>,
    paths: Paths,
    store: Arc<Store>,
    snipping_key: Option<SnippingKey>,
    capture: Arc<dyn ScreenCapture>,
    /// The keys come back at this moment, when the studio stopped asking for them.
    paused_until: Option<Instant>,
    note: Option<String>,
    note_is_bad: bool,
    /// Of the last capture, and as they are in the log.
    monitors: Vec<Monitor>,
    logged_monitors: Vec<Monitor>,
    wake: Wake,
    /// The program that records videos, when it is there.
    recorder_program: Option<std::path::PathBuf>,
    patience: crate::recorder::Patience,
    recorder: Option<Recorder>,
    /// The answer of the recorder about the webcams, for the window before a video.
    cameras: Option<std::sync::mpsc::Receiver<Vec<spyglass_core::video::Camera>>>,
    audio: Option<audio::Running>,
    /// Why the last audio recording did not start or ended early.
    audio_problem: Option<String>,
    /// How it ended, until the panel can say it.
    audio_result: Option<Result<Audio, (&'static str, String)>>,
    audio_result_waits: bool,
    sign_in: sign_in::SignIn,
    /// Counts what can change the panel. The news of an audio recording come often and do not.
    pub changes: u64,
    ai: ai::Ai,
}

impl Session {
    pub fn new(paths: Paths, services: &Services, wake: Wake) -> Self {
        let (settings, settings_problem) = load(&paths);
        let store = Arc::new(Store::new(
            paths.clone(),
            settings.clone(),
            services.utc_offset_minutes,
        ));
        let available = Available {
            screen_capture: services.capture.access() != Access::Unavailable,
            only_picks: services.capture.only_picks(),
            never_on_top: services.native.as_ref().is_some_and(|n| !n.stays_on_top()),
            window_list: services.windows.is_some(),
            text_recognition: services.text.is_some(),
            save_as: services.save_dialog.is_some(),
            ..studio::WINDOWS
        };
        let kept: Arc<dyn CaptureStore> = store.clone();
        let save_as = services.save_dialog.clone().map(|ask| -> Arc<dyn SaveAs> {
            let settings = store.shared_settings();
            Arc::new(Saver::new(ask, paths.clone(), settings, kept.clone()))
        });
        let extensions = Extensions {
            store: Some(kept),
            save_as,
        };
        let mut flow = Flow::new(behaviour(&settings, available));
        flow.last_region = store.memory().last_region();
        flow.video = VideoChoices::from(&settings);
        Self {
            flow,
            runner: Runner::new(services, &extensions, wake.clone()),
            wake,
            recorder_program: None,
            patience: Default::default(),
            recorder: None,
            cameras: None,
            audio: None,
            audio_problem: None,
            audio_result: None,
            audio_result_waits: false,
            sign_in: Default::default(),
            changes: 0,
            ai: Default::default(),
            keys: CaptureKeys::default(),
            settings,
            available,
            has_tray: false,
            settings_problem,
            paths,
            store,
            snipping_key: services.snipping_key,
            capture: services.capture.clone(),
            paused_until: None,
            note: None,
            note_is_bad: false,
            monitors: Vec::new(),
            logged_monitors: Vec::new(),
        }
    }

    /// Brings the keys back when the pause is over. Returns when to look again.
    pub fn watch_pause(&mut self, now: Instant) -> Option<Duration> {
        let left = self.paused_until?.saturating_duration_since(now);
        if left.is_zero() {
            self.resume_keys();
            return None;
        }
        Some(left)
    }

    fn resume_keys(&mut self) {
        self.paused_until = None;
        self.keys.resume();
    }

    pub fn remove_leftovers(&self) {
        self.store.remove_leftovers();
    }

    /// Registers the capture keys. Call it when the event loop runs.
    pub fn start_keys(&mut self, start: Option<HotkeyStart>, wake: Wake) {
        self.keys = CaptureKeys::start(start, wake, self.available, &self.settings.keys);
        for binding in self.keys.bindings.iter().filter(|b| b.problem.is_some()) {
            log::note("A capture key does not work, for:", &[]);
            log::note(commands::get(binding.command).name, &[]);
        }
    }

    /// The message at start-up, if something needs attention.
    pub fn start_up_message(&mut self) {
        if let Some(problem) = &self.settings_problem {
            self.flow
                .notice("Your settings are not in use", problem.clone());
        } else if let Some(binding) = self.keys.main_problem() {
            let state = PanelState::key_problem(binding, self.snipping_tool_has_key());
            self.flow.show(state);
        } else if let Some(advice) = self.advice().filter(|a| a.is_urgent()) {
            self.flow.show(PanelState::advice(advice));
        }
    }

    /// The most important limit of this system that the user should know.
    pub fn advice(&self) -> Option<Advice> {
        match self.capture.access() {
            Access::Unavailable => Some(Advice::NoCapture),
            Access::Missing => Some(Advice::AllowCapture),
            Access::Granted | Access::AsksUser => self.keys.advice(),
        }
    }

    /// Results of finished work and pressed keys.
    pub fn news(&mut self) -> Vec<Task> {
        let mut tasks = Vec::new();
        for event in self.runner.poll() {
            tasks.extend(self.handle(event));
        }
        for command in self.keys.pressed() {
            tasks.extend(self.run(command));
        }
        tasks.extend(self.cameras_found());
        let now = Instant::now();
        tasks.extend(self.watch_recording(now).0);
        tasks.extend(self.watch_audio(now).0);
        self.ai_news();
        tasks
    }

    pub fn run(&mut self, command: CommandId) -> Vec<Task> {
        if command == CommandId::Quit {
            // Recordings are stopped and saved first. Their ends ask to quit again.
            let audio = self.stop_audio_to_quit();
            if let Some(effects) = self.flow.stop_to_quit() {
                return self.start(effects);
            }
            if audio {
                return Vec::new();
            }
            return match self.flow.may_quit() {
                Ok(()) => vec![Task::Quit],
                Err(effects) => self.start(effects),
            };
        }
        if let Some(tasks) = self.audio_command(command) {
            return tasks;
        }
        if command == CommandId::OpenHelp {
            return vec![Task::OpenHelp];
        }
        if command == CommandId::OpenLogFolder {
            return vec![Task::OpenLogs];
        }
        if matches!(command, CommandId::Edit | CommandId::Share)
            && self.flow.current().is_some_and(|c| c.file.is_none())
        {
            if let Some(panel) = &mut self.flow.panel {
                panel.message = Some(Ok(STILL_SAVING.into()));
            }
            return Vec::new();
        }
        // A recording that was just saved: the panel is about it.
        let panel = self.flow.panel.as_ref().filter(|_| self.flow.panel_visible);
        let file = match panel.and_then(|p| p.file()) {
            Some(file) if command == CommandId::Edit => Some(file),
            _ => self.flow.current().and_then(|c| c.file.as_deref()),
        };
        match View::of(command, file) {
            Some(view) => vec![Task::OpenStudio(view)],
            None => self.handle(Event::Run(command)),
        }
    }

    pub fn handle(&mut self, event: Event) -> Vec<Task> {
        match &event {
            Event::Frozen(Ok(frozen)) => self.monitors = frozen.monitors.clone(),
            Event::Saved { result: Ok(_), .. } => {
                self.log_screens();
                log::note("A capture was saved", &[]);
            }
            _ => {}
        }
        let before = self.flow.last_region;
        let effects = self.flow.handle(event);
        let new = self
            .flow
            .last_region
            .filter(|_| self.flow.last_region != before);
        if let Some(area) = new {
            // Off the UI thread: the capture itself matters more.
            let store = self.store.clone();
            std::thread::spawn(move || {
                if let Err(e) = store.memory().set_last_region(area) {
                    eprintln!("The last area could not be saved: {e}");
                    log::failed("Saving the last area", e);
                }
            });
        }
        let tasks = self.start(effects);
        self.changes += 1;
        self.show_audio_result();
        self.show_ai_notice();
        tasks
    }

    /// A video runs or is about to.
    fn films(&self) -> bool {
        matches!(
            self.flow.phase,
            Phase::Recording(_) | Phase::CountingVideo(_)
        )
    }

    fn start(&mut self, effects: Vec<Effect>) -> Vec<Task> {
        let mut tasks = Vec::new();
        for effect in effects {
            match effect {
                Effect::PrepareRecording(target) => tasks.extend(self.start_recorder(&target)),
                Effect::ListCameras => tasks.extend(self.list_cameras()),
                Effect::RememberVideo(choices) => self.remember_video(&choices),
                Effect::Record(request) => {
                    if let Some(recorder) = &mut self.recorder {
                        recorder.send(&request);
                    }
                }
                Effect::QuitNow => tasks.extend(self.run(CommandId::Quit)),
                effect => tasks.extend(self.runner.run(effect).map(Task::Show)),
            }
        }
        // The tray and the menus offer "Stop recording" only while one runs.
        self.available.recording_now = self.flow.recording().is_some();
        // It also lives through the countdown.
        if !self.films() {
            self.recorder = None;
        }
        tasks
    }

    /// Only after a capture, because the moment between the key and the overlay is too precious.
    fn log_screens(&mut self) {
        if self.monitors == self.logged_monitors {
            return;
        }
        for m in &self.monitors {
            let (a, percent) = (m.area, (m.scale * 100.0).round() as i64);
            let main = i64::from(m.primary);
            let size = [a.x.into(), a.y.into(), a.width.into(), a.height.into()];
            log::note(
                "Screen (x, y, width, height, percent, main):",
                &[&size[..], &[percent, main]].concat(),
            );
        }
        self.logged_monitors = self.monitors.clone();
    }

    pub fn open_logs(&self) -> Result<()> {
        let folder = self.paths.logs();
        std::fs::create_dir_all(&folder).context("The folder cannot be made")?;
        spyglass_platform::open_folder(&folder)
    }

    pub fn panel_action(&mut self, action: PanelAction) -> Vec<Task> {
        match action {
            PanelAction::Run(command) => self.run(command),
            PanelAction::Close => {
                self.close_ai_notice();
                self.handle(Event::PanelClosed)
            }
            PanelAction::Notice(button) => self.ai_button(button),
            PanelAction::Fix(fix @ (KeyFix::AllowCapture | KeyFix::ChooseInSystem)) => {
                let before = self.flow.panel_shows;
                self.fix_keys(fix);
                match &self.note {
                    // The window of the system must not hide behind the panel.
                    None => return self.handle(Event::PanelClosed),
                    Some(note) if before == self.flow.panel_shows => {
                        let note = note.clone();
                        self.flow.notice("That did not work", note);
                    }
                    Some(_) => {}
                }
                Vec::new()
            }
            PanelAction::Fix(fix) => {
                self.fix_keys(fix);
                match self.keys.main_problem() {
                    Some(binding) => {
                        let state = PanelState::key_problem(binding, self.snipping_tool_has_key());
                        self.flow.show(state);
                    }
                    None => {
                        let note = self.note.clone().unwrap_or_default();
                        self.flow.good_news("The capture key works", note);
                    }
                }
                Vec::new()
            }
        }
    }

    pub fn fix_keys(&mut self, fix: KeyFix) {
        let region = CommandId::CaptureRegion;
        // These open a window of the system, so there is nothing to report yet.
        let asked = |result: Result<(), String>| result.err().map(|why| format!("{why}."));
        let result = match fix {
            KeyFix::AllowCapture => {
                self.note_is_bad = true;
                self.note = asked(self.capture.request_access().map_err(sentence));
                return;
            }
            KeyFix::ChooseInSystem => {
                self.note_is_bad = true;
                self.note = asked(self.keys.choose_in_system());
                return;
            }
            KeyFix::TryAgain => {
                self.keys.try_again();
                Ok(())
            }
            KeyFix::UseSpare => self
                .keys
                .use_key(region, SPARE_KEY)
                .and_then(|()| self.remember_key().map_err(sentence)),
            KeyFix::TakeFromSnippingTool => match self.snipping_key {
                Some(key) => {
                    let done = (key.turn_off)().map_err(sentence);
                    self.keys.try_again();
                    done
                }
                None => Ok(()),
            },
        };
        let works = self
            .keys
            .working_key(region)
            .map(spyglass_ui_model::commands::key_text);
        self.note_is_bad =
            result.is_err() || (works.is_none() && fix != KeyFix::TakeFromSnippingTool);
        self.note = Some(match (result, works) {
            (Err(why), _) => format!("{why}."),
            (Ok(()), Some(key)) => format!("Press {key} to capture."),
            (Ok(()), None) if fix == KeyFix::TakeFromSnippingTool => {
                "Windows gives the key to Spyglass after you sign out and in again.".into()
            }
            (Ok(()), None) => "The key is still in use by another program.".into(),
        });
    }

    fn remember_key(&mut self) -> Result<()> {
        self.settings.keys.region = Some(SPARE_KEY.into());
        // Only the key: the studio may have changed the rest of the file.
        let key = |s: &mut Settings| s.keys.region = Some(SPARE_KEY.into());
        Settings::change_soon(&self.paths.settings_file(), key)
            .context("The key works until you quit, but it was not saved")?;
        Ok(())
    }

    fn snipping_tool_has_key(&self) -> bool {
        let main = self
            .keys
            .main_problem()
            .is_some_and(|b| b.keys == "PrintScreen");
        main && self
            .snipping_key
            .is_some_and(|k| (k.is_on)().unwrap_or(false))
    }

    pub fn reload_settings(&mut self) {
        self.resume_keys();
        let (settings, problem) = load(&self.paths);
        self.settings_problem = problem;
        self.store.set_settings(settings.clone());
        self.flow.behaviour = behaviour(&settings, self.available);
        self.flow.video = VideoChoices::from(&settings);
        if settings.keys != self.settings.keys {
            self.keys.apply(&settings.keys, self.available);
        }
        self.settings = settings;
        self.rewatch();
        self.note = None;
        self.apply_sign_in(false);
    }

    /// Answers the studio. Some questions also start something.
    pub fn answer(&mut self, question: Question) -> (Status, Vec<Task>) {
        let tasks = match question {
            Question::Run(command) => self.run(command),
            Question::Status => Vec::new(),
            Question::FixKeys(fix) => {
                self.fix_keys(fix);
                Vec::new()
            }
            Question::ReloadSettings => {
                self.reload_settings();
                Vec::new()
            }
            Question::PauseKeys => {
                self.paused_until = Some(Instant::now() + PAUSE);
                self.keys.pause();
                // A press can be on its way.
                self.news()
            }
            Question::ResumeKeys => {
                self.resume_keys();
                Vec::new()
            }
            Question::StartAudio => {
                self.reload_settings();
                let tasks = self.start_audio();
                self.say_audio_problem();
                tasks
            }
        };
        let status = Status {
            keys: self.keys.bindings.clone(),
            available: self.available,
            snipping_tool_has_key: self.snipping_tool_has_key(),
            has_capture: self.flow.current().is_some(),
            has_tray: self.has_tray,
            advice: self.advice(),
            system_decides_keys: self.keys.system_decides(),
            recorded: self.keys.take_recorded(),
            note_is_bad: match self.note {
                Some(_) => self.note_is_bad,
                None => self.settings_problem.is_some(),
            },
            note: self.note.clone().or(self.settings_problem.clone()),
            audio: self.audio().map(|a| a.now.clone()),
            audio_problem: self.audio_problem.clone(),
            start_with_system_problem: self.sign_in.problem.clone(),
        };
        (status, tasks)
    }
}

fn load(paths: &Paths) -> (Settings, Option<String>) {
    match Settings::load(&paths.settings_file()) {
        Ok(settings) => (settings, None),
        Err(e @ SettingsError::CannotSave { .. })
        | Err(e @ SettingsError::Newer { .. })
        | Err(e @ SettingsError::Unreadable { .. }) => {
            log::failed("Reading the settings", format!("{e:?}"));
            (Settings::default(), Some(e.to_string()))
        }
    }
}

fn behaviour(settings: &Settings, available: Available) -> Behaviour {
    Behaviour {
        saves: true,
        copies: settings.copy_after_capture,
        shows_panel: settings.show_panel,
        include_cursor: settings.include_cursor,
        only_picks: available.only_picks,
    }
}

#[cfg(test)]
mod limits;
#[cfg(test)]
mod tests;
