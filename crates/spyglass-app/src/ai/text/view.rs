//! What the panel shows, from top to bottom.
use super::{edit, fields, Busy, Seen, TextPanel};
use crate::{
    ai::{self, jobs},
    desktop::Filter,
    history::copy_text,
    services::Services,
    theme::{
        controls,
        widgets::{callout, Action, Look},
    },
};
use eframe::egui::Ui;
use spyglass_core::{
    ai::{Format, State, Want},
    registry::Problem,
};
use spyglass_ui_model::icons::Icon;
use std::sync::Arc;

pub(super) fn show(panel: &mut TextPanel, ui: &mut Ui, services: &Arc<Services>, seen: &Seen) {
    if let Some(trouble) = panel.trouble.clone() {
        controls::trouble(ui, &trouble);
    }
    busy(panel, ui, services, seen);
    if panel.draft.is_some() {
        checks(panel, ui);
    }
    start(panel, ui, services, seen);
    if panel.draft.is_none() {
        return;
    }
    let mut changed = false;
    if let Some(draft) = &mut panel.draft {
        changed |= edit::facts(ui, draft, services);
    }
    changed |= edit::tags(ui, panel, &seen.tags);
    if let Some(draft) = &mut panel.draft {
        changed |= fields::show(ui, draft);
        changed |= edit::pages(ui, draft);
        if changed {
            draft.changes += 1;
            draft.last_change = ui.input(|i| i.time);
            ui.ctx().request_repaint();
        }
    }
    buttons(panel, ui, services);
}

fn busy(panel: &mut TextPanel, ui: &mut Ui, services: &Arc<Services>, seen: &Seen) {
    let ctx = ui.ctx().clone();
    match &seen.busy {
        Some(Busy::Running(job, progress)) => {
            let (text, percent) = jobs::progress_text(job, progress.as_ref());
            controls::announce(&controls::text(ui, &text));
            controls::progress(ui, "Progress", percent);
            if Action::new(Icon::Close, "Cancel").show(ui).clicked() {
                panel.job(&ctx, services, State::Running, &job.id);
            }
        }
        Some(Busy::Waiting(job, why)) => {
            controls::announce(&controls::text(ui, why));
            if Action::new(Icon::Close, "Cancel").show(ui).clicked() {
                panel.job(&ctx, services, State::Waiting, &job.id);
            }
        }
        Some(Busy::Failed(job)) => {
            let why = job.problem.as_deref().unwrap_or("It did not work");
            controls::trouble(ui, &format!("{why}."));
            if Action::new(Icon::TryAgain, "Try again").show(ui).clicked() {
                panel.job(&ctx, services, State::Failed, &job.id);
            }
        }
        None => {}
    }
}

fn checks(panel: &mut TextPanel, ui: &mut Ui) {
    let Some(draft) = &panel.draft else { return };
    let result = &draft.result;
    if result.reviewed {
        controls::muted(ui, "Checked by you.");
        return;
    }
    let mut right = false;
    if result.needs_check() {
        let mut sentences = result.checks.clone();
        let pages = result.found.pages.iter();
        sentences.extend(
            pages.filter_map(|p| p.check.as_ref().map(|c| format!("Page {}: {c}", p.number))),
        );
        let body = sentences.join("\n");
        callout(ui, Icon::Warning, "Please check this", &body, |ui| {
            right = Action::new(Icon::Check, "Looks right").show(ui).clicked();
        });
    } else {
        right = Action::new(Icon::Check, "Looks right").show(ui).clicked();
    }
    if right {
        panel.change_result(|result| result.reviewed = true);
    }
}

