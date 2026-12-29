//! The settings window: one search, a short page, and more with the Advanced switch.
mod ai;
pub mod keys;
mod rows;
pub mod store;
#[cfg(test)]
mod tests;

use crate::about::TIPS;
use crate::{
    ai::parts::PartsList,
    page::{Leave, Notice, Page, Wish},
    plugins::PluginsPage,
    services::Services,
    theme::{
        self, color,
        controls::{self, chip, muted, switch},
        widgets::{callout, Action, Look},
    },
    work::Work,
};
use eframe::egui::{
    self, vec2, Align, CentralPanel, Context, Layout, Panel, ScrollArea, ThemePreference, Ui, Vec2,
};
use spyglass_core::{
    registry::Problem,
    release,
    settings::{catalogue, search, Page as Section, SettingInfo, Settings, SettingsError, Theme},
};
use spyglass_ui_model::{
    icons::Icon,
    studio::{Question, Status, View},
};
use std::{path::PathBuf, sync::Arc};

const SIZE: Vec2 = vec2(720.0, 640.0);
/// Wait this long after the last change before writing the file.
const PAUSE: f64 = 0.3;

/// These are in the settings file, but no program acts on them yet. A control that does nothing
/// would be a lie, so they are left out.
const NOT_YET: &[&str] = &["advanced.programs", "advanced.searchable_text"];

const REPORT: &str = "https://github.com/Nautic-Administration-Tools/spyglass-capture/issues/new";

/// Words that lead to the plugins.
const PLUGIN_WORDS: &str = "plugins addons add-ons extensions effects filters destinations \
                            sxcu uploader server install remove key password";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Tab {
    #[default]
    Settings,
    Ai,
    Plugins,
}

pub struct SettingsPage {
    tab: Tab,
    text: String,
    advanced: bool,
    rows: rows::Rows,
    plugins: PluginsPage,
    parts: PartsList,
    /// Time of the last change that is not saved yet.
    changed: Option<f64>,
    saving: Work<Option<Status>>,
    /// What the resident says about the keys.
    status: Option<Status>,
    asking: Work<Status>,
    asked: bool,
    trouble: Option<Problem>,
    /// Saving failed and the user closes the window anyway.
    told: bool,
    backup: Option<PathBuf>,
    notice: Notice,
    had_focus: bool,
    /// Bring the keys into view in the next drawing.
    jump: bool,
}

impl Default for SettingsPage {
    fn default() -> Self {
        Self {
            tab: Tab::default(),
            text: String::new(),
            advanced: false,
            rows: rows::Rows::default(),
            plugins: PluginsPage::default(),
            parts: PartsList::default(),
            changed: None,
            saving: Work::default(),
            status: None,
            asking: Work::default(),
            asked: false,
            trouble: None,
            told: false,
            backup: None,
            notice: Notice::default(),
            had_focus: true,
            jump: false,
        }
    }
}

pub fn follow_theme(ctx: &Context, theme: Theme) {
    ctx.set_theme(match theme {
        Theme::Light => ThemePreference::Light,
        Theme::Dark => ThemePreference::Dark,
        Theme::System => ThemePreference::System,
    });
}

fn is_offered(item: &SettingInfo) -> bool {
    !NOT_YET.contains(&item.id)
        && (item.id != "ai.explorer_menu" || spyglass_platform::explorer_menu::is_possible())
}

impl SettingsPage {
    /// For pictures of the settings: all of them, or with one list of sources open.
    pub fn showing(advanced: bool, sounds: Option<&'static str>) -> Self {
        let mut page = Self {
            advanced,
            ..Self::default()
        };
        if let Some(id) = sounds {
            page.rows.open_sounds(id);
            page.text = catalogue()
                .iter()
                .find(|item| item.id == id)
                .map_or_else(String::new, |item| item.label.into());
        }
        page
    }

    fn hear(&mut self, ctx: &Context, services: &Arc<Services>) {
        if !std::mem::replace(&mut self.asked, true) {
            let services = services.clone();
            self.asking.start(ctx, move |_| {
                let status = (services.resident)(&Question::Status);
                status.map_err(|e| Problem::new("", format!("{e:#}")))
            });
        }
        // Without an answer there is simply nothing to say about the keys.
        if let Some(Ok(status)) = self.asking.take() {
            self.status = Some(status);
        }
        match self.saving.take() {
            Some(Ok(status)) => {
                self.status = status.or(self.status.take());
                self.trouble = None;
                self.told = false;
            }
            Some(Err(problem)) => self.trouble = Some(problem),
            None => {}
        }
        let focused = ctx.input(|i| i.viewport().focused) == Some(true);
        if focused && !self.had_focus {
            services.settings.refresh();
            // Something outside Spyglass may have changed, such as the start at sign-in.
            self.asked = false;
            ctx.request_repaint();
        }
        self.had_focus = focused;
        let Some(since) = self.changed else { return };
        let left = PAUSE - (ctx.input(|i| i.time) - since);
        if left > 0.0 || ctx.input(|i| i.pointer.any_down()) {
            ctx.request_repaint_after_secs(left.max(0.05) as f32);
        } else {
            self.save(ctx, services);
        }
    }

