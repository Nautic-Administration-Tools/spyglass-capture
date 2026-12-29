//! The event loop and the windows. It sleeps until a key, a click, a timer or another thread
//! wakes it. Nothing here polls.
mod assistant;
mod audio_bar;
mod events;
mod tray_retry;
mod trouble;
mod video_setup;
mod way_out;
mod windows;

use crate::{
    audio_view::AudioView,
    backend,
    countdown::Countdown,
    overlay::Overlay,
    pins::Pin,
    recording_view::RecordingView,
    screen::Screen,
    session::{Session, Task},
    text::Fonts,
    tray::Tray,
    video_setup::VideoSetupView,
    widgets::{Attention, Control},
};
use anyhow::{bail, Context, Result};
use spyglass_core::{
    log,
    paths::Paths,
    settings::{Settings, Theme},
};
use spyglass_platform::ScreenCapture;
use spyglass_ui_model::{
    backend::{HotkeyStart, NativeWindows, Services, Wake},
    commands::{self, CommandId},
    fade::Fade,
    flow::{panel_state::PanelAction, Phase},
    link::{self, Claim},
    palette::{palette, Palette},
    studio::{Question, Status, View, BACKGROUND, RESIDENT},
};
use std::{
    panic::{catch_unwind, AssertUnwindSafe},
    process::Child,
    sync::{mpsc, Arc, Mutex},
    time::{Duration, Instant},
};
use winit::{
    event_loop::{ActiveEventLoop, EventLoop, EventLoopProxy},
    window::Theme as SystemTheme,
};

const BETWEEN_CAPTURES: Duration = Duration::from_millis(1500);
const ANSWER_TIME: Duration = Duration::from_secs(2);
/// Saving a capture may take this long when the program must end.
const LAST_WORK: Duration = Duration::from_secs(20);

/// Sent to the event loop from other threads.
#[derive(Debug)]
pub enum UserEvent {
    /// A key was pressed, or background work is ready.
    Wake,
    Command(CommandId),
    /// The tray menu line "Start with Windows".
    StartWithSystem,
    /// The pointer is at the tray icon.
    NearTray,
    Question(Question, mpsc::SyncSender<Status>),
    Access(accesskit_winit::Event),
    /// The studio ended with an error, after this time.
    StudioFailed(Duration),
    Assistant(assistant::Event),
}

impl From<accesskit_winit::Event> for UserEvent {
    fn from(event: accesskit_winit::Event) -> Self {
        Self::Access(event)
    }
}

struct PanelWindow {
    screen: Screen,
    controls: Vec<Control<PanelAction>>,
    attention: Attention,
    fade: Fade,
    shows: u64,
    scale: f32,
    hovered: bool,
    pressed: Option<usize>,
    pointer: (f32, f32),
    /// Taken out while drawing.
    fonts: Option<Fonts>,
}

/// Creates everything but shows nothing, for measurements and automated runs.
#[derive(Clone, Copy, Debug)]
pub struct Rehearsal {
    pub ends_after: Duration,
    /// Runs the first capture with fake services at this moment.
    pub captures_at: Option<Duration>,
    /// The next ones follow after `BETWEEN_CAPTURES`. The first is slower: Windows loads parts.
    pub captures_left: u32,
    pub command: CommandId,
    /// Shows the overlay for a moment, without taking the keyboard. Only for small fake screens.
    pub shows: bool,
    /// Finishes each capture. Off for the real screen, so that nothing of it is kept.
    pub keeps: bool,
}

pub struct App {
    session: Session,
    capture: Arc<dyn ScreenCapture>,
    native: Option<Arc<dyn NativeWindows>>,
    hotkeys: Option<HotkeyStart>,
    proxy: EventLoopProxy<UserEvent>,
    wake: Wake,
    first_command: Option<CommandId>,
    tray: Option<Tray>,
    /// Looks again whether the taskbar took the icon.
    tray_retry: tray_retry::Retry,
    overlay: Option<Overlay>,
    /// Exists as long as the overlay.
    way_out: Option<way_out::WayOut>,
    screens: Vec<Screen>,
    /// Made during the capture, with the monitor areas they are for.
    next_screens: (Vec<spyglass_core::Rect>, Vec<Screen>),
    next_fonts: Option<Fonts>,
    panel: Option<PanelWindow>,
    /// The panel must be drawn again, opened or closed.
    panel_is_stale: bool,
    pins: Vec<Pin>,
    countdown: Option<Countdown>,
    /// Exists while the choices for a video are open.
    video_setup: Option<VideoSetupView>,
    /// Exists while a recording runs.
    recording: Option<RecordingView>,
    /// Exists while audio is recorded.
    audio_bar: Option<AudioView>,
    modifiers: winit::keyboard::ModifiersState,
    started: Instant,
    ready: bool,
    rehearsal: Option<Rehearsal>,
    /// While the user waits for the overlay.
    hurry: Option<spyglass_platform::Hurry>,
    /// When the last capture started, for measurements.
    capture_started: Instant,
    trouble: trouble::Trouble,
}

