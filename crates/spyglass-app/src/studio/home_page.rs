//! The home window as a page: it asks the resident and carries out what the user chose.
use crate::{
    home::{self, Home, HomeAction, Resident},
    page::{Leave, Page, Wish},
    services::{start_resident, AskResident, Services},
    work::Work,
};
use anyhow::Result;
use eframe::egui::{Context, Ui, Vec2, ViewportCommand};
use spyglass_core::{inbox::Inbox, job::JobContext, log};
use spyglass_ui_model::{
    commands::{self, CommandId, Group},
    studio::{Question, View},
};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

/// Time for this window to leave the screen before the capture starts.
pub(super) const LEAVE: Duration = Duration::from_millis(300);
/// A resident that was just started needs a moment.
const START_TIME: Duration = Duration::from_secs(5);
/// `Quit` closes this window at once, but the resident must still get the message.
const LAST_WORD: f32 = 1.5;

pub struct HomePage {
    home: Home,
    resident: Resident,
    question: Work<Resident>,
    asked: bool,
    had_focus: bool,
    /// When the resident was last asked.
    last: Instant,
    /// Starts the resident. Tests bring their own.
    start: fn() -> Result<()>,
}

impl Default for HomePage {
    fn default() -> Self {
        Self {
            home: Home::default(),
            resident: Resident::Unknown,
            question: Work::default(),
            asked: false,
            had_focus: false,
            last: Instant::now(),
            start: start_resident,
        }
    }
}

/// Nothing was ever captured here. The studio makes the history when it takes in the first note.
fn is_first_start(services: &Services) -> bool {
    let paths = &services.paths;
    !paths.history_file().exists() && Inbox::new(paths.inbox()).waiting().is_empty()
}

impl HomePage {
    /// Asks on another thread. `patience` keeps trying while the resident starts.
    fn ask(
        &mut self,
        ctx: &Context,
        services: &Services,
        question: Question,
        delay: Duration,
        patience: Duration,
    ) {
        self.last = Instant::now();
        let resident = services.resident.clone();
        let (window, id) = (ctx.clone(), ctx.viewport_id());
        let hidden = delay > Duration::ZERO;
        self.question.start(ctx, move |job| {
            std::thread::sleep(delay);
            let answer = answer(&resident, &question, patience, job);
            if hidden && answer == Resident::Absent {
                // Nobody captures anything now, so the window comes back and says so.
                window.send_viewport_cmd_to(id, ViewportCommand::Minimized(false));
            }
            Ok(answer)
        });
    }

    fn act(&mut self, ctx: &Context, services: &Services, action: HomeAction) -> Option<Wish> {
        let now = Duration::ZERO;
        match action {
            HomeAction::Run(CommandId::Quit) => {
                self.ask(ctx, services, Question::Run(CommandId::Quit), now, now);
                return Some(Wish::Quit);
            }
            HomeAction::About => return Some(Wish::Open(View::About)),
            HomeAction::Run(CommandId::OpenHelp) => {
                if let Err(error) = services.desktop.open_file(&spyglass_core::paths::help()) {
                    log::failed("Opening the help", error);
                }
            }
            HomeAction::Run(id) => {
                // The studio has these windows itself.
                if let Some(view) = View::of(id, None) {
                    return Some(Wish::Open(view));
                }
                let captures = commands::get(id).group == Group::Capture;
                if captures {
                    // The user wants a picture of what lies behind this window.
                    ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
                }
                let delay = if captures { LEAVE } else { now };
                self.ask(ctx, services, Question::Run(id), delay, now);
            }
            HomeAction::FixKeys(fix) => {
                self.ask(ctx, services, Question::FixKeys(fix), now, now);
            }
            HomeAction::StartResident => match (self.start)() {
                Ok(()) => {
                    self.resident = Resident::Starting;
                    self.ask(ctx, services, Question::Status, now, START_TIME);
                }
                Err(e) => {
                    log::failed("Starting Spyglass from the studio", format!("{e:#}"));
                    self.resident = Resident::Failed;
                }
            },
        }
        None
    }
}

