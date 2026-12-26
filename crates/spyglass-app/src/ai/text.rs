//! "Text and tags" of one file: what was read and described, to check and correct. It stands at
//! the side of the editor and of the history, and fills the window for a document.
mod edit;
pub(crate) use edit::area;
mod fields;
mod save;
#[cfg(test)]
mod tests;
mod view;

use crate::{
    ai::{self, download::Outcome, download::Requester, jobs, Watch},
    services::Services,
    work::Work,
};
use eframe::egui::{Context, Ui};
use fields::Typed;
use save::Save;
use spyglass_core::{
    ai::{
        output::markdown,
        rules::{Field as Asked, Rules},
        Job, Progress, Reading, Shown, State, Want, Work as AiWork,
    },
    history::{Entry, History},
    registry::Problem,
};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

const LOOK: Duration = Duration::from_millis(700);
/// Typing is saved after this long without a key.
const IDLE: f64 = 1.0;
/// After a save that failed.
const PATIENCE: f64 = 5.0;

/// The job of this file, when there is one that still counts.
#[derive(Clone, PartialEq)]
enum Busy {
    Running(Job, Option<Progress>),
    Waiting(Job, String),
    Failed(Job),
}

#[derive(Clone, PartialEq, Default)]
struct Seen {
    result: Option<Reading>,
    busy: Option<Busy>,
    /// Tags that other captures have, most used first.
    tags: Vec<String>,
    /// What the rules of the folder ask for, when the result has values.
    asked: Vec<Asked>,
}

/// What is being edited. It starts as what counts now.
struct Draft {
    /// As it was last read or saved.
    result: Reading,
    shown: Shown,
    /// The text of each page as Markdown.
    texts: Vec<String>,
    /// The values of the fields of folder rules, as they are typed.
    fields: Vec<Typed>,
    /// Keeps saves in order.
    order: save::Order,
    changes: u64,
    saved: u64,
    last_change: f64,
}

pub struct TextPanel {
    pub file: PathBuf,
    /// The folder with the rules. `None`: the folder of the file.
    pub rules: Option<PathBuf>,
    /// For a job: what Spyglass saw when it made the capture.
    application: String,
    time_ms: i64,
    services: Option<Arc<Services>>,
    watch: Option<Watch<Seen>>,
    draft: Option<Draft>,
    requester: Requester,
    /// "With ChatGPT" for the next job. `None`: as in the settings.
    online: Option<bool>,
    /// Ends with the number of the last change that was saved, and whether the panel must show
    /// the result anew.
    saving: Work<(u64, bool, Reading)>,
    /// Waits for the save before it.
    wanted: Option<save::Change>,
    /// Not before this moment, after a save that failed.
    not_before: f64,
    acting: Work<String>,
    notice: Option<String>,
    trouble: Option<String>,
    new_tag: String,
}

fn same_file(a: &Path, b: &Path) -> bool {
    let plain = |p: &Path| p.to_string_lossy().to_lowercase().replace('/', "\\");
    plain(a) == plain(b)
}

fn busy(snapshot: &jobs::Snapshot, file: &Path) -> Option<Busy> {
    let mine = |job: &&Job| same_file(&job.work.file, file);
    if let Some((job, progress)) = snapshot.running.iter().find(|(j, _)| mine(&j)) {
        return Some(Busy::Running(job.clone(), progress.clone()));
    }
    if let Some(job) = snapshot.waiting.iter().find(mine) {
        return Some(Busy::Waiting(job.clone(), snapshot.why_waiting()));
    }
    // A later success makes an old failure history.
    let failed = snapshot.failed.iter().find(mine)?;
    let later = snapshot.done.iter().filter(mine);
    let worked = later.clone().any(|done| done.ended_ms > failed.ended_ms);
    (!worked).then(|| Busy::Failed(failed.clone()))
}

impl Draft {
    fn new(result: Reading, asked: &[Asked]) -> Self {
        let shown = result.shown().clone();
        let texts = shown.pages.iter().map(|p| markdown::write(&p.blocks));
        let fields = shown.fields.iter().map(|f| {
            let asked = asked.iter().find(|a| a.name.trim() == f.name);
            Typed::new(&f.value, asked)
        });
        Self {
            texts: texts.collect(),
            fields: fields.collect(),
            order: save::order(shown.clone()),
            shown,
            result,
            changes: 0,
            saved: 0,
            last_change: 0.0,
        }
    }