/// Runs until the user quits. `argument` is a command name, `--background`, or nothing.
pub fn start(argument: Option<&str>) -> Result<()> {
    let command = match argument {
        None if spyglass_platform::started_at_sign_in() => None,
        None => Some(CommandId::OpenHome),
        Some(BACKGROUND) => None,
        Some(name) => match commands::by_name(name) {
            Some(command) => Some(command.id),
            None => bail!("Unknown command {name}"),
        },
    };
    let paths = Paths::find()?;
    run(paths, command, backend::system(), None)
}

pub fn run(
    paths: Paths,
    command: Option<CommandId>,
    services: Services,
    rehearsal: Option<Rehearsal>,
) -> Result<()> {
    // Not fatal: winit asks for the same when its event loop starts.
    let _ = spyglass_platform::enable_high_dpi();
    log::start(paths.logs(), RESIDENT);
    let event_loop = EventLoop::<UserEvent>::with_user_event().build()?;
    let proxy = event_loop.create_proxy();

    let question = serde_json::to_string(&command.map_or(Question::Status, Question::Run))?;
    let line = Mutex::new(proxy.clone());
    let claim = link::claim(paths.data(), RESIDENT, &question, move |text| {
        if let Some(answer) = assistant::hear(text, &line) {
            return answer;
        }
        let question = serde_json::from_str(text).ok()?;
        let (reply, answer) = mpsc::sync_channel(1);
        line.lock()
            .ok()?
            .send_event(UserEvent::Question(question, reply))
            .ok()?;
        serde_json::to_string(&answer.recv_timeout(ANSWER_TIME).ok()?).ok()
    })?;
    // The answer means that the running copy took over the command.
    let Claim::First(_first) = claim else {
        return Ok(());
    };
    log::note(concat!("Started version ", env!("CARGO_PKG_VERSION")), &[]);

    let waker = Mutex::new(proxy.clone());
    let wake: Wake = Arc::new(move || {
        if let Ok(proxy) = waker.lock() {
            let _ = proxy.send_event(UserEvent::Wake);
        }
    });
    let tidy_file = paths.tidy_file();
    let mut services = services;
    let mut app = App {
        session: Session::new(paths, &services, wake.clone()),
        hotkeys: services.hotkeys.take(),
        capture: services.capture,
        native: services.native,
        proxy,
        wake,
        first_command: command,
        tray: None,
        tray_retry: Default::default(),
        overlay: None,
        way_out: None,
        screens: Vec::new(),
        next_screens: Default::default(),
        next_fonts: None,
        panel: None,
        panel_is_stale: false,
        pins: Vec::new(),
        countdown: None,
        video_setup: None,
        recording: None,
        audio_bar: None,
        modifiers: Default::default(),
        started: Instant::now(),
        ready: false,
        rehearsal,
        capture_started: Instant::now(),
        hurry: None,
        trouble: Default::default(),
    };
    // Also in automated runs: they have a data folder of their own, and this is part of what is
    // measured.
    app.session.use_ai();
    // Automated runs never record, and they leave the start at sign-in alone. So does a copy of
    // the program with a data folder of its own.
    if rehearsal.is_none() {
        app.session.use_recorder(find_recorder());
        if std::env::var_os("SPYGLASS_DATA_DIR").is_none() {
            keep_history_tidy(tidy_file);
            app.session.use_explorer_menu();
            let system = spyglass_platform::sign_in_start();
            if let (Some(system), Ok(program)) = (system, std::env::current_exe()) {
                app.session.use_sign_in(system.into(), &program);
            }
        }
    }
    // Whatever ended the windows: the captures come first.
    let ended = catch_unwind(AssertUnwindSafe(|| event_loop.run_app(&mut app)));
    // Nothing reads the mouse and the keys any more, so nothing may stay in front of the user while
    // the last capture is saved.
    app.close_windows();
    app.pins.clear();
    app.tray = None;
    let Session { flow, runner, .. } = &mut app.session;
    if !runner.finish(LAST_WORK, |event| flow.handle(event)) {
        bail!("The last capture was not saved in time");
    }
    if flow.may_quit().is_err() {
        bail!("A capture could not be saved, because both folders for captures failed");
    }
    log::note("Ended", &[]);
    match ended {
        Ok(result) if !app.trouble.over => Ok(result?),
        _ => bail!("Spyglass Capture had to stop because of an error in the program"),
    }
}

impl App {
    /// Seconds since the start, for the fade timer.
    fn now(&self) -> f64 {
        self.started.elapsed().as_secs_f64()
    }

