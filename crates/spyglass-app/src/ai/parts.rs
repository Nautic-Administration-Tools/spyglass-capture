//! What is on this computer to read and transcribe with, in the settings: get it or remove it.
use crate::{
    ai::{self, Watch},
    services::Services,
    theme::{
        controls,
        widgets::{Action, Look},
    },
    work::Work,
};
use eframe::egui::{Context, Ui};
use spyglass_core::{ai::Part, registry::Problem};
use spyglass_ui_model::icons::Icon;
use std::{collections::VecDeque, sync::Arc, time::Duration};

#[derive(Clone, PartialEq)]
struct Seen {
    /// Ready and agreed to, in the order of `Part::ALL`.
    parts: Vec<(bool, bool)>,
    download: Option<(Part, u64, u64)>,
    problem: Option<String>,
}

#[derive(Default)]
pub struct PartsList {
    watch: Option<Watch<Seen>>,
    acting: Work<()>,
    /// Pressed while something else was still being done.
    next: VecDeque<(Part, Act)>,
    trouble: Option<String>,
}

enum Act {
    Get,
    Stop,
    Remove,
}

impl PartsList {
    pub fn unseen(&mut self) {
        self.watch = None;
    }

    pub fn show(&mut self, ui: &mut Ui, services: &Arc<Services>) {
        if let Some(done) = self.acting.take() {
            self.trouble = done.err().map(|problem| problem.message);
            if let Some(watch) = &self.watch {
                watch.again();
            }
        }
        let ctx = ui.ctx().clone();
        self.go_on(&ctx, services);
        let watch = self.watch.get_or_insert_with(|| {
            let (queue, folder) = (ai::queue(services), services.paths.ai());
            Watch::start(&ctx, Duration::from_secs(1), move || {
                let status = queue.status();
                let parts = Part::ALL.map(|p| (p.is_ready(&folder), p.is_agreed(&folder)));
                Seen {
                    parts: parts.to_vec(),
                    download: status.download,
                    problem: status.download_problem,
                }
            })
        });
        let Some(seen) = watch.latest().cloned() else {
            controls::muted(ui, "Looking...");
            return;
        };
        if let Some(problem) = &seen.problem {
            controls::trouble(ui, problem);
        }
        if let Some(trouble) = &self.trouble {
            controls::trouble(ui, trouble);
        }
        let mut chosen = None;
        for (part, &(ready, agreed)) in Part::ALL.iter().zip(&seen.parts) {
            let about = part.about();
            let size = ai::size(part.bytes());
            ui.add_space(4.0);
            controls::text(ui, about.name);
            let state = match seen.download {
                _ if ready => format!("{size}, on this computer"),
                Some((now, done, all)) if now == *part && agreed => {
                    format!("Downloading: {} of {}", ai::size(done), ai::size(all))
                }
                _ if agreed => format!("{size}, waiting to be downloaded"),
                _ => size,
            };
            controls::muted(ui, &format!("{state}  ·  Licence: {}", about.licence));
            let (icon, label, act) = match (ready, agreed) {
                (true, _) => (Icon::Delete, "Remove", Act::Remove),
                (false, true) => (Icon::Close, "Stop", Act::Stop),
                (false, false) => (Icon::Add, "Download", Act::Get),
            };
            let name = format!("{label} {}", about.name);
            let button = Action::new(icon, label).name(&name).look(Look::Quiet);
            if button.show(ui).clicked() {
                chosen = Some((*part, act));
            }
        }
        if let Some((part, act)) = chosen {
            self.trouble = None;
            self.next.push_back((part, act));
            self.go_on(&ctx, services);
        }
    }

    /// Does what was pressed, one after the other.
    fn go_on(&mut self, ctx: &Context, services: &Arc<Services>) {
        if self.acting.is_running() {
            return;
        }
        let Some((part, act)) = self.next.pop_front() else {
            return;
        };
        let services = services.clone();
        self.acting.start(ctx, move |_| {
            let folder = services.paths.ai();
            let failed = |e: std::io::Error| {
                Problem::new(
                    format!("That did not work: {e}. Close what uses it and try again."),
                    "part",
                )
            };
            match act {
                Act::Get => {
                    Part::agree(&[part], &folder).map_err(failed)?;
                    ai::start(&services).map_err(|text| Problem::new(text, "start"))?;
                }
                Act::Stop => part.withdraw(&folder),
                Act::Remove => {
                    part.withdraw(&folder);
                    part.remove(&folder).map_err(failed)?;
                }
            }
            Ok(())
        });
    }
}
