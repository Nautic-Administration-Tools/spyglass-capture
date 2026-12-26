//! The four steps.
use super::{Form, RulesPage, Scan, Then};
use crate::{
    ai::{self, text::area},
    page::Wish,
    services::Services,
    theme::{
        self, color, controls,
        widgets::{callout, Action, Look},
    },
};
use eframe::egui::{self, CentralPanel, Panel, ScrollArea, Ui};
use spyglass_core::ai::{
    rules::{Field, FieldKind, MAX_EXAMPLES},
    Format, TextLevel,
};
use spyglass_ui_model::{icons::Icon, studio::View};
use std::sync::Arc;

pub(super) fn show(page: &mut RulesPage, ui: &mut Ui, services: &Arc<Services>) -> Vec<Wish> {
    let ctx = ui.ctx().clone();
    let p = theme::current(&ctx);
    let frame = |fill| {
        let margin = egui::Margin::symmetric(14, 9);
        egui::Frame::new().fill(color(fill)).inner_margin(margin)
    };
    let mut wishes = Vec::new();
    if page.loaded.is_some() {
        Panel::bottom("rules state")
            .frame(frame(p.base))
            .show(ui, |ui| state(page, ui, services, &mut wishes));
    }
    CentralPanel::default()
        .frame(frame(p.window))
        .show(ui, |ui| {
            ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                ui.set_max_width(ui.available_width() - 10.0);
                controls::title(ui, "Folder rules");
                controls::muted(
                ui,
                "Spyglass reads the files of a folder and writes down what you ask for, on this \
                 computer.",
            );
                ui.add_space(8.0);
                folder(page, ui, services);
                if page.loaded.is_some() {
                    outcome(page, ui, services);
                    try_it(page, ui, services);
                    watch(page, ui, services);
                }
            });
        });
    ask_about_files(page, &ctx, services);
    wishes
}

fn state(page: &mut RulesPage, ui: &mut Ui, services: &Arc<Services>, wishes: &mut Vec<Wish>) {
    let ctx = ui.ctx().clone();
    if let Some(trouble) = &page.trouble {
        controls::trouble(ui, trouble);
    }
    if let Some(notice) = &page.notice {
        controls::announce(&controls::muted(ui, notice));
    }
    ui.horizontal_wrapped(|ui| {
        let Some(loaded) = &page.loaded else { return };
        let changed = !loaded.saved || loaded.form != page.saved;
        let wrong = loaded.form.rules().check().err();
        let save = Action::new(Icon::Check, "Save the rules");
        let enabled = changed && wrong.is_none();
        let save = ui.add_enabled_ui(enabled, |ui| save.show(ui)).inner;
        if save.clicked() {
            page.save(&ctx, services, Then::Nothing);
        }
        if Action::new(Icon::Working, "Background work")
            .look(Look::Quiet)
            .show(ui)
            .clicked()
        {
            wishes.push(Wish::Open(View::Work));
        }
        match wrong {
            Some(wrong) => controls::trouble(ui, &format!("Check this: {wrong}.")),
            None if changed => drop(controls::muted(ui, "Not saved yet.")),
            None => {}
        }
    });
}

fn step(ui: &mut Ui, title: &str, content: impl FnOnce(&mut Ui)) {
    controls::heading(ui, title);
    controls::card(ui, content);
    ui.add_space(10.0);
}

fn folder(page: &mut RulesPage, ui: &mut Ui, services: &Arc<Services>) {
    step(ui, "1. The folder", |ui| {
        let ctx = ui.ctx().clone();
        match &page.folder {
            Some(folder) => drop(controls::text(ui, &folder.display().to_string())),
            None => drop(controls::muted(ui, "Choose the folder with your files.")),
        }
        let look = match page.folder {
            Some(_) => Look::Outlined,
            None => Look::Main,
        };
        let choose = Action::new(Icon::Folder, "Choose a folder").look(look);
        if choose.show(ui).clicked() {
            page.choose(&ctx, services, true);
        }
        if let Some(problem) = page.loaded.as_ref().and_then(|l| l.problem.as_ref()) {
            let body = format!("{problem}.\nSaving replaces the file with what you see here.");
            callout(ui, Icon::Warning, "The rules have a mistake", &body, |_| {});
        }
    });
}

