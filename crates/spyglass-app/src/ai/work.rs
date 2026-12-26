//! The page "Background work": what runs, waits, failed and is done.
#[cfg(test)]
mod tests;

use crate::{
    ai::{self, download::Outcome, download::Requester, jobs, Watch},
    page::{Page, Wish},
    services::Services,
    theme::{
        self, color, controls,
        widgets::{Action, Look},
    },
    work,
};
use eframe::egui::{self, vec2, CentralPanel, Context, Panel, ScrollArea, Ui, Vec2};
use spyglass_core::{
    ai::{Job, Need},
    registry::Problem,
};
use spyglass_ui_model::{icons::Icon, studio::View};
use std::{collections::VecDeque, path::Path, sync::Arc, time::Duration};

const SIZE: Vec2 = vec2(720.0, 600.0);
/// Older ones are only in the history.
const SHOWN: usize = 20;

enum Act {
    Pause(bool),
    Cancel(String),
    Again(String),
    Forget(String),
    Show(Job),
    Download(Job),
}

#[derive(Default)]
pub struct WorkPage {
    watch: Option<Watch<jobs::Snapshot>>,
    requester: Requester,
    acting: work::Work<()>,
    /// Pressed while something else was still being done.
    next: VecDeque<Act>,
    trouble: Option<String>,
}

fn is_picture(file: &Path) -> bool {
    let extension = file
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default();
    ["png", "jpg", "jpeg", "webp", "bmp"]
        .iter()
        .any(|e| extension.eq_ignore_ascii_case(e))
}

/// The name of a job and, below it, what it does.
fn job_row(ui: &mut Ui, job: &Job, detail: &str, actions: impl FnOnce(&mut Ui)) {
    controls::card(ui, |ui| {
        controls::one_line(ui, &ai::file_name(&job.work.file), true)
            .on_hover_text(job.work.file.display().to_string());
        controls::muted(ui, detail);
        ui.horizontal_wrapped(actions);
    });
}

fn named(ui: &mut Ui, icon: Icon, label: &str, job: &Job) -> bool {
    let name = format!("{label}: {}", ai::file_name(&job.work.file));
    let button = Action::new(icon, label).name(&name);
    button.show(ui).clicked()
}

impl WorkPage {
    fn act(&mut self, ui: &Ui, services: &Arc<Services>, act: Act, wishes: &mut Vec<Wish>) {
        let ctx = ui.ctx().clone();
        self.trouble = None;
        match act {
            Act::Show(job) if is_picture(&job.work.file) && job.work.file.exists() => {
                wishes.push(Wish::Open(View::Edit(job.work.file)));
                return;
            }
            Act::Download(job) => {
                self.requester.ask(&ctx, services, vec![job.work]);
                return;
            }
            _ => {}
        }
        self.next.push_back(act);
        self.go_on(&ctx, services);
    }

    /// Does what was pressed, one after the other.
    fn go_on(&mut self, ctx: &Context, services: &Arc<Services>) {
        if self.acting.is_running() {
            return;
        }
        let Some(act) = self.next.pop_front() else {
            return;
        };
        let services = services.clone();
        self.acting.start(ctx, move |_| {
            let queue = ai::queue(&services);
            let failed = |e: std::io::Error| Problem::new(format!("That did not work: {e}."), "");
            let start = |services: &Services| {
                ai::start(services).map_err(|text| Problem::new(text, "start"))
            };
            match act {
                Act::Pause(on) => {
                    queue.pause(on).map_err(failed)?;
                    if !on {
                        start(&services)?;
                    }
                }
                Act::Cancel(id) => drop(queue.cancel(&id).map_err(failed)?),
                Act::Again(id) => {
                    queue.again(&id).map_err(failed)?;
                    start(&services)?;
                }
                Act::Forget(id) => queue.forget(&id),
                Act::Show(job) => {
                    let shown = services.desktop.show_in_folder(&job.work.file);
                    shown.map_err(|e| Problem::new(format!("{e}."), format!("{e:#}")))?;
                }
                Act::Download(_) => {}
            }
            Ok(())
        });
    }

    fn header(&mut self, ui: &mut Ui, seen: &jobs::Snapshot) -> Option<Act> {
        let mut act = None;
        ui.horizontal_wrapped(|ui| {
            controls::title(ui, "Background work");
            let (icon, label) = match seen.paused {
                true => (Icon::Play, "Continue"),
                false => (Icon::PauseRecording, "Pause"),
            };
            let button = Action::new(icon, label);
            let look = if seen.paused {
                Look::Main
            } else {
                Look::Outlined
            };
            if button.look(look).show(ui).clicked() {
                act = Some(Act::Pause(!seen.paused));
            }
        });
        if seen.paused {
            let text = if seen.running.is_empty() {
                "Paused. Nothing new starts until you choose Continue."
            } else {
                "Paused. The file that runs is finished first."
            };
            controls::announce(&controls::muted(ui, text));
        }
        let memory = match &seen.loaded {
            Some((name, bytes)) if *bytes > 0 => format!("In memory: {name}, {}", ai::size(*bytes)),
            Some((name, _)) => format!("In memory: {name}"),
            None => "Nothing is loaded.".into(),
        };
        controls::muted(ui, &memory);
        act
    }