    /// Writes the file, then tells the resident, so the keys work at once.
    fn save(&mut self, ctx: &Context, services: &Arc<Services>) {
        if self.saving.is_running() {
            return;
        }
        self.changed = None;
        let services = services.clone();
        self.saving.start(ctx, move |_| {
            services.settings.save()?;
            // The resident reads the file at its next start when it does not run now.
            Ok((services.resident)(&Question::ReloadSettings).ok())
        });
    }

    fn top(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            let narrow = ui.available_width() < 560.0;
            for (tab, label) in [
                (Tab::Settings, "Settings"),
                (Tab::Ai, "Text and AI"),
                (Tab::Plugins, "Plugins"),
            ] {
                let on = self.tab == tab && self.text.is_empty();
                let shown = if narrow && tab == Tab::Ai {
                    "AI"
                } else {
                    label
                };
                if chip(ui, shown, label, on).clicked() {
                    self.tab = tab;
                    self.text.clear();
                }
            }
            // The rest is for the switch with its label, which stay on this row.
            let width = (ui.available_size_before_wrap().x - 130.0).max(100.0);
            let hint = "Search the settings";
            let field = controls::field(ui, "Search all settings", &mut self.text, hint, width);
            controls::escape_clears(&field, &mut self.text);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let on = switch(ui, &mut self.advanced, "Advanced: show more settings");
                on.on_hover_text("Shows more settings. It changes nothing else.");
                controls::text(ui, "Advanced");
            });
        });
    }

    fn messages(&mut self, ui: &mut Ui, services: &Arc<Services>) -> bool {
        let ctx = ui.ctx().clone();
        let unusable = services.settings.problem();
        if let Some(problem) = &unusable {
            let title = "Your settings cannot be read";
            let can_restart = matches!(problem, SettingsError::Unreadable { .. });
            callout(ui, Icon::Warning, title, &problem.to_string(), |ui| {
                if can_restart {
                    let fresh = Action::new(Icon::Check, "Keep the old file and start fresh");
                    if fresh.look(Look::Main).show(ui).clicked() {
                        match services.settings.start_fresh() {
                            Ok(backup) => self.backup = Some(backup),
                            Err(problem) => self.trouble = Some(problem.into()),
                        }
                        self.save(&ctx, services);
                    }
                }
                if Action::new(Icon::TryAgain, "Try again").show(ui).clicked() {
                    services.settings.refresh();
                }
            });
        } else if let Some(problem) = self.trouble.clone() {
            callout(ui, Icon::Warning, "Not saved yet", &problem.message, |ui| {
                if Action::new(Icon::TryAgain, "Try again").show(ui).clicked() {
                    self.save(&ctx, services);
                }
            });
        }
        if let Some(backup) = self.backup.clone() {
            let body = format!("The old file is kept as {}.", backup.display());
            callout(ui, Icon::Check, "You have new settings", &body, |ui| {
                if Action::new(Icon::Close, "Close this message")
                    .show(ui)
                    .clicked()
                {
                    self.backup = None;
                }
            });
        }
        unusable.is_none()
    }

    fn found(&mut self, ui: &mut Ui, services: &Arc<Services>) {
        let found: Vec<_> = search(&self.text)
            .into_iter()
            .filter(|i| is_offered(i))
            .collect();
        let words = self.text.to_lowercase();
        let is_plugin = !words.trim().is_empty()
            && words
                .split_whitespace()
                .all(|word| PLUGIN_WORDS.split_whitespace().any(|w| w.starts_with(word)));
        if found.is_empty() && !is_plugin {
            let text = format!(
                "Nothing found for “{}”. Try another word, such as “folder” or “dark”.",
                self.text.trim()
            );
            muted(ui, &text);
        }
        for item in found {
            controls::card(ui, |ui| {
                let more = if item.advanced { "  ·  Advanced" } else { "" };
                muted(ui, &format!("{}{more}", item.page.label()));
                self.row(ui, services, item);
            });
        }
        if is_plugin {
            controls::card(ui, |ui| {
                controls::text(
                    ui,
                    "Plugins add destinations to share to and effects for pictures.",
                );
                let open = Action::new(Icon::Plugin, "Show the plugins");
                if open.show(ui).clicked() {
                    self.tab = Tab::Plugins;
                    self.text.clear();
                }
            });
        }
    }

    fn sections(&mut self, ui: &mut Ui, services: &Arc<Services>) {
        for section in Section::ALL {
            // They have a page of their own.
            if section == Section::Ai {
                continue;
            }
            let items: Vec<_> = catalogue()
                .iter()
                .filter(|i| i.page == section && is_offered(i) && (self.advanced || !i.advanced))
                .collect();
            if items.is_empty() {
                continue;
            }
            let heading = controls::heading(ui, section.label());
            if section == Section::Keys && std::mem::take(&mut self.jump) {
                heading.scroll_to_me(Some(Align::Min));
            }
            controls::card(ui, |ui| {
                for (i, item) in items.into_iter().enumerate() {
                    if i > 0 {
                        ui.add_space(6.0);
                    }
                    self.row(ui, services, item);
                }
            });
            ui.add_space(8.0);
        }
        if !self.advanced {
            muted(ui, "Turn on Advanced at the top to see more settings.");
        }
        ui.add_space(8.0);
        muted(
            ui,
            "Spyglass is free while it is in beta. A tip pays for time and costs.",
        );
        let tip = Action::new(Icon::Share, "Leave a tip on Ko-fi");
        if tip.show(ui).clicked() {
            // The file manager hands a web address to the browser.
            if let Err(error) = services.desktop.open_file(TIPS.as_ref()) {
                self.notice.set(error.to_string());
            }
        }
    }

    /// The page "Text and AI": the most used first.
    fn ai(&mut self, ui: &mut Ui, services: &Arc<Services>) {
        const GROUPS: [(&str, &[&str]); 7] = [
            (
                "Transcripts",
                &[
                    "ai.speech_model",
                    "ai.language",
                    "ai.transcribe_audio",
                    "ai.transcribe_video",
                    "ai.tell_speakers",
                    "ai.remember_voices",
                    "ai.name_recordings",
                    "ai.transcript_folder",
                ],
            ),
            (
                "Text and descriptions",
                &[
                    "ai.text_level",
                    "ai.new_pictures",
                    "ai.format",
                    "ai.describe_in",
                    "ai.categories",
                ],
            ),
            ("On this computer", &[]),
            ("Folders and Explorer", &["ai.watched", "ai.explorer_menu"]),
            (
                "Speed and memory",
                &[
                    "ai.speed_asked",
                    "ai.speed_automatic",
                    "ai.keep_loaded_minutes",
                    "ai.pause_on_battery",
                    "ai.pause_while_recording",
                    "ai.use_graphics_card",
                ],
            ),
            (
                "Online",
                &[
                    "ai.online.service",
                    "ai.online.first",
                    "ai.online.automatic",
                    "ai.online.model",
                ],
            ),
            (
                "Assistants",
                &[
                    "ai.agents.on",
                    "ai.agents.look",
                    "ai.agents.work",
                    "ai.agents.capture",
                    "ai.agents.change",
                    "ai.agents.folders",
                ],
            ),
        ];
        for (heading, ids) in GROUPS {
            controls::heading(ui, heading);
            controls::card(ui, |ui| {
                if ids.is_empty() {
                    muted(ui, "Downloaded only when you ask for it.");
                    self.parts.show(ui, services);
                }
                if heading == "Assistants" {
                    self.rows.ai.connect(ui, services);
                    ui.add_space(8.0);
                }
                for (i, id) in ids.iter().enumerate() {
                    if let Some(item) = catalogue().iter().find(|i| i.id == *id && is_offered(i)) {
                        if i > 0 {
                            ui.add_space(6.0);
                        }
                        self.row(ui, services, item);
                    }
                }
            });
            ui.add_space(8.0);
        }
        muted(
            ui,
            "AI makes the descriptions, tags and names, and it can be wrong. Was a result \
             offensive or harmful? Tell the makers. A report is public, so leave out private \
             details.",
        );
        let report = Action::new(Icon::Warning, "Report an AI result");
        if report.show(ui).clicked() {
            if let Err(error) = services.desktop.open_file(REPORT.as_ref()) {
                self.notice.set(error.to_string());
            }
        }
    }

    fn row(&mut self, ui: &mut Ui, services: &Arc<Services>, item: &'static SettingInfo) {
        let before = services.settings.get();
        let mut settings = before.clone();
        self.rows
            .show(ui, services, item, &mut settings, self.status.as_ref());
        self.changed_to(ui.ctx(), services, before, settings);
    }

    fn changed_to(
        &mut self,
        ctx: &Context,
        services: &Services,
        before: Settings,
        settings: Settings,
    ) {
        if settings != before {
            if settings.theme != before.theme {
                follow_theme(ctx, settings.theme);
            }
            services.settings.change(|s| *s = settings);
            self.changed = Some(ctx.input(|i| i.time));
        }
    }
}