    fn is_dirty(&self) -> bool {
        self.changes != self.saved
    }
}

impl TextPanel {
    pub fn new(file: PathBuf) -> Self {
        Self {
            file,
            rules: None,
            application: String::new(),
            time_ms: 0,
            services: None,
            watch: None,
            draft: None,
            requester: Requester::default(),
            online: None,
            saving: Work::default(),
            wanted: None,
            not_before: 0.0,
            acting: Work::default(),
            notice: None,
            trouble: None,
            new_tag: String::new(),
        }
    }

    /// A question of this panel is in front, so the keyboard is not for the rest.
    pub fn is_asking(&self) -> bool {
        self.requester.is_open()
    }

    pub fn of(entry: &Entry) -> Self {
        let mut panel = Self::new(entry.path.clone());
        panel.application = entry.app.clone();
        panel.time_ms = entry.time_ms;
        panel
    }

    fn work(&self, want: Want) -> AiWork {
        AiWork {
            file: self.file.clone(),
            want: vec![want],
            online: self.online,
            application: self.application.clone(),
            time_ms: self.time_ms,
            result: self.draft.as_ref().map(|d| d.result.id.clone()),
            ..Default::default()
        }
    }

    fn watch(&self, ctx: &Context, services: &Arc<Services>) -> Watch<Seen> {
        let (queue, results) = (ai::queue(services), ai::results(services));
        let (file, history) = (self.file.clone(), services.paths.history_file());
        let rules = self.rules.clone().or(file.parent().map(Path::to_path_buf));
        let mut database = None;
        Watch::start(ctx, LOOK, move || {
            if database.is_none() && history.exists() {
                database = History::open(&history).ok();
            }
            let tags = database.as_ref().and_then(|h| h.tags().ok());
            let result = results.of(&file);
            let has_values = result
                .as_ref()
                .is_some_and(|r| !r.shown().fields.is_empty());
            let rules = rules
                .as_deref()
                .filter(|f| has_values && Rules::exist_in(f));
            let rules = rules.and_then(|folder| Rules::load(folder).ok());
            Seen {
                result,
                asked: rules.map(|r| r.fields).unwrap_or_default(),
                busy: busy(&jobs::read(&queue), &file),
                tags: tags
                    .unwrap_or_default()
                    .into_iter()
                    .map(|(t, _)| t)
                    .collect(),
            }
        })
    }

    fn hear(&mut self, ctx: &Context, services: &Arc<Services>) -> Seen {
        if self.watch.is_none() {
            self.watch = Some(self.watch(ctx, services));
        }
        let seen = self.watch.as_mut().and_then(Watch::latest).cloned();
        let seen = seen.unwrap_or_default();
        match self.saving.take() {
            Some(Ok((changes, anew, result))) => {
                if let Some(draft) = &mut self.draft {
                    draft.saved = changes;
                    // Somebody else may have changed another part, which is shown from now on.
                    let anew = anew || result.shown() != &draft.shown;
                    match anew && !draft.is_dirty() {
                        true => *draft = Draft::new(result, &seen.asked),
                        false => draft.result = result,
                    }
                }
                self.trouble = None;
                services.captures_changed();
                self.again();
            }
            Some(Err(problem)) => {
                self.trouble = Some(problem.message);
                self.not_before = ctx.input(|i| i.time) + PATIENCE;
            }
            None => {}
        }
        match self.acting.take() {
            Some(Ok(text)) => self.notice = (!text.is_empty()).then_some(text),
            Some(Err(problem)) => self.trouble = Some(problem.message),
            None => {}
        }
        match self.requester.show(ctx, services) {
            Some(Outcome::Failed(text)) => self.trouble = Some(text),
            Some(_) => self.again(),
            None => {}
        }
        // A newer reading takes the place of the draft, unless the user is changing it. Then the
        // next save brings the two together.
        let other = matches!((&seen.result, &self.draft), (Some(new), Some(draft))
            if new.id != draft.result.id);
        if other && !self.saving.is_running() {
            // Another file came in this place. What was typed is about the one before it.
            if let Some(save) = self.unsaved(services) {
                std::thread::spawn(move || save.run());
            }
            self.draft = None;
        }
        match (&seen.result, &mut self.draft) {
            (Some(new), Some(draft)) if !other => {
                let newer = new.revision > draft.result.revision;
                match draft.is_dirty() || self.saving.is_running() {
                    _ if !newer => {}
                    true => draft.result = new.clone(),
                    false => *draft = Draft::new(new.clone(), &seen.asked),
                }
            }
            (Some(new), None) => self.draft = Some(Draft::new(new.clone(), &seen.asked)),
            _ => {}
        }
        seen
    }