    /// The first moment that windows and the tray are allowed.
    fn begin(&mut self, event_loop: &ActiveEventLoop) {
        if std::mem::replace(&mut self.ready, true) {
            return;
        }
        self.session.remove_leftovers();
        self.session
            .start_keys(self.hotkeys.take(), self.wake.clone());
        self.make_tray();
        if self.rehearsal.is_none() {
            self.tray_retry.start(Instant::now());
        }
        // The home window shows the same message, so the panel is only for a start without it.
        if self.first_command != Some(CommandId::OpenHome) {
            self.session.start_up_message();
        }
        if let Some(command) = self.first_command.take() {
            let tasks = self.session.run(command);
            self.perform(event_loop, tasks);
        }
    }

    /// Tells an automated run how long after the key a step was ready.
    fn log_step(&self, step: &str) {
        if self.rehearsal.is_some() {
            let time = self.capture_started.elapsed().as_millis();
            println!("rehearsal: {step} after {time} ms");
        }
    }

    fn perform(&mut self, event_loop: &ActiveEventLoop, tasks: Vec<Task>) {
        // Every step of a capture can change what the panel says.
        self.panel_is_stale = true;
        let freezing = matches!(self.session.flow.phase, Phase::Freezing(_));
        if freezing && self.next_fonts.is_none() {
            self.hurry = Some(spyglass_platform::hurry());
            self.prepare_overlay(event_loop);
        }
        for task in tasks {
            match task {
                Task::Quit => event_loop.exit(),
                Task::OpenStudio(view) => {
                    let opened = open_studio(&view);
                    if let Ok(studio) = opened {
                        let proxy = self.proxy.clone();
                        trouble::watch_studio(studio, move |lived| {
                            let _ = proxy.send_event(UserEvent::StudioFailed(lived));
                        });
                    } else if let Err(e) = opened {
                        log::failed("Starting the studio", format!("{e:#}"));
                        let why = format!("{e:#}. Install Spyglass again if this keeps happening.");
                        self.session
                            .flow
                            .notice("The window could not be opened", why);
                    }
                }
                Task::OpenHelp => {
                    // The file manager opens a page or a web address in the browser.
                    if let Err(e) = spyglass_platform::open_folder(&spyglass_core::paths::help()) {
                        let why = format!("{e:#}.");
                        self.session
                            .flow
                            .notice("The help could not be opened", why);
                    }
                }
                Task::OpenLogs => {
                    if let Err(e) = self.session.open_logs() {
                        let why = format!("{e:#}.");
                        self.session
                            .flow
                            .notice("The log folder could not be opened", why);
                    }
                }
                Task::Show(effect) => self.show(event_loop, effect),
            }
        }
    }

    fn palette(&self) -> &'static Palette {
        palette(match self.session.settings.theme {
            Theme::Light => false,
            Theme::Dark => true,
            Theme::System => {
                let window = self
                    .screens
                    .first()
                    .or(self.panel.as_ref().map(|p| &p.screen));
                window.and_then(|w| w.window.theme()) == Some(SystemTheme::Dark)
            }
        })
    }

    fn settings(&self) -> &Settings {
        &self.session.settings
    }
}

/// Every two weeks `spyglass-ai` removes from the history what was deleted outside Spyglass. A run
/// that did not reach its end is started again with the next start, or a few hours later.
fn keep_history_tidy(state: std::path::PathBuf) {
    // Not in the first moments, which belong to the start of the program.
    const FIRST: Duration = Duration::from_secs(60);
    const AGAIN: Duration = Duration::from_secs(6 * 3600);
    std::thread::spawn(move || {
        std::thread::sleep(FIRST);
        loop {
            if spyglass_core::tidy::Tidy::read(&state).is_due(spyglass_core::ai::store::now_ms()) {
                if let Err(e) = spyglass_platform::work::start_ai_tidy() {
                    log::failed("Starting to tidy the history", e);
                }
            }
            std::thread::sleep(AGAIN);
        }
    });
}

/// The recorder, when it is installed beside this program and the system can record.
fn find_recorder() -> Option<std::path::PathBuf> {
    let name = format!("spyglass-recorder{}", std::env::consts::EXE_SUFFIX);
    let program = std::env::current_exe().ok()?.with_file_name(name);
    (spyglass_platform::capabilities().record_video && program.is_file()).then_some(program)
}

/// The studio is a program of its own, beside this one. It ends with its last window.
fn open_studio(view: &View) -> Result<Child> {
    let program = std::env::current_exe()?
        .with_file_name(format!("spyglass-studio{}", std::env::consts::EXE_SUFFIX));
    let studio = std::process::Command::new(&program)
        .args(view.arguments())
        .spawn()
        .with_context(|| format!("{} could not be started", program.display()))?;
    // The user clicked here, so only this program can let the new window come to the front.
    spyglass_platform::allow_foreground(studio.id());
    Ok(studio)
}
