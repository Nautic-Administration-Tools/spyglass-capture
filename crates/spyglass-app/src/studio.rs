//! Runs the studio windows and talks to the resident.
mod home_page;
#[cfg(test)]
mod tests;
mod windows;
mod workspace;

use crate::{
    recovery::{Offer, Unfinished},
    services::Services,
    settings::follow_theme,
    theme,
};
use anyhow::{Context, Result};
use eframe::egui::{self, Ui, ViewportCommand, ViewportId};
use spyglass_core::{
    ai::ResultStore, history::History, inbox::Inbox, library::Autosaver, log, paths::Paths,
};
use spyglass_ui_model::{
    link::{self, Claim, First},
    studio::{View, STUDIO},
};
use std::{
    ffi::OsString,
    path::PathBuf,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};
#[cfg(test)]
pub(crate) use windows::page;
use windows::Windows;

/// Starts with only the parts of Spyglass itself.
pub const WITHOUT_PLUGINS: &str = "--without-plugins";
/// The edits must be on the disk before the program ends.
const LAST_SAVE: Duration = Duration::from_secs(10);

const NOT_SAVED: &str = "The disk did not answer, so your last edits may be missing. Your capture \
                         itself is safe. Open it from the history to check your edits.";

/// Waits for the saver, but never longer than this, also when the disk hangs.
fn is_saved(saver: &Autosaver, patience: Duration) -> bool {
    let end = Instant::now() + patience;
    while !saver.is_idle() {
        if Instant::now() >= end {
            return false;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    true
}

/// What to open, from the command line or from a second start.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Request {
    view: View,
    without_plugins: bool,
}

impl Request {
    fn parse(arguments: impl Iterator<Item = OsString>) -> Result<Self> {
        let mut without_plugins = false;
        let arguments: Vec<_> = arguments
            .filter(|argument| {
                let is_switch = argument == WITHOUT_PLUGINS;
                without_plugins |= is_switch;
                !is_switch
            })
            .collect();
        // The studio that opens the window can have another current folder.
        let full = |file: PathBuf| std::path::absolute(&file).unwrap_or(file);
        let view = match View::parse(arguments)? {
            View::Edit(file) => View::Edit(full(file)),
            View::Share(file) => View::Share(full(file)),
            View::Rules(folder) => View::Rules(folder.map(full)),
            view => view,
        };
        Ok(Self {
            view,
            without_plugins,
        })
    }

    fn to_line(&self) -> Result<String> {
        let mut words = Vec::new();
        for argument in self.view.arguments() {
            let word = argument.into_string().ok();
            words.push(word.context("This file name cannot be used")?);
        }
        if self.without_plugins {
            words.push(WITHOUT_PLUGINS.into());
        }
        Ok(serde_json::to_string(&words)?)
    }

    fn from_line(line: &str) -> Option<Self> {
        let words: Vec<String> = serde_json::from_str(line).ok()?;
        Self::parse(words.into_iter().map(OsString::from)).ok()
    }
}

/// Where later starts leave what they want. Closed at the moment the last window goes, so nothing
/// is accepted and then forgotten.
#[derive(Default)]
struct Door {
    closed: bool,
    waiting: Vec<Request>,
    ctx: Option<egui::Context>,
}

type SharedDoor = Arc<Mutex<Door>>;

fn enter(door: &SharedDoor) -> MutexGuard<'_, Door> {
    door.lock().unwrap_or_else(PoisonError::into_inner)
}

/// `None` when a running studio opens the window instead.
fn claim(paths: &Paths, request: &Request, door: &SharedDoor) -> Result<Option<First>> {
    let line = request.to_line()?;
    let mut tries = 0;
    loop {
        let door = door.clone();
        let claim = link::claim(paths.data(), STUDIO, &line, move |line| {
            let request = Request::from_line(line)?;
            let mut door = enter(&door);
            if door.closed {
                return None;
            }
            door.waiting.push(request);
            if let Some(ctx) = &door.ctx {
                ctx.request_repaint_of(ViewportId::ROOT);
            }
            Some("ok".into())
        });
        match claim {
            Ok(Claim::First(first)) => return Ok(Some(first)),
            Ok(Claim::Answered(_)) => return Ok(None),
            // The other one was just closing, so this one takes over.
            Err(_) if tries < 2 => tries += 1,
            Err(e) => return Err(e),
        }
    }
}

/// What the user reads when no window can be opened.
pub fn start_failure(error: &anyhow::Error) -> String {
    let logs = Paths::find().map(|paths| paths.logs());
    let logs = logs.map_or(String::new(), |folder| {
        format!("\n\nThe log for a report is in {}.", folder.display())
    });
    format!(
        "This window of Spyglass Capture could not be opened.\n\n{error}.\n\nYour captures and \
         edits are safe. Try again, or restart the computer if it happens again.{logs}"
    )
}