    fn again(&self) {
        if let Some(watch) = &self.watch {
            watch.again();
        }
    }

    pub fn show(&mut self, ui: &mut Ui, services: &Arc<Services>) {
        let ctx = ui.ctx().clone();
        self.services = Some(services.clone());
        let seen = self.hear(&ctx, services);
        view::show(self, ui, services, &seen);
        self.keep(&ctx, services);
    }

    /// What is not on the disk yet.
    fn unsaved(&mut self, services: &Services) -> Option<Save> {
        let draft = self.draft.as_ref()?;
        let typed = draft
            .is_dirty()
            .then(|| (draft.changes, draft.shown.clone()));
        if typed.is_none() && self.wanted.is_none() {
            return None;
        }
        Some(Save {
            results: ai::results(services),
            id: draft.result.id.clone(),
            order: draft.order.clone(),
            typed,
            change: self.wanted.take(),
        })
    }

    /// Saves what was changed, a moment after the typing stops.
    fn keep(&mut self, ctx: &Context, services: &Arc<Services>) {
        let Some(draft) = &self.draft else { return };
        let asked = self.wanted.is_some();
        if !(draft.is_dirty() || asked) || self.saving.is_running() {
            return;
        }
        let now = ctx.input(|i| i.time);
        let typing = match ctx.text_edit_focused() && !asked {
            true => draft.last_change + IDLE,
            false => now,
        };
        let from = typing.max(if asked { now } else { self.not_before });
        if now < from {
            ctx.request_repaint_after_secs((from - now).max(0.05) as f32);
            return;
        }
        let changes = draft.changes;
        let Some(save) = self.unsaved(services) else {
            return;
        };
        self.saving.start(ctx, move |_| {
            let saved = save.run().map_err(not_saved)?;
            Ok((changes, asked, saved))
        });
    }

    /// Writes what is not saved yet, before the panel goes away. A save that is still running goes
    /// first.
    pub fn flush(&mut self) {
        let Some(services) = self.services.clone() else {
            return;
        };
        let Some(save) = self.unsaved(&services) else {
            return;
        };
        let typed = save.typed.is_some();
        match (save.run(), &mut self.draft) {
            (Ok(result), Some(draft)) => {
                if typed {
                    draft.saved = draft.changes;
                }
                draft.result = result;
                services.captures_changed();
            }
            (Ok(_), None) => {}
            (Err(e), _) => {
                spyglass_core::log::failed("Saving a correction", &e);
                self.trouble = Some(not_saved(e).message);
            }
        }
    }

    /// Changes the result itself, such as "Looks right". What was typed is saved with it.
    fn change_result(&mut self, change: impl FnOnce(&mut Reading) + Send + 'static) {
        self.wanted = Some(match self.wanted.take() {
            Some(before) => Box::new(move |result| {
                before(result);
                change(result);
            }),
            None => Box::new(change),
        });
    }

    fn run(&mut self, ctx: &Context, services: &Arc<Services>, want: Want) {
        // What was typed is saved in this pass too, and a new reading never replaces it.
        self.notice = None;
        self.trouble = None;
        let work = self.work(want);
        self.requester.ask(ctx, services, vec![work]);
    }

    /// Takes a job away, or tries a failed one once more.
    fn job(&mut self, ctx: &Context, services: &Arc<Services>, state: State, id: &str) {
        let (services, id) = (services.clone(), id.to_owned());
        self.acting.start(ctx, move |_| {
            let queue = ai::queue(&services);
            let done = match state {
                State::Failed => queue.again(&id),
                _ => queue.cancel(&id).map(drop),
            };
            done.map_err(|e| Problem::new(format!("That did not work: {e}."), "job"))?;
            if state == State::Failed {
                ai::start(&services).map_err(|text| Problem::new(text, "start"))?;
            }
            Ok(String::new())
        });
        self.again();
    }
}

fn not_saved(error: std::io::Error) -> Problem {
    Problem::new(
        format!("Your change could not be saved: {error}. It is still here."),
        "result",
    )
}

impl Drop for TextPanel {
    fn drop(&mut self) {
        self.flush();
    }
}