impl Page for SettingsPage {
    fn title(&self) -> String {
        "Settings - Spyglass Capture".into()
    }
    fn size(&self) -> Vec2 {
        SIZE
    }
    fn shows(&self, view: &View) -> bool {
        *view == View::Settings
    }

    fn unseen(&mut self) {
        self.parts.unseen();
        self.rows.close_sounds();
    }

    fn show_keys(&mut self) {
        self.tab = Tab::Settings;
        self.text.clear();
        self.jump = true;
    }

    fn show(&mut self, ui: &mut Ui, services: &Arc<Services>) -> Vec<Wish> {
        let ctx = ui.ctx().clone();
        let p = theme::current(&ctx);
        self.hear(&ctx, services);
        self.rows.hold_keys(&ctx, services);
        self.rows.begin_pass(&ctx);
        let frame = |fill| {
            let margin = egui::Margin::symmetric(14, 9);
            egui::Frame::new().fill(color(fill)).inner_margin(margin)
        };
        Panel::top("settings top")
            .frame(frame(p.window))
            .show(ui, |ui| self.top(ui));
        let note = self
            .plugins
            .notice
            .text(&ctx)
            .or_else(|| self.notice.text(&ctx));
        // Saving happens at every change. Only what somebody waits for is spoken.
        let spoken = note.is_some();
        let state = match note {
            Some(note) => note,
            None if services.settings.problem().is_some() => "Nothing is changed or saved.".into(),
            None if self.trouble.is_some() => "Your last change is not saved.".into(),
            None if self.changed.is_some() || self.saving.is_running() => "Saving...".into(),
            None => "Changes are saved at once.".into(),
        };
        Panel::bottom("settings state")
            .frame(frame(p.base))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let text = muted(ui, &state);
                    if spoken {
                        controls::announce(&text);
                    }
                    let right = Layout::right_to_left(Align::Center);
                    ui.with_layout(right, |ui| muted(ui, release::label()));
                });
            });
        CentralPanel::default()
            .frame(frame(p.window))
            .show(ui, |ui| {
                let place = (self.tab, self.text.is_empty());
                let area = ScrollArea::vertical().id_salt(match place {
                    (Tab::Settings, true) => "settings",
                    (Tab::Plugins, true) => "plugins",
                    (Tab::Ai, true) => "ai",
                    _ => "found",
                });
                area.auto_shrink(false).show(ui, |ui| {
                    // Room for the scroll bar.
                    ui.set_max_width(ui.available_width() - 10.0);
                    let usable = self.messages(ui, services);
                    if !self.text.is_empty() {
                        ui.add_enabled_ui(usable, |ui| self.found(ui, services));
                    } else if self.tab == Tab::Plugins {
                        self.plugins.show(ui, services);
                    } else if self.tab == Tab::Ai {
                        ui.add_enabled_ui(usable, |ui| self.ai(ui, services));
                    } else {
                        ui.add_enabled_ui(usable, |ui| self.sections(ui, services));
                    }
                });
            });
        self.rows.end_pass();
        if self.tab != Tab::Ai || !self.text.is_empty() {
            self.parts.unseen();
        }
        let before = services.settings.get();
        let mut settings = before.clone();
        self.rows.ai.hear(services, &mut settings);
        self.rows.ai.consent(&ctx, &mut settings);
        self.changed_to(&ctx, services, before, settings);
        if self.tab == Tab::Settings || !self.text.is_empty() {
            // A plugin file can be dropped on this page as well.
            let installed = self
                .plugins
                .installer
                .show(&ctx, services, &mut self.plugins.notice);
            if installed.is_some() || self.plugins.installer.is_open() {
                self.tab = Tab::Plugins;
                self.text.clear();
            }
        }
        std::mem::take(&mut self.rows.ai.wishes)
    }

    fn may_close(&mut self, ctx: &Context, services: &Arc<Services>) -> Leave {
        let plugins = self.plugins.may_close(ctx, services);
        if let Some(Err(problem)) = self.saving.take() {
            self.trouble = Some(problem);
        }
        if self.saving.is_running() || !plugins {
            ctx.request_repaint_after_secs(0.03);
            return Leave::Wait;
        }
        if self.plugins.lost_a_setting() {
            self.tab = Tab::Plugins;
            self.text.clear();
            return Leave::No;
        }
        if services.settings.is_saved() {
            self.rows.close_sounds();
            return Leave::Yes;
        }
        if self.trouble.is_none() {
            self.save(ctx, services);
            return Leave::Wait;
        }
        // The first time the window stays open and shows why. The user decides after that.
        match std::mem::replace(&mut self.told, true) {
            true => Leave::Yes,
            false => Leave::No,
        }
    }
}
