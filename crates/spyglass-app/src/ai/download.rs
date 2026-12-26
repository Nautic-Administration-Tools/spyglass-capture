//! Asks before anything is downloaded, and shows how far it is. Every first use goes through here:
//! hand the work to a `Requester`, and draw it each frame.
#[cfg(test)]
mod tests;

use crate::{
    ai::{self, Watch},
    services::Services,
    theme::{
        controls,
        widgets::{Action, Look},
    },
    work,
};
use eframe::egui::{Context, Ui};
use spyglass_core::{
    ai::{
        parts::{missing, needed},
        rules::Rules,
        Part, SpeechModel, Status, Want, Work,
    },
    registry::Problem,
};
use spyglass_ui_model::icons::Icon;
use std::{sync::Arc, time::Duration};

/// What became of the work that was handed over.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The ids of the jobs. They run, or wait in the queue for a download.
    Queued(Vec<String>),
    /// The user chose "Not now" or stopped the download. Nothing waits.
    Cancelled,
    Failed(String),
}

#[derive(Clone)]
struct Pending {
    ids: Vec<String>,
    works: Vec<Work>,
    missing: Vec<Part>,
}

#[derive(Clone)]
enum Looked {
    Ready(Vec<String>),
    Needs(Pending),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    Offer,
    Models,
    Loading,
}

struct Window {
    pending: Pending,
    step: Step,
    seen: Option<Watch<(Status, bool)>>,
    /// The download stopped by itself.
    stopped: bool,
    /// Starts the worker, which does the download.
    starting: work::Work<()>,
    trouble: Option<String>,
}

impl Window {
    fn start(&mut self, ctx: &Context, services: &Arc<Services>) {
        self.trouble = None;
        // Small files, written before anything else can be pressed: written later, they would undo a
        // quick "Stop the download".
        if let Err(e) = Part::agree(&self.pending.missing, &services.paths.ai()) {
            self.trouble = Some(format!("That could not be saved: {e}."));
            return;
        }
        let services = services.clone();
        self.starting.start(ctx, move |_| {
            ai::start(&services).map_err(|text| Problem::new(text, "start"))
        });
    }
}

/// Queues work and, when something must be downloaded first, asks in a window.
#[derive(Default)]
pub struct Requester {
    looking: work::Work<Looked>,
    window: Option<Window>,
    done: Option<Outcome>,
}

/// What the parts of this work are, whether they are there or not.
fn parts_of(services: &Services, works: &[Work]) -> Vec<Part> {
    let settings = services.settings.get().ai;
    let mut parts: Vec<Part> = Vec::new();
    for work in works {
        let careful = work
            .rules
            .as_deref()
            .and_then(|folder| Rules::load(folder).ok())
            .is_some_and(|rules| rules.needs_vision());
        for part in needed(work, &settings, careful) {
            if !parts.contains(&part) {
                parts.push(part);
            }
        }
    }
    parts
}

fn look(services: &Services, ids: Vec<String>, works: Vec<Work>) -> Result<Looked, Problem> {
    let missing = missing(&parts_of(services, &works), &services.paths.ai());
    if missing.is_empty() {
        ai::start(services).map_err(|text| Problem::new(text, "start"))?;
        return Ok(Looked::Ready(ids));
    }
    Ok(Looked::Needs(Pending {
        ids,
        works,
        missing,
    }))
}

fn cancel(services: &Services, ids: &[String]) {
    let queue = ai::queue(services);
    for id in ids {
        let _ = queue.cancel(id);
    }
}

fn has(parts: &[Part], want: &[Part]) -> bool {
    parts.iter().any(|p| want.contains(p))
}

const SPEECH: [Part; 3] = [Part::Parakeet, Part::WhisperSmall, Part::WhisperTurbo];

/// The label of the main button, and the sentence above the list.
fn wording(pending: &Pending) -> (&'static str, String) {
    let parts = &pending.missing;
    let total = ai::size(parts.iter().map(|p| p.bytes()).sum());
    let tail = "It stays on this computer, and nothing is sent anywhere.";
    let wants = |want: Want| pending.works.iter().any(|w| w.want.contains(&want));
    if wants(Want::Transcript) {
        if parts[..] == [Part::Speakers] {
            let text = format!(
                "To tell speakers apart, two small models are needed. Download them ({total})? {tail}"
            );
            return ("Download and transcribe", text);
        }
        let model = parts.iter().find(|p| SPEECH.contains(p));
        let name = model.map_or("the speech engine", |p| p.about().name);
        let text = format!("Transcribing needs a speech model. Download {name} ({total})? {tail}");
        return ("Download and transcribe", text);
    }
    let what = if has(parts, &Part::OF_VISION) {
        "a vision model"
    } else {
        "the PDF reader"
    };
    let (verb, doing) = match wants(Want::Describe) {
        true => ("Download and describe", "Describing"),
        false => ("Download and read", "Reading this"),
    };
    let text = format!("{doing} needs {what}. Download it ({total})? {tail}");
    (verb, text)
}

