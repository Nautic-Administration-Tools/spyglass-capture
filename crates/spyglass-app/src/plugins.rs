//! The page with plugins, inside the settings window.
pub mod install;
mod list;
#[cfg(test)]
mod tests;

use crate::{
    fields::{self, Edited, Keys},
    page::Notice,
    services::Services,
    theme::{
        controls::{self, dialog, muted, switch, text},
        widgets::{callout, Action, Look},
    },
    work::Work,
};
use eframe::egui::{self, Context, Ui};
use install::Installer;
use list::{read, Item};
use spyglass_core::registry::{Problem, Values};
use spyglass_share::Secret;
use spyglass_ui_model::icons::Icon;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

/// Wait this long after the last change before writing.
const PAUSE: f64 = 0.4;

#[derive(Default)]
pub struct PluginsPage {
    /// `None` until it was read.
    items: Option<Vec<Item>>,
    reading: Work<Vec<Item>>,
    /// A change to one plugin. Ends with a message.
    changing: Work<String>,
    pub installer: Installer,
    /// The plugin whose settings are shown.
    opened: Option<String>,
    removing: Option<Item>,
    /// Settings that are not written yet, and when they changed. By plugin.
    unsaved: BTreeMap<String, (Values, f64)>,
    saving: Work<()>,
    /// Changed since the list was asked for, so the list has older values of these plugins.
    newer: BTreeSet<String>,
    /// Saving failed while the window was closing.
    lost: bool,
    pub notice: Notice,
    trouble: Option<Problem>,
}

impl PluginsPage {
    fn hear(&mut self, ctx: &Context, services: &Arc<Services>) {
        if self.items.is_none() && self.trouble.is_none() && !self.reading.is_running() {
            self.read(ctx, services);
        }
        match self.reading.take() {
            Some(Ok(mut items)) => {
                for item in items.iter_mut().filter(|i| self.newer.contains(&i.id)) {
                    let shown = self.items.iter().flatten().find(|old| old.id == item.id);
                    if let Some(shown) = shown {
                        item.values = shown.values.clone();
                    }
                }
                self.items = Some(items);
            }
            Some(Err(problem)) => self.trouble = Some(problem),
            None => {}
        }
        match self.changing.take() {
            Some(Ok(text)) => {
                self.notice.set(text);
                self.read(ctx, services);
            }
            Some(Err(problem)) => {
                self.trouble = Some(problem);
                self.read(ctx, services);
            }
            None => {}
        }
        if let Some(Err(problem)) = self.saving.take() {
            self.trouble = Some(problem);
        }
        let now = ctx.input(|i| i.time);
        let changed = self.unsaved.values().map(|(_, since)| *since);
        match changed.reduce(f64::min) {
            Some(since) if now - since >= PAUSE => self.save(ctx, services),
            Some(since) => ctx.request_repaint_after_secs((since + PAUSE - now) as f32),
            None => {}
        }
    }

    fn read(&mut self, ctx: &Context, services: &Arc<Services>) {
        if self.unsaved.is_empty() && !self.saving.is_running() {
            self.newer.clear();
        }
        let services = services.clone();
        self.reading.start(ctx, move |_| read(&services));
    }

    fn save(&mut self, ctx: &Context, services: &Arc<Services>) {
        if self.saving.is_running() {
            return;
        }
        let oldest = self.unsaved.iter().min_by(|a, b| a.1 .1.total_cmp(&b.1 .1));
        let Some(id) = oldest.map(|(id, _)| id.clone()) else {
            return;
        };
        let Some((values, _)) = self.unsaved.remove(&id) else {
            return;
        };
        let services = services.clone();
        self.saving
            .start(ctx, move |_| services.plugins.save_settings(&id, &values));
    }

    /// False while something is being written.
    pub fn may_close(&mut self, ctx: &Context, services: &Arc<Services>) -> bool {
        self.save(ctx, services);
        if let Some(Err(problem)) = self.saving.take() {
            self.trouble = Some(problem);
            self.lost = true;
        }
        // A key that is on its way to the password store, a switch, or a new plugin.
        match self.changing.take() {
            Some(Err(problem)) => {
                self.trouble = Some(problem);
                self.lost = true;
            }
            Some(Ok(_)) => self.read(ctx, services),
            None => {}
        }
        let added = self.installer.finish();
        self.lost |= added == Some(false);
        let is_idle = !self.saving.is_running() && !self.changing.is_running();
        self.unsaved.is_empty() && is_idle && added.is_some()
    }

    /// True once, so that the user can read why and then decide.
    pub fn lost_a_setting(&mut self) -> bool {
        std::mem::take(&mut self.lost)
    }

    fn change(
        &mut self,
        ctx: &Context,
        services: &Arc<Services>,
        work: impl FnOnce(&Services) -> Result<String, Problem> + Send + 'static,
    ) {
        self.trouble = None;
        // It is read again after the change. A list from before would show the old state.
        self.reading.forget();
        let services = services.clone();
        self.changing.start(ctx, move |_| {
            let said = work(&services)?;
            services.reload_tools();
            Ok(said)
        });
    }