pub(super) fn answer(
    resident: &AskResident,
    question: &Question,
    patience: Duration,
    job: &JobContext,
) -> Resident {
    let end = Instant::now() + patience;
    loop {
        match resident(question) {
            Ok(status) => return Resident::Running(status),
            Err(_) if Instant::now() >= end || job.cancelled() => return Resident::Absent,
            Err(_) => std::thread::sleep(Duration::from_millis(150)),
        }
    }
}

impl Page for HomePage {
    fn title(&self) -> String {
        "Spyglass Capture".into()
    }
    fn size(&self) -> Vec2 {
        home::SIZE
    }
    fn shows(&self, view: &View) -> bool {
        *view == View::Home
    }

    fn show(&mut self, ui: &mut Ui, services: &Arc<Services>) -> Vec<Wish> {
        let ctx = ui.ctx().clone();
        if let Some(answer) = self.question.take() {
            let answer = answer.unwrap_or(Resident::Absent);
            self.resident = match (&self.resident, answer) {
                (Resident::Starting, Resident::Absent) => Resident::Failed,
                (_, answer) => answer,
            };
            let captured = matches!(&self.resident, Resident::Running(s) if s.has_capture);
            if captured {
                self.home.first = None;
            }
        }
        // Keys and captures may have changed while another window was in front.
        let focused = ctx.input(|i| i.viewport().focused) == Some(true);
        let is_back = focused && !std::mem::replace(&mut self.had_focus, focused);
        if !self.question.is_running() && (is_back || !self.asked) {
            if !self.asked && is_first_start(services) {
                let settings = services.settings.get();
                let folder = services.paths.captures(settings.capture_folder.as_deref());
                self.home.first = Some(folder.display().to_string());
            }
            self.asked = true;
            self.home.settings_problem = services.settings.problem().map(|p| p.to_string());
            let now = Duration::ZERO;
            self.ask(&ctx, services, Question::Status, now, now);
        }
        // The time of a running audio recording goes on.
        let recording = matches!(&self.resident, Resident::Running(s) if s.audio.is_some());
        if recording && !self.question.is_running() {
            let left = 1.0 - self.last.elapsed().as_secs_f32();
            if left > 0.0 {
                ctx.request_repaint_after_secs(left);
            } else {
                let now = Duration::ZERO;
                self.ask(&ctx, services, Question::Status, now, now);
            }
        }
        let action = self.home.show(ui, &self.resident);
        action
            .and_then(|action| self.act(&ctx, services, action))
            .into_iter()
            .collect()
    }

    fn may_close(&mut self, ctx: &Context, _services: &Arc<Services>) -> Leave {
        let _ = self.question.take();
        if self.question.is_running() && self.question.seconds() < LAST_WORD {
            ctx.request_repaint_after_secs(0.03);
            return Leave::Wait;
        }
        Leave::Yes
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::World;
    use spyglass_ui_model::studio::Status;

    fn captured(world: &World) {
        std::fs::create_dir_all(world.services.paths.data()).unwrap();
        std::fs::write(world.services.paths.history_file(), "").unwrap();
    }

    fn page(start: fn() -> Result<()>) -> HomePage {
        HomePage {
            start,
            ..HomePage::default()
        }
    }

    #[test]
    fn only_the_first_start_is_different() {
        let status = Status {
            has_capture: false,
            ..crate::demo::status()
        };
        let world = World::with(status, |_| {});
        let mut stage = world.open(HomePage::default());
        stage.wait_for("Your first capture");
        captured(&world);
        let mut stage = world.open(HomePage::default());
        stage.wait_for("Capture a window");
        assert!(!stage.has("Your first capture"));
    }

    /// The user must not press Start and see nothing.
    #[test]
    fn a_resident_that_does_not_start_is_reported() {
        let world = World::without_resident();
        captured(&world);
        let mut stage = world.open(page(|| anyhow::bail!("not there")));
        stage.click("Start Spyglass");
        stage.wait_for("Spyglass did not start");
        assert!(stage.has("Open the history"), "that works without it");
        let mut stage = world.open(page(|| Ok(())));
        stage.click("Start Spyglass");
        assert!(stage.has("Starting Spyglass..."));
        assert!(!stage.has("Start Spyglass"));
        stage.wait_for("Spyglass did not start");
    }
}
