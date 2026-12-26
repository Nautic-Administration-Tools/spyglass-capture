//! What was said in a sound or video file: asking for it, following the work, and the lines
//! themselves. The studio only writes jobs and corrections; `spyglass-ai` does the listening.
mod lines;
pub(crate) use lines::time;
mod save;
mod speakers;
mod state;

use crate::{
    ai::{self, download::Outcome, download::Requester, Watch},
    services::Services,
    theme::{
        controls::{self, announce, muted},
        widgets::{Action, Look},
    },
    work::Work as Background,
};
use eframe::egui::Ui;
use spyglass_core::{
    ai::{settings::LANGUAGES, Progress, Reading, SpeechModel, State, Want, Work},
    recording::sources_beside,
    registry::Problem,
    sound::{Edit, Said},
};
use spyglass_ui_model::icons::Icon;
use state::{Seen, Waiting};
use std::{collections::BTreeMap, path::PathBuf, sync::Arc, time::Duration};

/// What stands around the transcript.
#[derive(Default)]
pub struct Around<'a> {
    /// The sound editor: the lines are cut along with the sound, and a line can be played.
    pub edit: Option<&'a Edit>,
    /// Where the sound is now, while it plays.
    pub playing_ms: Option<u64>,
}

pub struct Transcript {
    file: PathBuf,
    /// When it was recorded, for its name.
    time_ms: i64,
    /// The new name of the file, until the page asks for it.
    moved: Option<PathBuf>,
    watch: Option<Watch<Seen>>,
    requester: Requester,
    options: bool,
    /// How many people speak, for the next transcript. `None`: find out.
    count: Option<u8>,
    /// Asking how many people speak, because it is not right.
    counting: bool,
    /// The speaker who gets a name.
    naming: Option<speakers::Naming>,
    correcting: bool,
    /// Texts that are being typed, by the number of the line, after what they were.
    drafts: BTreeMap<usize, (String, String)>,
    /// Saving corrections, each on its own, so that no failure is missed.
    writing: Vec<Background<Option<String>>>,
    /// Trying again and cancelling.
    acting: Background<Option<String>>,
    /// The id of the result that was seen last, and whether it has an earlier name.
    result: Option<(String, bool)>,
    services: Option<Arc<Services>>,
    /// Writing the file for another program.
    exporting: Background<Option<String>>,
    notice: Option<String>,
    /// The line that was in view while playing.
    followed: Option<usize>,
    /// The sound was deleted, so nothing that needs it is offered.
    only: bool,
    /// There are lines and no job is left, as last seen.
    ready: bool,
    lost_sound: bool,
}

impl Transcript {
    pub fn new(file: impl Into<PathBuf>, time_ms: i64) -> Self {
        Self {
            file: file.into(),
            time_ms,
            moved: None,
            watch: None,
            requester: Requester::default(),
            options: false,
            count: None,
            counting: false,
            naming: None,
            correcting: false,
            drafts: BTreeMap::new(),
            writing: Vec::new(),
            acting: Background::default(),
            result: None,
            services: None,
            exporting: Background::default(),
            notice: None,
            followed: None,
            only: false,
            ready: false,
            lost_sound: false,
        }
    }

    /// For a recording of which only the transcript is left.
    pub fn without_sound(mut self) -> Self {
        self.only = true;
        self
    }

    /// The transcript is finished, so it can do without the sound.
    pub fn is_ready(&self) -> bool {
        self.ready
    }

    /// The sound was deleted since this page is open.
    pub fn lost_sound(&self) -> bool {
        self.lost_sound
    }

    /// The file got another name, from what was said in it.
    pub fn take_moved(&mut self) -> Option<PathBuf> {
        self.moved.take()
    }

    /// From now on this is the file. What was typed stays.
    pub fn follow(&mut self, file: PathBuf) {
        self.file = file;
        self.watch = None;
        self.notice = None;
        self.ready = false;
    }

    /// The id of the result when the file got its name from what was said, so that the earlier
    /// name can come back.
    pub fn renamed(&self) -> Option<&str> {
        let (id, renamed) = self.result.as_ref()?;
        renamed.then_some(id)
    }

    /// Writes a correction that is still being typed, before the page goes away.
    pub fn flush(&mut self) {
        let (Some(services), Some((id, _))) = (&self.services, &self.result) else {
            return;
        };
        let drafts = std::mem::take(&mut self.drafts);
        let typed: Vec<_> = drafts
            .into_iter()
            .filter(|(_, (before, now))| before != now)
            .collect();
        if typed.is_empty() {
            return;
        }
        let done = ai::results(services).change(id, |r| {
            for (index, (before, now)) in &typed {
                lines::correct(r, *index, before, now);
            }
        });
        match done {
            Ok(_) => services.captures_changed(),
            Err(e) => {
                spyglass_core::log::failed("Saving a correction", &e);
                self.notice = Some(format!("The change could not be saved: {e}."));
            }
        }
    }