    pub fn show(&mut self, ui: &mut Ui, services: &Arc<Services>) {
        let ctx = ui.ctx().clone();
        self.hear(&ctx, services);
        let tools = services.tools();
        muted(
            ui,
            "Plugins add destinations to share to and effects for pictures. They come from other people, so add only files you trust.",
        );
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            let add = Action::new(Icon::Add, "Add from file").look(Look::Main);
            if add.show(ui).clicked() {
                self.installer.choose(&ctx, services);
            }
            let any = self.items.as_ref().is_some_and(|items| !items.is_empty());
            if any && !tools.without_plugins {
                let off = Action::new(Icon::Quit, "Turn all off for now");
                let off = off.show(ui);
                let tip = "Until you close Spyglass. Useful to find out whether a plugin causes a problem.";
                if off.on_hover_text(tip).clicked() {
                    self.without(&ctx, services, true);
                }
            }
        });
        ui.add_space(4.0);
        if let Some(problem) = self.trouble.clone() {
            callout(
                ui,
                Icon::Warning,
                "That did not work",
                &problem.message,
                |ui| {
                    if Action::new(Icon::TryAgain, "Look again").show(ui).clicked() {
                        self.trouble = None;
                        self.read(&ctx, services);
                    }
                },
            );
        }
        if tools.without_plugins {
            let title = "Plugins are off for now";
            let body = "Your plugins and their settings are still here.";
            callout(ui, Icon::Plugin, title, body, |ui| {
                let on = Action::new(Icon::Check, "Turn plugins on").look(Look::Main);
                if on.show(ui).clicked() {
                    self.without(&ctx, services, false);
                }
            });
        }
        match self.items.take() {
            None if self.trouble.is_none() => {
                muted(ui, "Looking for plugins...");
            }
            None => {}
            Some(items) if items.is_empty() => {
                ui.add_space(20.0);
                ui.vertical_centered(|ui| {
                    controls::heading(ui, "No plugins yet");
                    muted(ui, "Choose Add from file, or drop a .spyglass-plugin file or a ShareX .sxcu file on this window.");
                });
                self.items = Some(items);
            }
            Some(mut items) => {
                for item in &mut items {
                    self.card(ui, services, item);
                    ui.add_space(6.0);
                }
                self.items = Some(items);
            }
        }
        self.ask_remove(&ctx, services);
        if let Some(id) = self.installer.show(&ctx, services, &mut self.notice) {
            self.opened = Some(id);
            self.read(&ctx, services);
        }
    }

    fn without(&mut self, ctx: &Context, services: &Arc<Services>, off: bool) {
        let services = services.clone();
        self.changing.start(ctx, move |_| {
            services.load_tools(off);
            Ok(match off {
                true => "All plugins are off until you close Spyglass.".into(),
                false => "Your plugins are on again.".into(),
            })
        });
    }

    fn card(&mut self, ui: &mut Ui, services: &Arc<Services>, item: &mut Item) {
        let ctx = ui.ctx().clone();
        let tools = services.tools();
        controls::card(ui, |ui| {
            ui.horizontal(|ui| {
                let mut enabled = item.enabled;
                let name = format!("Use {}", item.name);
                if switch(ui, &mut enabled, &name).changed() {
                    item.enabled = enabled;
                    let (id, name) = (item.id.clone(), item.name.clone());
                    self.change(&ctx, services, move |s| {
                        s.plugins.set_enabled(&id, enabled)?;
                        let state = if enabled { "on" } else { "off" };
                        Ok(format!("{name} is {state}."))
                    });
                }
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    controls::one_line(ui, &item.name, true);
                    muted(ui, &item.about());
                });
            });
            for line in &item.does {
                muted(ui, line);
            }
            if let Some(problem) = &item.problem {
                controls::trouble(ui, problem);
            }
            if tools.is_paused(&item.id) {
                self.paused(ui, services, item);
            }
            ui.horizontal_wrapped(|ui| {
                let open = self.opened.as_deref() == Some(item.id.as_str());
                if !item.settings.is_empty() {
                    let label = if open { "Hide settings" } else { "Settings" };
                    let name = format!("{label} of {}", item.name);
                    let button = Action::new(Icon::OpenSettings, label).name(&name);
                    if button.selected(open).show(ui).clicked() {
                        self.opened = (!open).then(|| item.id.clone());
                    }
                }
                if let Some(previous) = item.previous {
                    let label = format!("Go back to version {previous}");
                    if Action::new(Icon::TryAgain, &label).show(ui).clicked() {
                        let (id, name) = (item.id.clone(), item.name.clone());
                        self.change(&ctx, services, move |s| {
                            let version = s.plugins.go_back(&id)?;
                            Ok(format!("{name} is version {version} again."))
                        });
                    }
                }
                let name = format!("Remove {}", item.name);
                let remove = Action::new(Icon::Delete, "Remove").name(&name);
                if remove.show(ui).clicked() {
                    self.removing = Some(item.clone());
                }
            });
            if self.opened.as_deref() == Some(item.id.as_str()) && !item.settings.is_empty() {
                ui.add_space(4.0);
                self.settings(ui, services, item);
            }
        });
    }

    fn paused(&mut self, ui: &mut Ui, services: &Arc<Services>, item: &Item) {
        let ctx = ui.ctx().clone();
        let text = format!(
            "{} is paused, because its effects failed three times in a row. Your captures are safe.",
            item.name
        );
        controls::trouble(ui, &text);
        ui.horizontal_wrapped(|ui| {
            if Action::new(Icon::TryAgain, "Keep trying")
                .show(ui)
                .clicked()
            {
                services.tools().keep_trying(&item.id);
            }
            if Action::new(Icon::Quit, "Turn off").show(ui).clicked() {
                let id = item.id.clone();
                self.change(&ctx, services, move |s| {
                    s.plugins.set_enabled(&id, false)?;
                    Ok("The plugin is off.".into())
                });
            }
        });
    }

    fn settings(&mut self, ui: &mut Ui, services: &Arc<Services>, item: &mut Item) {
        let ctx = ui.ctx().clone();
        for edited in fields::show(ui, &item.settings, &mut item.values, &mut item.keys) {
            if edited == Edited::Value {
                self.newer.insert(item.id.clone());
                let change = (item.values.clone(), ctx.input(|i| i.time));
                self.unsaved.insert(item.id.clone(), change);
            } else {
                keep_key(&mut item.keys, &edited);
                let id = item.id.clone();
                self.change(&ctx, services, move |s| store_key(s, &id, edited));
            }
        }
        if item.settings.iter().any(is_key) {
            muted(ui, KEY_PLACE);
        }
    }

    fn ask_remove(&mut self, ctx: &Context, services: &Arc<Services>) {
        let Some(item) = self.removing.clone() else {
            return;
        };
        let has_keys = item.settings.iter().any(is_key);
        let forget = egui::Id::unique("forget keys");
        let mut keys_too = ctx.data(|d| d.get_temp(forget)).unwrap_or(true);
        let heading = format!("Remove \"{}\"?", item.name);
        let (answer, closed) = dialog(ctx, "remove plugin", &heading, |ui| {
            text(
                ui,
                "Its files and settings are deleted. Your captures stay.",
            );
            if has_keys {
                ui.horizontal(|ui| {
                    switch(
                        ui,
                        &mut keys_too,
                        "Delete its saved passwords and API keys too",
                    );
                    text(ui, "Delete its saved passwords and API keys too");
                });
            }
            ui.add_space(8.0);
            let mut answer = None;
            ui.horizontal_wrapped(|ui| {
                let remove = Action::new(Icon::Delete, "Remove plugin");
                if remove.show(ui).clicked() {
                    answer = Some(true);
                }
                let cancel = Action::new(Icon::Close, "Cancel").show(ui);
                controls::start_here(&cancel);
                if cancel.clicked() {
                    answer = Some(false);
                }
            });
            answer
        });
        ctx.data_mut(|d| d.insert_temp(forget, keys_too));
        if answer == Some(true) {
            self.unsaved.remove(&item.id);
            self.change(ctx, services, move |s| {
                let keys = keys_too.then_some(&*s.secrets);
                s.plugins.remove(&item.id, keys)?;
                Ok(format!("{} was removed.", item.name))
            });
        }
        if answer.is_some() || closed {
            self.removing = None;
            ctx.data_mut(|d| d.remove::<bool>(forget));
        }
    }
}