    fn lists(&mut self, ui: &mut Ui, seen: &jobs::Snapshot) -> Option<Act> {
        let mut act = None;
        if let Some((part, done, all)) = seen.download.filter(|d| d.2 > 0) {
            let text = format!(
                "Downloading {}: {} of {}",
                part.about().name,
                ai::size(done),
                ai::size(all)
            );
            controls::text(ui, &text);
            let percent = (done.saturating_mul(100) / all).clamp(1, 100);
            controls::progress(ui, "Download", percent as u8);
        }
        if let Some(problem) = &seen.download_problem {
            controls::trouble(ui, problem);
        }
        if let Some((job, progress)) = seen.running.first() {
            controls::heading(ui, "Now");
            let (text, percent) = jobs::progress_text(job, progress.as_ref());
            job_row(ui, job, &text, |ui| {
                controls::progress(ui, "Progress", percent);
                if named(ui, Icon::Close, "Cancel", job) {
                    act = Some(Act::Cancel(job.id.clone()));
                }
            });
        }
        if !seen.waiting.is_empty() {
            controls::heading(ui, &format!("Waiting ({})", seen.waiting.len()));
            let why = seen.why_waiting();
            if let Some(Need::Download { .. }) = seen.waiting_for {
                controls::trouble(ui, &format!("{why}."));
                let get = Action::new(Icon::Check, "Download").look(Look::Main);
                if get.show(ui).clicked() {
                    act = seen.waiting.first().cloned().map(Act::Download);
                }
            }
            for (i, job) in seen.waiting.iter().take(SHOWN).enumerate() {
                let detail = match i {
                    0 => format!("{}  ·  {why}", jobs::doing(&job.work)),
                    _ => jobs::doing(&job.work).to_owned(),
                };
                job_row(ui, job, &detail, |ui| {
                    if named(ui, Icon::Close, "Cancel", job) {
                        act = Some(Act::Cancel(job.id.clone()));
                    }
                });
            }
        }
        if !seen.failed.is_empty() {
            controls::heading(ui, "Did not work");
            for job in seen.failed.iter().take(SHOWN) {
                let why = job.problem.as_deref().unwrap_or("It did not work");
                job_row(ui, job, &format!("{why}."), |ui| {
                    if named(ui, Icon::TryAgain, "Try again", job) {
                        act = Some(Act::Again(job.id.clone()));
                    }
                    if named(ui, Icon::Close, "Remove from list", job) {
                        act = Some(Act::Forget(job.id.clone()));
                    }
                });
            }
        }
        if !seen.done.is_empty() {
            controls::heading(ui, "Done");
            for job in seen.done.iter().take(SHOWN) {
                job_row(ui, job, jobs::finished(&job.work), |ui| {
                    if named(ui, Icon::Folder, "Show", job) {
                        act = Some(Act::Show(job.clone()));
                    }
                });
            }
        }
        if !seen.is_busy() && seen.failed.is_empty() && seen.done.is_empty() {
            ui.add_space(24.0);
            ui.vertical_centered(|ui| {
                controls::heading(ui, "Nothing to do");
                controls::muted(
                    ui,
                    "Transcripts and reading that you ask for are shown here while they run.",
                );
            });
        }
        act
    }
}

impl Page for WorkPage {
    fn title(&self) -> String {
        "Background work - Spyglass Capture".into()
    }
    fn size(&self) -> Vec2 {
        SIZE
    }
    fn shows(&self, view: &View) -> bool {
        *view == View::Work
    }

    fn unseen(&mut self) {
        self.watch = None;
    }

    fn show(&mut self, ui: &mut Ui, services: &Arc<Services>) -> Vec<Wish> {
        let ctx = ui.ctx().clone();
        let p = theme::current(&ctx);
        if let Some(done) = self.acting.take() {
            self.trouble = done.err().map(|problem| problem.message);
            if let Some(watch) = &self.watch {
                watch.again();
            }
        }
        self.go_on(&ctx, services);
        if let Some(Outcome::Failed(text)) = self.requester.show(&ctx, services) {
            self.trouble = Some(text);
        }
        let watch = self.watch.get_or_insert_with(|| {
            let queue = ai::queue(services);
            Watch::start(&ctx, Duration::from_secs(1), move || jobs::read(&queue))
        });
        let seen = watch.latest().cloned();
        let frame = |fill| {
            let margin = egui::Margin::symmetric(14, 9);
            egui::Frame::new().fill(color(fill)).inner_margin(margin)
        };
        let mut act = None;
        if let Some(seen) = &seen {
            Panel::top("work top")
                .frame(frame(p.window))
                .show(ui, |ui| act = self.header(ui, seen));
        }
        CentralPanel::default()
            .frame(frame(p.window))
            .show(ui, |ui| {
                ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                    ui.set_max_width(ui.available_width() - 10.0);
                    if let Some(trouble) = &self.trouble {
                        controls::trouble(ui, trouble);
                    }
                    match &seen {
                        Some(seen) => act = self.lists(ui, seen).or(act.take()),
                        None => drop(controls::muted(ui, "Looking...")),
                    }
                });
            });
        let mut wishes = Vec::new();
        if let Some(act) = act {
            self.act(ui, services, act, &mut wishes);
            if let Some(watch) = &self.watch {
                watch.again();
            }
        }
        wishes
    }
}