fn field_row(ui: &mut Ui, i: usize, field: &mut Field, columns: &mut String) -> bool {
    let mut remove = false;
    let n = i + 1;
    controls::card(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            let name = format!("Name of field {n}");
            controls::field(ui, &name, &mut field.name, "Name", 160.0);
            let kinds = FieldKind::ALL.map(|k| (k, k.label().to_owned()));
            let label = format!("Type of field {n}");
            controls::dropdown(ui, &label, 90.0, &mut field.kind, &kinds);
            let label = format!("Field {n} must be there");
            controls::switch(ui, &mut field.required, &label);
            controls::muted(ui, "Must be there");
            let name = format!("Remove field {n}");
            let button = Action::new(Icon::Delete, "Remove").name(&name);
            remove = button.look(Look::Quiet).show(ui).clicked();
        });
        let width = ui.available_width();
        let name = format!("What field {n} means");
        let hint = "What it means and where it is";
        controls::field(ui, &name, &mut field.description, hint, width);
        if field.kind == FieldKind::Table {
            let name = format!("Columns of field {n}");
            let hint = "Columns, separated by commas";
            controls::field(ui, &name, columns, hint, width);
        }
    });
    remove
}

fn outcome(page: &mut RulesPage, ui: &mut Ui, _services: &Arc<Services>) {
    let Some(loaded) = &mut page.loaded else {
        return;
    };
    let Form {
        rules,
        files,
        columns,
    } = &mut loaded.form;
    step(ui, "2. What should come out", |ui| {
        let width = ui.available_width();
        controls::muted(ui, "Format of the files that are written");
        let formats = Format::ALL.map(|f| (f, f.label()));
        controls::choices(ui, "Format", &mut rules.output, &formats);
        controls::muted(ui, "How carefully text is read");
        let levels = [(TextLevel::Quick, "Quick"), (TextLevel::Careful, "Careful")];
        controls::choices(ui, "Text", &mut rules.text, &levels);
        if !rules.fields.is_empty() {
            controls::muted(ui, "Values are always found with the careful reading.");
        }
        ui.horizontal(|ui| {
            controls::switch(ui, &mut rules.describe, "Describe and tag each file");
            controls::text(ui, "Describe and tag each file");
        });
        controls::muted(ui, "What to know about these files, in your own words");
        area(ui, "Instructions", &mut rules.instructions, 2);
        ui.add_space(4.0);
        controls::muted(ui, "Values to find in each file");
        let mut gone = None;
        for (i, (field, columns)) in rules.fields.iter_mut().zip(columns.iter_mut()).enumerate() {
            ui.push_id(i, |ui| {
                if field_row(ui, i, field, columns) {
                    gone = Some(i);
                }
            });
        }
        if let Some(i) = gone {
            rules.fields.remove(i);
            columns.remove(i);
        }
        if Action::new(Icon::Add, "Add a value to find")
            .show(ui)
            .clicked()
        {
            rules.fields.push(Field::default());
            columns.push(String::new());
        }
        ui.add_space(4.0);
        controls::muted(ui, "Which files, separated by commas");
        controls::field(ui, "Which files", files, "*.pdf, *.png", width);
        controls::muted(
            ui,
            "Folder for the outcome, inside this one. Empty: beside each file.",
        );
        controls::field(ui, "Output folder", &mut rules.output_folder, "", width);
    });
}

