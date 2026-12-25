//! Adds a plugin or destination file. The permission window shows only what Spyglass itself read
//! from the file.
use crate::{
    page::Notice,
    services::Services,
    theme::{
        controls::{self, dialog, muted, text},
        widgets::{Action, Look},
    },
    work::Work,
};
use eframe::egui::Context;
use spyglass_core::registry::Problem;
use spyglass_share::{
    package::{Candidate, Facts, PackageLimits},
    sxcu,
};
use spyglass_ui_model::icons::Icon;
use std::io::Read;
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

/// What the file dialog offers.
pub const FILES: (&str, &[&str]) = ("Plugins and destinations", &["spyglass-plugin", "sxcu"]);

pub struct Checked {
    candidate: Candidate,
    facts: Facts,
}

enum Step {
    Checking(Work<Option<Box<Checked>>>),
    Asking(Box<Checked>),
    Adding(String, Work<String>),
    Failed(Problem),
}

/// From the chosen file to an installed plugin.
#[derive(Default)]
pub struct Installer(Option<Step>);

fn check(services: &Services, path: &Path) -> Result<Checked, Problem> {
    let is_sxcu = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("sxcu"));
    let mut candidate = if is_sxcu {
        // One byte more than the import accepts, so it can say that the file is too big.
        let mut bytes = Vec::new();
        std::fs::File::open(path)
            .and_then(|file| file.take((1 << 20) + 1).read_to_end(&mut bytes))
            .map_err(|e| Problem::new("The file cannot be opened.", e.to_string()))?;
        Candidate::from_sxcu(sxcu::import(&bytes)?)
    } else {
        Candidate::open(path, &PackageLimits::default())?
    };
    if !candidate.manifest.effects.is_empty() {
        let host = services.host.as_ref().ok_or_else(|| {
            let text = "Plugins with effects do not work in this copy of Spyglass.";
            Problem::new(text, "no plugin worker")
        })?;
        candidate.check_effects(host)?;
    }
    let facts = services.plugins.facts(&candidate)?;
    Ok(Checked { candidate, facts })
}

impl Installer {
    pub fn is_open(&self) -> bool {
        self.0.is_some()
    }

    /// `None` while a plugin is being added. False when that failed, once. The window may not be
    /// drawn at this moment, so the result is taken here as well.
    pub fn finish(&mut self) -> Option<bool> {
        let Some(Step::Adding(_, work)) = &mut self.0 else {
            return Some(true);
        };
        match work.take()? {
            Ok(_) => {
                self.0 = None;
                Some(true)
            }
            Err(problem) => {
                self.0 = Some(Step::Failed(problem));
                Some(false)
            }
        }
    }

    pub fn choose(&mut self, ctx: &Context, services: &Arc<Services>) {
        let services = services.clone();
        let mut work = Work::default();
        work.start(ctx, move |_| {
            let file = services
                .desktop
                .choose_file("Add a plugin or destination", FILES);
            let checked = file.map(|file| check(&services, &file)).transpose()?;
            Ok(checked.map(Box::new))
        });
        self.0 = Some(Step::Checking(work));
    }

    pub fn open(&mut self, ctx: &Context, services: &Arc<Services>, file: PathBuf) {
        let services = services.clone();
        let mut work = Work::default();
        work.start(ctx, move |_| {
            check(&services, &file).map(|checked| Some(Box::new(checked)))
        });
        self.0 = Some(Step::Checking(work));
    }

    /// Also takes a file that was dropped on the window. Returns the id of a plugin that was
    /// just added.
    pub fn show(
        &mut self,
        ctx: &Context,
        services: &Arc<Services>,
        said: &mut Notice,
    ) -> Option<String> {
        let dropped = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .next()
        });
        if let Some(file) = dropped.filter(|_| self.0.is_none()) {
            self.open(ctx, services, file);
        }
        let (next, added) = match self.0.take()? {
            Step::Checking(mut work) => match work.take() {
                None => (Some(Step::Checking(work)), None),
                Some(Ok(None)) => (None, None),
                Some(Ok(Some(checked))) => (Some(Step::Asking(checked)), None),
                Some(Err(problem)) => (Some(Step::Failed(problem)), None),
            },
            Step::Asking(checked) => match ask(ctx, &checked.facts) {
                None => (Some(Step::Asking(checked)), None),
                Some(false) => (None, None),
                Some(true) => (Some(add(ctx, services, *checked)), None),
            },
            Step::Adding(name, mut work) => match work.take() {
                None => (Some(Step::Adding(name, work)), None),
                Some(Ok(id)) => {
                    said.set(format!("{name} is ready. Nothing was sent."));
                    (None, Some(id))
                }
                Some(Err(problem)) => (Some(Step::Failed(problem)), None),
            },
            Step::Failed(problem) => {
                let (close, closed) =
                    dialog(ctx, "plugin problem", "This file was not added", |ui| {
                        text(ui, &problem.message);
                        ui.add_space(2.0);
                        muted(
                            ui,
                            "Nothing was changed. Ask the maker of the file for another version.",
                        );
                        ui.add_space(8.0);
                        let close = Action::new(Icon::Close, "Close").show(ui);
                        controls::start_here(&close);
                        close.clicked()
                    });
                let keep = !close && !closed;
                (keep.then_some(Step::Failed(problem)), None)
            }
        };
        self.0 = next;
        added
    }
}

fn add(ctx: &Context, services: &Arc<Services>, checked: Checked) -> Step {
    let services = services.clone();
    let Checked { candidate, facts } = checked;
    let name = facts.name.clone();
    let mut work = Work::default();
    work.start(ctx, move |_| {
        let approvals = facts.approve_all();
        let added = services
            .plugins
            .install(candidate, &approvals, &*services.secrets)?;
        services.reload_tools();
        Ok(added.id)
    });
    Step::Adding(name, work)
}

/// `None` while the user reads.
fn ask(ctx: &Context, facts: &Facts) -> Option<bool> {
    let heading = match facts.replaces {
        Some(_) => format!("Update \"{}\"?", facts.name),
        None => format!("Add \"{}\"?", facts.name),
    };
    let (answer, closed) = dialog(ctx, "permission", &heading, |ui| {
        let publisher = match facts.publisher.trim() {
            "" => "an unknown maker",
            name => name,
        };
        text(ui, &format!("From: {publisher} (not verified)"));
        let version = match facts.replaces {
            Some(old) => format!("Version {} replaces version {old}.", facts.version),
            None => format!("Version {}", facts.version),
        };
        muted(ui, &version);
        if facts.asks_more {
            controls::trouble(ui, "It asks for more than the version you have now.");
        }
        ui.add_space(6.0);
        for sentence in facts.sentences() {
            ui.horizontal_top(|ui| {
                text(ui, "•");
                text(ui, &sentence);
            });
        }
        ui.add_space(6.0);
        muted(ui, "Nothing is sent until you choose Share.");
        ui.add_space(8.0);
        let mut answer = None;
        ui.horizontal_wrapped(|ui| {
            let label = if facts.replaces.is_some() {
                "Update"
            } else {
                "Add"
            };
            if Action::new(Icon::Check, label)
                .look(Look::Main)
                .show(ui)
                .clicked()
            {
                answer = Some(true);
            }
            // Enter must not add something that nobody read.
            let cancel = Action::new(Icon::Close, "Cancel").show(ui);
            controls::start_here(&cancel);
            if cancel.clicked() {
                answer = Some(false);
            }
        });
        answer
    });
    answer.or(closed.then_some(false))
}