impl Requester {
    pub fn is_open(&self) -> bool {
        self.window.is_some() || self.looking.is_running() || self.done.is_some()
    }

    /// Writes the jobs and starts them, off the UI thread.
    pub fn ask(&mut self, ctx: &Context, services: &Arc<Services>, works: Vec<Work>) {
        if self.is_open() {
            return;
        }
        self.add(ctx, services, works, Vec::new());
    }

    /// `instead` are the jobs that these take the place of.
    fn add(
        &mut self,
        ctx: &Context,
        services: &Arc<Services>,
        works: Vec<Work>,
        instead: Vec<String>,
    ) {
        let services = services.clone();
        self.looking.start(ctx, move |_| {
            let queue = ai::queue(&services);
            cancel(&services, &instead);
            let ids = works
                .iter()
                .map(|work| queue.add(work.clone()))
                .collect::<std::io::Result<Vec<_>>>()
                .map_err(|e| {
                    Problem::new(format!("The request could not be saved: {e}."), "add")
                })?;
            look(&services, ids, works)
        });
    }

    /// Draws the window when there is one. Call it each frame. Gives each outcome once.
    pub fn show(&mut self, ctx: &Context, services: &Arc<Services>) -> Option<Outcome> {
        match self.looking.take() {
            Some(Ok(Looked::Ready(ids))) => return Some(Outcome::Queued(ids)),
            Some(Ok(Looked::Needs(pending))) => {
                let step = match pending
                    .missing
                    .iter()
                    .all(|p| p.is_agreed(&services.paths.ai()))
                {
                    true => Step::Loading,
                    false => Step::Offer,
                };
                self.window = Some(Window {
                    pending,
                    step,
                    seen: None,
                    stopped: false,
                    starting: work::Work::default(),
                    trouble: None,
                });
            }
            Some(Err(problem)) => return Some(Outcome::Failed(problem.message)),
            None => {}
        }
        self.done = self.draw(ctx, services).or_else(|| self.done.take());
        if self.done.is_some() {
            self.window = None;
        }
        self.done.take()
    }

    fn draw(&mut self, ctx: &Context, services: &Arc<Services>) -> Option<Outcome> {
        let window = self.window.as_mut()?;
        if let Some(Err(problem)) = window.starting.take() {
            window.trouble = Some(problem.message);
        }
        // Each step has its own window, so none keeps the height of another.
        let step = window.step;
        let (name, heading) = match step {
            Step::Offer => ("ai download", "Download needed"),
            Step::Models => ("ai models", "Choose a speech model"),
            Step::Loading => ("ai downloading", "Downloading"),
        };
        let content = |ui: &mut Ui, window: &mut Window| match step {
            Step::Offer => Shown::of(offer(ui, window)),
            Step::Models => models(ui, services),
            Step::Loading => Shown::of(loading(ui, window, services)),
        };
        let buttons = |ui: &mut Ui, window: &mut Window| {
            ui.horizontal_wrapped(|ui| match step {
                Step::Offer => offer_buttons(ui, window, services),
                Step::Models => {
                    if Action::new(Icon::Close, "Back").show(ui).clicked() {
                        window.step = Step::Offer;
                    }
                    None
                }
                Step::Loading => loading_buttons(ui, window, services),
            })
            .inner
        };
        let (shown, pressed, closed) =
            controls::dialog_with(ctx, name, heading, window, content, Some(buttons));
        if let Some(model) = shown.model {
            // The jobs that wait must ask for the new model.
            ai::change_settings(services, |s| s.speech_model = model);
            let Pending { ids, mut works, .. } = window.pending.clone();
            for work in &mut works {
                work.speech_model = Some(model);
            }
            self.window = None;
            self.add(ctx, services, works, ids);
            return None;
        }
        let outcome = shown.outcome.or(pressed.flatten());
        if closed && outcome.is_none() {
            return Some(match step {
                // The download goes on, and the work waits for it.
                Step::Loading => Outcome::Queued(window.pending.ids.clone()),
                _ => {
                    cancel(services, &window.pending.ids);
                    Outcome::Cancelled
                }
            });
        }
        outcome
    }
}

/// What the part above the buttons ends with.
#[derive(Default)]
struct Shown {
    outcome: Option<Outcome>,
    model: Option<SpeechModel>,
}