fn try_it(page: &mut RulesPage, ui: &mut Ui, services: &Arc<Services>) {
    let ctx = ui.ctx().clone();
    let examples = page
        .loaded
        .as_ref()
        .map_or(0, |l| l.form.rules.examples.len());
    let mut choose = false;
    let mut keep = false;
    step(ui, "3. Try it on a file", |ui| {
        controls::muted(
            ui,
            "See what comes out, and correct it before you switch on watching.",
        );
        let button = Action::new(Icon::Play, "Try it on a file").look(Look::Main);
        choose = button.show(ui).clicked();
        let Some((file, panel)) = &mut page.tried else {
            return;
        };
        ui.add_space(6.0);
        controls::text(ui, &ai::file_name(file));
        let wide = ui.available_width() > 600.0;
        let texture = page.preview.as_ref().filter(|(shown, _)| shown == file);
        let texture = texture.and_then(|(_, t)| t.as_ref());
        let picture = |ui: &mut Ui, width: f32| {
            if let Some(texture) = texture {
                let size = texture.resolution_vec2();
                let scale = (width / size.x).min(360.0 / size.y).min(1.0);
                ui.image((texture.id(), size * scale));
            }
        };
        match wide {
            true => {
                let half = ui.available_width() * 0.42;
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(half);
                        picture(ui, half);
                    });
                    ui.vertical(|ui| {
                        panel.show(ui, services);
                    });
                });
            }
            false => {
                picture(ui, ui.available_width());
                panel.show(ui, services);
            }
        }
        ui.add_space(6.0);
        let room = examples < MAX_EXAMPLES;
        let button = Action::new(Icon::Add, "Use as an example");
        keep = ui
            .add_enabled_ui(room, |ui| button.show(ui))
            .inner
            .clicked();
    });
    if examples > 0 {
        controls::muted(
            ui,
            &format!("{examples} of {MAX_EXAMPLES} examples are used."),
        );
        ui.add_space(8.0);
    }
    if choose {
        page.choose(&ctx, services, false);
    }
    if keep {
        page.use_as_example(&ctx, services);
    }
}

fn watch(page: &mut RulesPage, ui: &mut Ui, services: &Arc<Services>) {
    let ctx = ui.ctx().clone();
    let watched = page.watched(services);
    step(ui, "4. Convert new files by themselves", |ui| {
        let mut on = watched;
        ui.horizontal_wrapped(|ui| {
            let name = "Convert new files in this folder by themselves";
            if controls::switch(ui, &mut on, name).changed() {
                match on {
                    true => page.save(&ctx, services, Then::Watch),
                    false => page.stop_watching(services),
                }
            }
            controls::text(ui, name);
        });
        if watched {
            controls::muted(
                ui,
                "After a change of the rules, files that are done stay as they are.",
            );
            if Action::new(Icon::TryAgain, "Convert all files again")
                .show(ui)
                .clicked()
            {
                page.again(&ctx, services);
            }
        }
    });
}

fn ask_about_files(page: &mut RulesPage, ctx: &egui::Context, services: &Arc<Services>) {
    let Some(there) = page.there else { return };
    let files = match there {
        1 => "1 file is".to_owned(),
        n => format!("{n} files are"),
    };
    let (answer, closed) = controls::dialog(ctx, "files there", "Files that are there", |ui| {
        controls::text(
            ui,
            &format!("{files} already in this folder. Convert them too?"),
        );
        ui.add_space(8.0);
        let mut answer = None;
        ui.horizontal_wrapped(|ui| {
            let new = Action::new(Icon::Check, "Only new files").look(Look::Main);
            let new = new.show(ui);
            controls::start_here(&new);
            if new.clicked() {
                answer = Some(Scan::Skip);
            }
            if Action::new(Icon::Working, "Convert them too")
                .show(ui)
                .clicked()
            {
                answer = Some(Scan::New);
            }
        });
        answer
    });
    if let Some(scan) = answer {
        page.watch(ctx, services, scan);
    } else if closed {
        page.there = None;
        ctx.request_repaint();
    }
}