const STORE: &str = if cfg!(windows) {
    "Windows Credential Manager"
} else {
    "the password store of your computer"
};

pub const KEY_PLACE: &str = if cfg!(windows) {
    "Passwords and API keys are kept in Windows Credential Manager, not in the settings file."
} else {
    "Passwords and API keys are kept in the password store of your computer, not in the settings file."
};

pub fn is_key(spec: &spyglass_core::registry::SettingSpec) -> bool {
    spec.kind == spyglass_core::registry::SettingKind::Secret
}

fn keep_key(keys: &mut Keys, edited: &Edited) {
    match edited {
        Edited::StoreKey { field, .. } => {
            keys.stored.insert(field.clone());
        }
        Edited::RemoveKey { field } => {
            keys.stored.remove(field);
        }
        Edited::Value => {}
    }
}

pub fn store_key(services: &Services, plugin: &str, edited: Edited) -> Result<String, Problem> {
    match edited {
        Edited::StoreKey { field, value } => {
            services.secrets.set(plugin, &field, &Secret::new(value))?;
            Ok(format!("Saved in {STORE}."))
        }
        Edited::RemoveKey { field } => {
            services.secrets.delete(plugin, &field)?;
            Ok(format!("Removed from {STORE}."))
        }
        Edited::Value => Ok(String::new()),
    }
}