    /// Something with the queue, away from the window.
    fn act(
        &mut self,
        ui: &Ui,
        services: &Arc<Services>,
        act: impl FnOnce(&Services) -> Result<(), String> + Send + 'static,
    ) {
        self.notice = None;
        let services = services.clone();
        self.acting.start(ui.ctx(), move |_| {
            act(&services).map_err(|text| Problem::new(text, "queue"))?;
            Ok(None)
        });
    }

    fn cancel(&mut self, ui: &Ui, services: &Arc<Services>, id: &str) {
        let id = id.to_owned();
        self.act(ui, services, move |services| {
            let done = ai::queue(services).cancel(&id);
            done.map(drop)
                .map_err(|e| format!("That did not work: {e}."))
        });
    }

    /// Draws it. Gives the time from which the user wants to hear.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        services: &Arc<Services>,
        around: Around<'_>,
    ) -> Option<u64> {
        let ctx = ui.ctx().clone();
        let only = self.only;
        let watch = self.watch.get_or_insert_with(|| {
            let (services, file) = (services.clone(), self.file.clone());
            let mut known: Option<String> = None;
            Watch::start(&ctx, Duration::from_secs(1), move || {
                let seen = state::look(&services, &file, known.as_deref(), only);
                known = seen.result.as_ref().map(|r| r.id.clone()).or(known.take());
                seen
            })
        });
        let seen = watch.latest().cloned();
        self.lost_sound = seen.as_ref().is_some_and(|s| s.lost_sound);
        let result = seen.as_ref().and_then(|s| s.result.as_ref());
        self.result = result.map(|r| (r.id.clone(), r.earlier_name.is_some()));
        self.services = Some(services.clone());
        match self.requester.show(&ctx, services) {
            Some(Outcome::Failed(text)) => self.notice = Some(text),
            Some(Outcome::Queued(_) | Outcome::Cancelled) => watch.again(),
            None => {}
        }
        let written = self.writing.iter_mut().filter_map(Background::take);
        let acted = [self.exporting.take(), self.acting.take()];
        let done: Vec<_> = written.chain(acted.into_iter().flatten()).collect();
        self.writing.retain(Background::is_running);
        if !done.is_empty() {
            watch.again();
        }
        for done in done {
            match done {
                Ok(text) => self.notice = text.or(self.notice.take()),
                Err(problem) => self.notice = Some(problem.message),
            }
        }
        controls::heading(ui, "Transcript");
        let Some(seen) = seen else {
            muted(ui, "Looking for a transcript...");
            return None;
        };
        if let Some(new) = &seen.moved {
            self.moved = Some(new.clone());
            self.follow(new.clone());
            self.notice = Some(format!(
                "The recording is now called {}",
                ai::file_name(new)
            ));
            ctx.request_repaint();
            return None;
        }
        if let Some(notice) = &self.notice {
            announce(&muted(ui, notice));
        }
        let lines = seen
            .result
            .as_ref()
            .filter(|r| !r.shown().segments.is_empty());
        let ready = lines.is_some() && seen.job.is_none();
        // The buttons above were drawn before this was known.
        if std::mem::replace(&mut self.ready, ready) != ready {
            ctx.request_repaint();
        }
        // Without the sound there is nothing to listen to again.
        let job = seen.job.as_ref().filter(|_| !only);
        match job {
            Some((state, job)) => {
                let waiting = state::waiting(services, &seen, job);
                self.job(ui, services, *state, job, &seen.running, waiting);
            }
            None if lines.is_none() && only => {
                muted(ui, "There are no lines in this transcript.");
            }
            None if lines.is_none() => self.offer(ui, services, seen.result.is_some()),
            None => {}
        }
        let result = lines?;
        self.lines(ui, services, result, around, !only && seen.job.is_none())
    }

    fn work(&self, services: &Services, was_done: bool) -> Work {
        let settings = services.settings.get().ai;
        let takes = settings.speech_model.takes_language();
        Work {
            file: self.file.clone(),
            want: vec![Want::Transcript],
            speech_model: Some(settings.speech_model),
            language: Some(settings.language).filter(|l| takes && !l.is_empty()),
            speakers: self.count.filter(|_| settings.tell_speakers),
            // Once: a second transcript does not change a name that somebody knows by now.
            rename: !was_done,
            sources: sources_beside(&self.file),
            time_ms: self.time_ms,
            ..Work::default()
        }
    }

    fn ask(&mut self, ui: &Ui, services: &Arc<Services>, work: Work) {
        self.notice = None;
        self.requester.ask(ui.ctx(), services, vec![work]);
    }

    /// Nothing is asked for yet.
    fn offer(&mut self, ui: &mut Ui, services: &Arc<Services>, was_done: bool) {
        if was_done {
            announce(&controls::text(ui, "No speech found in this recording"));
        } else {
            muted(ui, "Turn what is said into text, on this computer.");
        }
        ui.horizontal_wrapped(|ui| {
            let label = if was_done {
                "Transcribe again"
            } else {
                "Transcribe"
            };
            let go = Action::new(Icon::CaptureText, label).look(Look::Main);
            if go.show(ui).clicked() {
                let work = self.work(services, was_done);
                self.ask(ui, services, work);
            }
            let options = Action::new(Icon::OpenSettings, "Options").selected(self.options);
            if options.show(ui).clicked() {
                self.options = !self.options;
            }
        });
        if self.options {
            self.choices(ui, services);
        }
    }

    fn choices(&mut self, ui: &mut Ui, services: &Arc<Services>) {
        let settings = services.settings.get().ai;
        let mut model = settings.speech_model;
        let models: Vec<_> = SpeechModel::ALL
            .iter()
            .map(|m| (*m, m.label().to_owned()))
            .collect();
        ui.horizontal_wrapped(|ui| {
            muted(ui, "Speech model");
            if controls::dropdown(ui, "Speech model", 260.0, &mut model, &models) {
                ai::change_settings(services, |s| s.speech_model = model);
            }
        });
        if settings.tell_speakers {
            self.how_many(ui);
        }
        if !model.takes_language() {
            muted(ui, "This model finds the language itself.");
            return;
        }
        let mut language = settings.language.clone();
        let languages: Vec<_> = LANGUAGES
            .iter()
            .map(|(code, name)| ((*code).to_owned(), (*name).to_owned()))
            .collect();
        ui.horizontal_wrapped(|ui| {
            muted(ui, "Language");
            if controls::dropdown(ui, "Language", 180.0, &mut language, &languages) {
                ai::change_settings(services, |s| s.language = language);
            }
        });
    }

    /// A job for this file waits, runs or failed.
    fn job(
        &mut self,
        ui: &mut Ui,
        services: &Arc<Services>,
        state: State,
        job: &spyglass_core::ai::Job,
        running: &Option<Progress>,
        waiting: Waiting,
    ) {
        match state {
            State::Failed => {
                let problem = job.problem.as_deref().unwrap_or("Something went wrong");
                controls::trouble(ui, &format!("{problem}. Your recording is safe."));
                let retry = Action::new(Icon::TryAgain, "Try again").look(Look::Main);
                if retry.show(ui).clicked() {
                    let id = job.id.clone();
                    self.act(ui, services, move |services| {
                        ai::queue(services)
                            .again(&id)
                            .map_err(|e| format!("That did not work: {e}."))?;
                        ai::start(services)
                    });
                }
            }
            State::Running => {
                let progress = running.clone().unwrap_or_default();
                let doing = match progress.doing.is_empty() {
                    true => "Transcribing",
                    false => &progress.doing,
                };
                let left = progress.seconds_left.map(ai::left_text);
                let text = match left {
                    Some(left) => format!("{doing}: {left}"),
                    None => format!("{doing}…"),
                };
                announce(&controls::text(ui, &text));
                let percent = progress.thousandths.map_or(0, |t| (t / 10).clamp(1, 100));
                controls::progress(ui, "Transcribing", percent as u8);
                if Action::new(Icon::Close, "Cancel").show(ui).clicked() {
                    self.cancel(ui, services, &job.id);
                }
            }
            State::Waiting | State::Done => {
                announce(&controls::text(ui, &waiting.sentence));
                ui.horizontal_wrapped(|ui| {
                    if waiting.download {
                        let get = Action::new(Icon::Check, "Download").look(Look::Main);
                        if get.show(ui).clicked() {
                            self.ask(ui, services, job.work.clone());
                        }
                    }
                    if Action::new(Icon::Close, "Cancel").show(ui).clicked() {
                        self.cancel(ui, services, &job.id);
                    }
                });
            }
        }
    }

    /// The lines that are shown, cut along with the sound.
    fn said(result: &Reading, edit: Option<&Edit>) -> Vec<Said> {
        let segments = &result.shown().segments;
        match edit {
            Some(edit) => edit.said(segments),
            None => segments
                .iter()
                .enumerate()
                .map(|(index, segment)| Said {
                    index,
                    segment: segment.clone(),
                })
                .collect(),
        }
    }
}

impl Drop for Transcript {
    fn drop(&mut self) {
        self.flush();
    }
}
