//! What the share window shows in each step.
use super::{place, SharePage, Step};
use crate::{
    fields::{self, Edited},
    history::copy_image,
    page::Wish,
    plugins::{is_key, store_key, KEY_PLACE},
    services::Services,
    theme::{
        self, color,
        controls::{self, chip, heading, muted, text},
        widgets::{callout, Action, Look},
        RADIUS,
    },
};
use eframe::egui::{self, vec2, Color32, Rect, Sense, Ui};
use spyglass_core::registry::{Disclosure, Problem, Shared};
use spyglass_share::http::PRIVATE_NETWORK;
use spyglass_ui_model::icons::Icon;
use std::sync::Arc;

impl SharePage {
    pub(super) fn picture_line(&self, ui: &mut Ui) {
        let p = theme::current(ui.ctx());
        ui.horizontal_top(|ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(112.0, 70.0), Sense::hover());
            ui.painter().rect_filled(rect, RADIUS, color(p.base));
            if let Some(preview) = &self.preview {
                let size = preview.resolution_vec2();
                let scale = (rect.width() / size.x).min(rect.height() / size.y).min(1.0);
                let at = Rect::from_center_size(rect.center(), size * scale);
                let all = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
                ui.painter().image(preview.id(), at, all, Color32::WHITE);
            }
            ui.vertical(|ui| {
                controls::title(ui, "Share this picture");
                match &self.picture {
                    Some(picture) => {
                        controls::one_line(ui, &picture.name, false);
                        let (w, h) = (picture.image.width(), picture.image.height());
                        muted(ui, &format!("{w} × {h}, with everything you drew or hid"));
                    }
                    None if self.unusable.is_none() => drop(muted(ui, "Making the picture...")),
                    None => {}
                }
            });
        });
    }

    pub(super) fn step_view(&mut self, ui: &mut Ui, services: &Arc<Services>) -> Vec<Wish> {
        if let Some(problem) = &self.unusable {
            let title = "This picture cannot be shared now";
            callout(ui, Icon::Warning, title, &problem.message, |_| {});
            return Vec::new();
        }
        if let Some(trouble) = &self.trouble {
            controls::trouble(ui, trouble);
            ui.add_space(4.0);
        }
        // Taken out, so that the views can change it.
        match std::mem::replace(&mut self.step, Step::Choosing) {
            Step::Choosing => self.choosing(ui, services),
            Step::Asking(what) => {
                self.step = Step::Asking(what.clone());
                self.asking(ui, services, &what);
            }
            Step::Sending(work) => {
                let to = self.place.as_ref().map_or("", |place| place.label());
                heading(ui, &format!("Sending to {to}"));
                controls::progress(ui, "Sending", work.percent());
                ui.add_space(4.0);
                if Action::new(Icon::Close, "Cancel").show(ui).clicked() {
                    work.cancel();
                }
                self.step = Step::Sending(work);
            }
            Step::Done(shared) => {
                let (back, wishes) = self.done(ui, services, &shared);
                if !back {
                    self.step = Step::Done(shared);
                }
                return wishes;
            }
            Step::Failed(problem) => {
                self.step = Step::Failed(problem.clone());
                self.failed(ui, services, &problem);
            }
        }
        Vec::new()
    }

    fn choosing(&mut self, ui: &mut Ui, services: &Arc<Services>) {
        let ctx = ui.ctx().clone();
        let all = place::all(services);
        if all.is_empty() {
            return self.first_time(ui, services);
        }
        heading(ui, "Where to?");
        let chosen = self.place.as_ref().map(|place| place.id().to_owned());
        ui.horizontal_wrapped(|ui| {
            for (id, label) in &all {
                let on = chosen.as_ref() == Some(id);
                if chip(ui, label, &format!("Destination: {label}"), on).clicked() && !on {
                    self.choose(&ctx, services, id.clone());
                }
            }
            if !all
                .iter()
                .any(|(id, _)| id == spyglass_share::folder::FOLDER_ID)
            {
                let folder = Action::new(Icon::Folder, "Use a folder").look(Look::Quiet);
                if folder.show(ui).clicked() {
                    self.pick_folder(ui, services);
                }
            }
            let add = Action::new(Icon::Add, "Add from file").look(Look::Quiet);
            if add.show(ui).clicked() {
                self.installer.choose(&ctx, services);
            }
        });
        ui.add_space(6.0);
        if self.place.is_none() {
            muted(
                ui,
                "Choose a destination to see who can open the picture there.",
            );
            return;
        }
        controls::card(ui, |ui| self.details(ui, services));
        ui.add_space(8.0);
        let Some(place) = &self.place else { return };
        let missing = place.missing();
        let takes = ["image/png", "image/jpeg", "image/webp"];
        let refuses = !takes.iter().any(|kind| place.destination.accepts(kind));
        let ready = missing.is_none() && !refuses && self.picture.is_some();
        let label = match place.is_folder() {
            true => "Save a copy there".to_owned(),
            false => format!("Share to {}", place.label()),
        };
        let button = Action::new(Icon::Share, &label).look(Look::Main);
        let pressed = ui.add_enabled_ui(ready, |ui| button.show(ui).clicked());
        if let Some(missing) = missing {
            muted(ui, &missing);
        } else if refuses {
            muted(ui, "This destination does not take pictures.");
        }
        if pressed.inner {
            self.share(&ctx, services);
        }
    }

    /// Where the picture goes and what this destination needs.
    fn details(&mut self, ui: &mut Ui, services: &Arc<Services>) {
        let Some(place) = &mut self.place else { return };
        let what = place.disclosure();
        if place.is_folder() {
            text(ui, &format!("Goes to the folder {}", what.target));
            muted(ui, &format!("{}.", what.audience));
            if what.leaves_computer {
                muted(ui, "This folder is on another computer.");
            }
            if Action::new(Icon::Folder, "Choose another folder")
                .show(ui)
                .clicked()
            {
                self.pick_folder(ui, services);
            }
            return;
        }
        text(ui, &format!("Goes to the server {}", what.target));
        muted(ui, &format!("{}.", what.audience));
        // Only what is still missing: everything else is on the Plugins page.
        let open: Vec<_> = place
            .settings()
            .iter()
            .filter(|s| is_key(s) && !place.keys.stored.contains(&s.id))
            .cloned()
            .collect();
        if open.is_empty() {
            return;
        }
        ui.add_space(4.0);
        let edited = fields::show(ui, &open, &mut place.values, &mut place.keys);
        muted(ui, KEY_PLACE);
        let Some(plugin) = place.plugin().map(str::to_owned) else {
            return;
        };
        for edited in edited {
            if let Edited::StoreKey { field, .. } = &edited {
                place.keys.stored.insert(field.clone());
            }
            let (services, plugin) = (services.clone(), plugin.clone());
            self.storing
                .start(ui.ctx(), move |_| store_key(&services, &plugin, edited));
        }
    }

    fn pick_folder(&mut self, ui: &Ui, services: &Arc<Services>) {
        if self.folder.is_running() {
            return;
        }
        let services = services.clone();
        self.folder.start(ui.ctx(), move |_| {
            let title = "Where should the copies go?";
            Ok(services.desktop.choose_folder(title, None))
        });
    }

    fn first_time(&mut self, ui: &mut Ui, services: &Arc<Services>) {
        let ctx = ui.ctx().clone();
        heading(ui, "Choose where your pictures may go");
        muted(
            ui,
            "You choose this once. Later, Share offers the same destination.",
        );
        ui.add_space(4.0);
        controls::card(ui, |ui| {
            heading(ui, "A folder");
            text(
                ui,
                "For example a folder that you share with your team. Spyglass puts a copy in it.",
            );
            if Action::new(Icon::Folder, "Choose folder")
                .look(Look::Main)
                .show(ui)
                .clicked()
            {
                self.pick_folder(ui, services);
            }
        });
        ui.add_space(6.0);
        controls::card(ui, |ui| {
            heading(ui, "A website or server");
            text(ui, "Add a destination file. It ends in .sxcu, as for ShareX, or in .spyglass-plugin. You get it from the website or from the person who runs the server.");
            if Action::new(Icon::Add, "Add from file").show(ui).clicked() {
                self.installer.choose(&ctx, services);
            }
        });
        // Most people who come here want to send it to somebody.
        let Some(picture) = self.picture.clone() else {
            return;
        };
        ui.add_space(6.0);
        controls::card(ui, |ui| {
            heading(ui, "An email or chat");
            text(ui, "Copy the picture and paste it there with Ctrl + V.");
            let copy = Action::new(Icon::Copy, "Copy").name("Copy the picture");
            if copy.show(ui).clicked() {
                let services = services.clone();
                self.copying
                    .start(&ctx, move |_| copy_image(&services, &picture));
            }
        });
    }

    fn asking(&mut self, ui: &mut Ui, services: &Arc<Services>, what: &Disclosure) {
        let ctx = ui.ctx().clone();
        let p = theme::current(&ctx);
        let label = self.place.as_ref().map_or("", |place| place.label());
        controls::announce(&heading(ui, "Send it outside this computer?"));
        controls::card(ui, |ui| {
            muted(ui, &format!("{label} sends your picture to"));
            let target = egui::RichText::new(&what.target)
                .font(theme::semibold(15.0))
                .color(color(p.text));
            ui.add(egui::Label::new(target).wrap());
            text(ui, &format!("{}.", what.audience));
        });
        muted(ui, "Spyglass asks this once for each destination, and again when the server or the audience changes.");
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            let name = format!("Yes, send to {}", what.target);
            // A very long server name must not push the button out of the window.
            let shown = match name.chars().count() {
                0..=48 => name.as_str(),
                _ => "Yes, send it there",
            };
            let yes = Action::new(Icon::Share, shown).name(&name).look(Look::Main);
            if yes.show(ui).clicked() {
                self.agree(&ctx, services, what);
            }
            let cancel = Action::new(Icon::Close, "Cancel").show(ui);
            controls::start_here(&cancel);
            if cancel.clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.step = Step::Choosing;
            }
        });
    }

    /// Whether to go back to the choice, and what the window wants.
    fn done(
        &mut self,
        ui: &mut Ui,
        services: &Arc<Services>,
        shared: &Shared,
    ) -> (bool, Vec<Wish>) {
        let ctx = ui.ctx().clone();
        let is_folder = self.place.as_ref().is_some_and(|place| place.is_folder());
        let (title, name, copy) = match is_folder {
            true => (
                "The copy is in the folder",
                "File name with folder",
                "Copy file name",
            ),
            false => ("Your picture is shared", "Link", "Copy link"),
        };
        controls::announce(&heading(ui, title));
        let (mut back, mut wishes) = (false, Vec::new());
        match shared.link.clone() {
            Some(shown) => {
                let width = ui.available_width() - 16.0;
                controls::fixed_field(ui, name, &shown, width);
                ui.horizontal_wrapped(|ui| {
                    let button = Action::new(Icon::Link, copy).look(Look::Main);
                    if button.show(ui).clicked() {
                        self.copy(&ctx, services, shown.clone());
                    }
                    if is_folder
                        && Action::new(Icon::Folder, "Show in folder")
                            .show(ui)
                            .clicked()
                    {
                        let (services, file) = (services.clone(), shown.clone());
                        self.storing.start(&ctx, move |_| {
                            let shown = services.desktop.show_in_folder(file.as_ref());
                            shown.map_err(|e| Problem::new(format!("{e}."), format!("{e:#}")))?;
                            Ok(String::new())
                        });
                    }
                });
            }
            None => drop(text(ui, "The server took the picture but gave no link.")),
        }
        if let Some(delete) = &shared.delete_link {
            ui.add_space(4.0);
            muted(
                ui,
                "With this second link you can delete the picture from the server later.",
            );
            if Action::new(Icon::Link, "Copy delete link")
                .show(ui)
                .clicked()
            {
                self.copy(&ctx, services, delete.clone());
            }
        }
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            if Action::new(Icon::Share, "Choose another destination")
                .show(ui)
                .clicked()
            {
                back = true;
            }
            if Action::new(Icon::Close, "Close").show(ui).clicked() {
                wishes.push(Wish::Close);
            }
        });
        (back, wishes)
    }

    fn failed(&mut self, ui: &mut Ui, services: &Arc<Services>, problem: &Problem) {
        let ctx = ui.ctx().clone();
        let safe = format!("Your capture is safe in {}", self.file.display());
        let private = problem.detail.strip_prefix(PRIVATE_NETWORK);
        let plugin = self.place.as_ref().and_then(|p| p.plugin());
        if let (Some(host), Some(plugin)) = (private, plugin) {
            let (host, plugin) = (host.trim().to_owned(), plugin.to_owned());
            let body = format!("{host} is in your own network, not on the internet. Allow it only when you know this server. Nothing was sent.");
            callout(ui, Icon::Warning, "Is this your own server?", &body, |ui| {
                let allow = Action::new(Icon::Check, "Allow this server");
                if allow.show(ui).clicked() {
                    let services = services.clone();
                    self.approving.start(&ctx, move |_| {
                        services.plugins.approve_private_network(&plugin, &host)?;
                        services.reload_tools();
                        Ok(())
                    });
                }
                if Action::new(Icon::Close, "Cancel").show(ui).clicked() {
                    self.step = Step::Choosing;
                }
            });
            return;
        }
        let message = format!("{}.", problem.message.trim_end_matches('.'));
        callout(
            ui,
            Icon::Warning,
            "The picture was not shared",
            &message,
            |_| {},
        );
        ui.add_space(4.0);
        text(ui, &safe);
        if self.place.as_ref().is_some_and(|p| !p.is_folder()) {
            muted(ui, "It may have arrived anyway. Look there first, because trying again can publish it twice.");
        }
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            let again = Action::new(Icon::TryAgain, "Try again").look(Look::Main);
            if again.show(ui).clicked() {
                self.share(&ctx, services);
            }
            if Action::new(Icon::Share, "Choose another destination")
                .show(ui)
                .clicked()
            {
                self.step = Step::Choosing;
            }
        });
    }
}