/// The buttons for what was not done yet, and where it is done.
fn start(panel: &mut TextPanel, ui: &mut Ui, services: &Arc<Services>, seen: &Seen) {
    let ctx = ui.ctx().clone();
    let shown = panel.draft.as_ref().map(|d| &d.shown);
    let text = shown.is_none_or(|s| s.pages.is_empty());
    let describe = shown.is_none_or(|s| s.description.is_empty() && s.tags.is_empty());
    let running = matches!(seen.busy, Some(Busy::Running(..) | Busy::Waiting(..)));
    if running || !(text || describe) {
        return;
    }
    if panel.draft.is_none() {
        controls::muted(
            ui,
            "Nothing was read yet. It happens on this computer, unless you choose otherwise.",
        );
    }
    let settings = services.settings.get().ai;
    if let Some(service) = settings.online.service {
        let mut online = panel.online.unwrap_or(settings.online.first);
        let with = format!("With {}", service.label());
        let options = [(false, "On this computer"), (true, with.as_str())];
        if controls::choices(ui, "Where", &mut online, &options) {
            panel.online = Some(online);
        }
    }
    let main = |has: bool| if has { Look::Outlined } else { Look::Main };
    ui.horizontal_wrapped(|ui| {
        if text {
            let get = Action::new(Icon::CaptureText, "Get the text");
            if get.look(main(!describe && !text)).show(ui).clicked() {
                panel.run(&ctx, services, Want::Text);
            }
        }
        if describe {
            let tag = Action::new(Icon::Edit, "Describe and tag");
            if tag.show(ui).clicked() {
                panel.run(&ctx, services, Want::Describe);
            }
        }
    });
}

fn buttons(panel: &mut TextPanel, ui: &mut Ui, services: &Arc<Services>) {
    let ctx = ui.ctx().clone();
    let Some(draft) = &panel.draft else { return };
    let corrected = draft.result.corrected.is_some() || draft.is_dirty();
    let has_text = !draft.shown.plain().is_empty();
    ui.add_space(8.0);
    let mut back = false;
    let (mut copy, mut save) = (false, false);
    ui.horizontal_wrapped(|ui| {
        if has_text {
            copy = Action::new(Icon::Copy, "Copy text").show(ui).clicked();
        }
        save = Action::new(Icon::SaveAs, "Save as").show(ui).clicked();
        if corrected {
            back = Action::new(Icon::TryAgain, "Back to what was found")
                .show(ui)
                .clicked();
        }
    });
    if let Some(notice) = &panel.notice {
        controls::announce(&controls::muted(ui, notice));
    }
    if !draft.result.made.engines.is_empty() {
        let by = draft.result.made.engines.join(", ");
        controls::muted(ui, &format!("Made by {by}."));
    }
    if copy {
        let text = draft.shown.plain();
        let services = services.clone();
        panel.acting.start(&ctx, move |_| {
            copy_text(&services, &text)?;
            Ok("Copied. You can paste it now.".into())
        });
    } else if save {
        panel.flush();
        save_as(panel, &ctx, services);
    } else if back {
        panel.change_result(|result| result.corrected = None);
    }
}

fn filter(format: Format) -> Filter {
    let extensions: &[&str] = match format {
        Format::Md => &["md"],
        Format::Json => &["json"],
        Format::Xml => &["xml"],
    };
    (format.label(), extensions)
}

fn save_as(panel: &mut TextPanel, ctx: &eframe::egui::Context, services: &Arc<Services>) {
    let Some(draft) = &panel.draft else { return };
    if panel.acting.is_running() {
        return;
    }
    let result = draft.result.clone();
    let services = services.clone();
    panel.acting.start(ctx, move |_| {
        let usual = services.settings.get().ai.format;
        let mut formats = vec![usual];
        formats.extend(Format::ALL.into_iter().filter(|f| *f != usual));
        let filters: Vec<Filter> = formats.iter().map(|f| filter(*f)).collect();
        let name = ai::file_name(&result.original);
        let start = result
            .original
            .with_file_name(format!("{name}.{}", usual.extension()));
        let chosen = services
            .desktop
            .choose_new_file("Save the text as", &start, &filters)
            .map_err(|e| Problem::new(format!("{e}."), format!("{e:#}")))?;
        let Some(file) = chosen else {
            return Ok(String::new());
        };
        let format = Format::ALL
            .into_iter()
            .find(|f| {
                file.extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case(f.extension()))
            })
            .unwrap_or(usual);
        spyglass_core::files::write_atomic(&file, format.write(&result).as_bytes()).map_err(
            |e| {
                let text = format!(
                    "It could not be saved as {}. Choose another folder.",
                    file.display()
                );
                Problem::new(text, e.to_string())
            },
        )?;
        Ok(format!("Saved as {}", file.display()))
    });
}