impl Shown {
    fn of(outcome: Option<Outcome>) -> Self {
        Self {
            outcome,
            model: None,
        }
    }
}

fn part_line(ui: &mut Ui, part: Part) {
    let about = part.about();
    controls::text(
        ui,
        &format!("{}  ·  {}", about.name, ai::size(part.bytes())),
    );
    controls::muted(
        ui,
        &format!("Licence: {}. From {}.", about.licence, about.from),
    );
}

fn offer(ui: &mut Ui, window: &Window) -> Option<Outcome> {
    controls::text(ui, &wording(&window.pending).1);
    let total = window.pending.missing.iter().map(|p| p.bytes()).sum();
    controls::muted(ui, &format!("It needs {} of disk space.", ai::size(total)));
    ui.add_space(6.0);
    controls::card(ui, |ui| {
        for part in &window.pending.missing {
            part_line(ui, *part);
        }
    });
    None
}

fn offer_buttons(ui: &mut Ui, window: &mut Window, services: &Arc<Services>) -> Option<Outcome> {
    let verb = wording(&window.pending).0;
    let go = Action::new(Icon::Check, verb).look(Look::Main).show(ui);
    controls::start_here(&go);
    if go.clicked() {
        window.start(ui.ctx(), services);
        window.step = Step::Loading;
    }
    let speech = has(&window.pending.missing, &SPEECH);
    let other = Action::new(Icon::OpenHistory, "Choose another model");
    if speech && other.show(ui).clicked() {
        window.step = Step::Models;
    }
    if Action::new(Icon::Close, "Not now").show(ui).clicked() {
        cancel(services, &window.pending.ids);
        return Some(Outcome::Cancelled);
    }
    None
}

fn models(ui: &mut Ui, services: &Services) -> Shown {
    let mut shown = Shown::default();
    for model in SpeechModel::ALL {
        let part = Part::of_speech(model)[2];
        let ready = part.is_ready(&services.paths.ai());
        let detail = match ready {
            true => "already downloaded".to_owned(),
            false => ai::size(part.bytes()),
        };
        let name = format!("{}  ·  {detail}", model.label());
        if Action::new(Icon::RecordAudio, &name).show(ui).clicked() {
            shown.model = Some(model);
        }
    }
    shown
}

fn loading(ui: &mut Ui, window: &mut Window, services: &Arc<Services>) -> Option<Outcome> {
    let seen = window.seen.get_or_insert_with(|| {
        let (queue, folder) = (ai::queue(services), services.paths.ai());
        let parts = window.pending.missing.clone();
        Watch::start(ui.ctx(), Duration::from_millis(500), move || {
            (queue.status(), missing(&parts, &folder).is_empty())
        })
    });
    let status = match seen.latest() {
        Some((_, true)) => return Some(Outcome::Queued(window.pending.ids.clone())),
        Some((status, _)) => status.clone(),
        None => Status::default(),
    };
    match status.download {
        Some((part, done, all)) if all > 0 => {
            let name = part.about().name;
            let text = format!(
                "Downloading {name}: {} of {}",
                ai::size(done),
                ai::size(all)
            );
            controls::announce(&controls::text(ui, &text));
            let percent = (done.saturating_mul(100) / all).clamp(1, 100);
            controls::progress(ui, "Download", percent as u8);
        }
        _ => drop(controls::text(ui, "Starting the download...")),
    }
    window.stopped = status.download_problem.is_some();
    for problem in status.download_problem.iter().chain(&window.trouble) {
        controls::trouble(ui, problem);
    }
    controls::muted(ui, "Your request waits and starts by itself.");
    None
}

fn loading_buttons(ui: &mut Ui, window: &mut Window, services: &Arc<Services>) -> Option<Outcome> {
    let mut outcome = None;
    if window.stopped || window.trouble.is_some() {
        let again = Action::new(Icon::TryAgain, "Try again").look(Look::Main);
        if again.show(ui).clicked() {
            // The worker took the agreement back after the failure.
            window.start(ui.ctx(), services);
        }
    }
    let keep = Action::new(Icon::Check, "Continue in the background").show(ui);
    controls::start_here(&keep);
    if keep.clicked() {
        outcome = Some(Outcome::Queued(window.pending.ids.clone()));
    }
    let stop = Action::new(Icon::Close, "Stop the download");
    if stop.show(ui).clicked() {
        let folder = services.paths.ai();
        for part in &window.pending.missing {
            part.withdraw(&folder);
        }
        cancel(services, &window.pending.ids);
        outcome = Some(Outcome::Cancelled);
    }
    outcome
}