pub fn start(arguments: impl Iterator<Item = OsString>) -> Result<()> {
    let request = Request::parse(arguments)?;
    let paths = Paths::find()?;
    log::start(paths.logs(), "spyglass-studio");
    let door = SharedDoor::default();
    // When another studio opens the window, it may come to the front in our place.
    spyglass_platform::allow_foreground(spyglass_platform::ANY_PROGRAM);
    let Some(_first) = claim(&paths, &request, &door)? else {
        return Ok(());
    };
    if matches!(request.view, View::Edit(_) | View::Editor) {
        spyglass_render::prepare_fonts_early();
    }
    let services = Arc::new(Services::of_this_computer(paths));
    services.load_tools(request.without_plugins);
    // The other windows with a list of captures take them in themselves.
    if matches!(request.view, View::Home | View::Settings | View::Share(_)) {
        take_in_history(&services.paths);
    }
    let first = windows::page(request.view.clone());
    let options = eframe::NativeOptions {
        viewport: windows::builder(&*first, windows::icon()),
        ..Default::default()
    };
    let app = move |cc: &eframe::CreationContext<'_>| {
        let ctx = &cc.egui_ctx;
        theme::install(ctx);
        follow_theme(ctx, services.settings.get().theme);
        enter(&door).ctx = Some(ctx.clone());
        let unfinished = Arc::new(Unfinished::default());
        find_unfinished(ctx, &services, &unfinished, request.view);
        let app: Box<dyn eframe::App> = Box::new(Studio {
            windows: Windows::new(services.clone(), unfinished, first),
            services,
            door,
            state: State::Running,
        });
        Ok(app)
    };
    eframe::run_native("spyglass-studio", options, Box::new(app))
        .map_err(|e| anyhow::anyhow!("The window could not be opened: {e}"))
}

fn find_unfinished(
    ctx: &egui::Context,
    services: &Arc<Services>,
    unfinished: &Arc<Unfinished>,
    view: View,
) {
    let (ctx, services, unfinished) = (ctx.clone(), services.clone(), unfinished.clone());
    std::thread::spawn(move || {
        unfinished.set(Offer::find(&services).without(&view));
        ctx.request_repaint_of(ViewportId::ROOT);
    });
}

/// Moves the notes of the resident into the history, so no captures wait for the history window.
fn take_in_history(paths: &Paths) {
    let (file, inbox) = (paths.history_file(), Inbox::new(paths.inbox()));
    let results = ResultStore::new(paths.ai());
    std::thread::spawn(move || {
        if inbox.waiting().is_empty() && results.news().is_empty() {
            return;
        }
        // The notes stay in the inbox when this fails, so the next start tries again.
        let taken = History::open(&file).and_then(|history| {
            history.take_in(&inbox)?;
            history.take_in_results(&results)
        });
        if let Err(e) = taken {
            log::failed("Taking new captures into the history", e);
        }
    });
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Running,
    /// The first window was closed while others are open. It cannot go away, so it is invisible.
    Hidden,
    Ending,
}

struct Studio {
    windows: Windows,
    services: Arc<Services>,
    door: SharedDoor,
    state: State,
}

impl Studio {
    fn look_at_door(&mut self, ctx: &egui::Context) {
        let waiting = std::mem::take(&mut enter(&self.door).waiting);
        for request in waiting {
            if request.without_plugins && !self.services.tools().without_plugins {
                self.services.load_tools(true);
            }
            self.windows.open_for_outside(ctx, request.view);
        }
    }

    /// Ends the program with its last window.
    fn follow_windows(&mut self, ctx: &egui::Context) {
        if self.state == State::Ending {
            return;
        }
        if self.windows.is_empty() {
            let mut door = enter(&self.door);
            if door.waiting.is_empty() {
                door.closed = true;
                self.state = State::Ending;
                ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Close);
            } else {
                ctx.request_repaint();
            }
        } else if self.state == State::Running && !self.windows.has_first() {
            self.state = State::Hidden;
            ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Visible(false));
        }
    }
}

impl eframe::App for Studio {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let asked = ctx.input(|i| i.viewport().close_requested());
        if self.state == State::Ending {
            return;
        }
        if asked {
            // The window decides first: it may still have to save something.
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
        }
        self.windows.close_first(ctx, asked);
        self.windows.close_unseen(ctx);
        self.windows.quiet_unseen(ctx);
        self.windows.forget_gone();
        self.look_at_door(ctx);
        self.follow_windows(ctx);
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.windows.show(ui);
        self.follow_windows(&ctx);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        // An editor closes only after its edits are saved, or when the user gave them up.
        if self.services.gave_up_edits() || is_saved(&self.services.saver, LAST_SAVE) {
            return;
        }
        log::note("The last edits were not saved in time", &[]);
        spyglass_platform::show_message("Your last edits may not be saved", NOT_SAVED);
    }
}
