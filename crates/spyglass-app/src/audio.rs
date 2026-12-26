//! The window "Record audio": choose the sources, start, and follow the recording.
pub mod picker;
pub mod probe;
mod running;
#[cfg(test)]
mod tests;
mod watch;

use crate::{
    home::Resident,
    page::{Leave, Page, Wish},
    services::{start_resident, Services},
    theme::{
        self, color,
        controls::{self, announce, muted, switch},
        widgets::{callout, Action, Look},
    },
    work::Work,
};
use anyhow::Result;
use eframe::egui::{self, vec2, CentralPanel, Context, Panel, ScrollArea, Ui, Vec2};
use picker::Picker;
use spyglass_core::{audio::AudioSource, log, registry::Problem};
use spyglass_ui_model::{
    icons::Icon,
    studio::{Question, Status, View},
};
use std::sync::Arc;
use watch::Watch;

const SIZE: Vec2 = vec2(520.0, 700.0);
/// Lower windows scroll the button with the rest.
const LOW: f32 = 460.0;

const CONSENT: &str = "Other people in a conversation must know about the recording and agree. \
                       Teams does not tell them that Spyglass records.";
const REMINDER: &str = "Tell the people you record. Teams does not tell them.";

pub struct AudioPage {
    picker: Picker,
    /// `None` until the settings were read.
    chosen: Option<Vec<AudioSource>>,
    separate: bool,
    transcript: bool,
    resident: Resident,
    watch: Option<Watch>,
    /// Start, pause, resume and stop.
    asking: Work<Status>,
    saving: Work<()>,
    dirty: bool,
    trouble: Option<String>,
    /// A recording that was seen here ended well.
    saved: bool,
    was_recording: bool,
    had_focus: bool,
    start: fn() -> Result<()>,
}

impl Default for AudioPage {
    fn default() -> Self {
        Self {
            picker: Picker::default(),
            chosen: None,
            separate: false,
            transcript: false,
            resident: Resident::Unknown,
            watch: None,
            asking: Work::default(),
            saving: Work::default(),
            dirty: false,
            trouble: None,
            saved: false,
            was_recording: false,
            had_focus: true,
            start: start_resident,
        }
    }
}

/// Before the user chose: what a meeting needs.
fn first_choice() -> Vec<AudioSource> {
    vec![AudioSource::DefaultSpeakers, AudioSource::DefaultMicrophone]
}

impl AudioPage {
    fn read_settings(&mut self, services: &Services) {
        let settings = services.settings.get();
        self.transcript = settings.ai.transcribe_audio;
        let audio = settings.audio;
        self.chosen = Some(match audio.sources.is_empty() {
            true => first_choice(),
            false => audio.sources,
        });
        self.separate = audio.separate_files;
    }

    fn hear(&mut self, ctx: &Context, services: &Arc<Services>) {
        let focused = ctx.input(|i| i.viewport().focused) == Some(true);
        let back = focused && !std::mem::replace(&mut self.had_focus, focused);
        self.had_focus = focused;
        if back {
            services.settings.refresh();
        }
        if self.chosen.is_none() || (back && !self.dirty && !self.saving.is_running()) {
            self.read_settings(services);
        }
        let watch = self
            .watch
            .get_or_insert_with(|| Watch::start(ctx, services.resident.clone()));
        if let Some(news) = watch.news() {
            self.resident = news;
        }
        match self.asking.take() {
            Some(Ok(status)) => {
                self.resident = watch::shown(Resident::Running(status));
                self.trouble = None;
            }
            Some(Err(problem)) => self.trouble = Some(problem.message),
            None => {}
        }
        if let Some(Err(problem)) = self.saving.take() {
            self.trouble = Some(problem.message);
        }
        let status = self.status();
        let recording = status.is_some_and(|s| s.audio.is_some());
        let failed = status.is_some_and(|s| s.audio_problem.is_some());
        if recording {
            self.saved = false;
        } else if self.was_recording && !failed && status.is_some() {
            self.saved = true;
        }
        self.was_recording = recording;
    }

    fn status(&self) -> Option<&Status> {
        match &self.resident {
            Resident::Running(status) => Some(status),
            _ => None,
        }
    }

    fn keep(&self, services: &Services) {
        let (chosen, separate) = (self.chosen.clone().unwrap_or_default(), self.separate);
        let transcript = self.transcript;
        services.settings.change(|s| {
            s.ai.transcribe_audio = transcript;
            s.audio.sources = chosen;
            s.audio.separate_files = separate;
        });
    }

    fn save(&mut self, ctx: &Context, services: &Arc<Services>) {
        if self.saving.is_running() {
            self.dirty = true;
            return ctx.request_repaint_after_secs(0.05);
        }
        self.dirty = false;
        let services = services.clone();
        self.saving.start(ctx, move |_| {
            services.settings.save()?;
            Ok(())
        });
    }

    /// Saves the sources first: the resident reads them from the file.
    fn record(&mut self, ctx: &Context, services: &Arc<Services>) {
        self.keep(services);
        // The recorder of the resident needs the devices now.
        self.picker.stop();
        self.saved = false;
        let services = services.clone();
        self.asking.start(ctx, move |_| {
            services.settings.save()?;
            (services.resident)(&Question::StartAudio).map_err(|e| {
                log::failed("Starting an audio recording", format!("{e:#}"));
                let text = "Spyglass did not answer, so nothing is recorded. Try again.";
                Problem::new(text, "start audio")
            })
        });
    }

    fn run(&mut self, ctx: &Context, services: &Arc<Services>, question: Question) {
        let services = services.clone();
        self.asking.start(ctx, move |_| {
            (services.resident)(&question).map_err(|e| {
                let text = "Spyglass did not answer. Try again.";
                Problem::new(text, format!("{e:#}"))
            })
        });
    }

    fn head(&mut self, ui: &mut Ui, services: &Arc<Services>) {
        controls::title(ui, "Record audio");
        muted(
            ui,
            "Tick what to record. Nothing records before you press Start.",
        );
        ui.add_space(8.0);
        if services.settings.get().audio.consent_read {
            muted(ui, REMINDER);
        } else {
            callout(
                ui,
                Icon::Warning,
                "Before your first recording",
                CONSENT,
                |ui| {
                    let read = Action::new(Icon::Check, "I understand").look(Look::Main);
                    if read.show(ui).clicked() {
                        services.settings.change(|s| s.audio.consent_read = true);
                        self.save(ui.ctx(), services);
                    }
                },
            );
        }
        ui.add_space(6.0);
    }

    fn news(&mut self, ui: &mut Ui, wishes: &mut Vec<Wish>) {
        let problem = self.status().and_then(|s| s.audio_problem.clone());
        if let Some(problem) = problem {
            let text = format!("{}.", problem.trim_end_matches('.'));
            callout(
                ui,
                Icon::Warning,
                "The last recording had a problem",
                &text,
                |_| {},
            );
            ui.add_space(6.0);
        }
        if self.saved {
            let body = "You find it in the history.";
            callout(ui, Icon::Check, "The recording is saved", body, |ui| {
                let open = Action::new(Icon::OpenHistory, "Open the history");
                if open.show(ui).clicked() {
                    wishes.push(Wish::Open(View::History));
                }
            });
            ui.add_space(6.0);
        }
    }

    /// The option, what is in the way, and the large button.
    fn foot(&mut self, ui: &mut Ui, services: &Arc<Services>) {
        ui.horizontal(|ui| {
            let name = "Also keep each source in its own file";
            if switch(ui, &mut self.separate, name).changed() {
                self.keep(services);
                self.save(ui.ctx(), services);
            }
            controls::text(ui, name);
        });
        ui.horizontal(|ui| {
            let name = "Write a transcript afterwards";
            if switch(ui, &mut self.transcript, name).changed() {
                self.keep(services);
                self.save(ui.ctx(), services);
            }
            controls::text(ui, name);
        });
        if let Some(trouble) = &self.trouble {
            controls::trouble(ui, trouble);
        }
        let absent = self.resident == Resident::Absent;
        if absent {
            controls::trouble(ui, "Spyglass is not running. It records in the background.");
            if Action::new(Icon::Check, "Start Spyglass")
                .show(ui)
                .clicked()
            {
                if let Err(e) = (self.start)() {
                    log::failed("Starting Spyglass from the studio", format!("{e:#}"));
                    self.trouble = Some("Spyglass did not start. Unzip Spyglass again.".into());
                }
            }
        }
        let nothing = self.chosen.as_ref().is_some_and(Vec::is_empty);
        let why = if self.picker.is_missing() {
            Some("Nothing can be recorded without the sound recorder.")
        } else if nothing {
            Some("Tick at least one source to start.")
        } else if !services.settings.get().audio.consent_read {
            Some("Read the note at the top and choose “I understand” to start.")
        } else if services.settings.problem().is_some() {
            Some("Your settings cannot be read. Open the settings to repair them.")
        } else {
            None
        };
        ui.add_space(4.0);
        let ready = why.is_none() && !absent && !self.asking.is_running();
        ui.add_enabled_ui(ready, |ui| {
            let icon = spyglass_ui_model::commands::get(
                spyglass_ui_model::commands::CommandId::RecordAudio,
            )
            .icon;
            let start = Action::new(icon, "Start recording").look(Look::Main);
            if start.show_wide(ui, 44.0).clicked() {
                self.record(ui.ctx(), services);
            }
        });
        if let Some(why) = why {
            announce(&muted(ui, why));
        }
    }

    fn choosing(&mut self, ui: &mut Ui, services: &Arc<Services>, wishes: &mut Vec<Wish>) {
        let p = theme::current(ui.ctx());
        let frame = egui::Frame::new()
            .fill(color(p.window))
            .inner_margin(egui::Margin::symmetric(14, 9));
        let low = ui.ctx().content_rect().height() < LOW;
        if !low {
            Panel::bottom("audio start")
                .frame(frame)
                .show(ui, |ui| self.foot(ui, services));
        }
        CentralPanel::default().frame(frame).show(ui, |ui| {
            ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                ui.set_max_width(ui.available_width() - 10.0);
                self.news(ui, wishes);
                self.head(ui, services);
                let mut chosen = self.chosen.take().unwrap_or_default();
                let changed = self.picker.show(ui, services, &mut chosen);
                self.chosen = Some(chosen);
                if changed {
                    self.keep(services);
                    self.save(ui.ctx(), services);
                }
                if low {
                    ui.add_space(8.0);
                    self.foot(ui, services);
                }
            });
        });
    }
}

impl Page for AudioPage {
    fn title(&self) -> String {
        "Record audio - Spyglass Capture".into()
    }
    fn size(&self) -> Vec2 {
        SIZE
    }
    fn shows(&self, view: &View) -> bool {
        *view == View::Audio
    }

    fn show(&mut self, ui: &mut Ui, services: &Arc<Services>) -> Vec<Wish> {
        let ctx = ui.ctx().clone();
        let mut wishes = Vec::new();
        if ctx.input(|i| i.viewport().minimized) == Some(true) {
            self.unseen();
            return wishes;
        }
        self.hear(&ctx, services);
        if self.dirty {
            self.save(&ctx, services);
        }
        let status = self.status().cloned();
        match status.as_ref().and_then(|s| Some((s, s.audio.as_ref()?))) {
            Some((status, audio)) => {
                self.picker.stop();
                let p = theme::current(&ctx);
                let frame = egui::Frame::new().fill(color(p.window)).inner_margin(16);
                let pressed = CentralPanel::default().frame(frame).show(ui, |ui| {
                    let area = ScrollArea::vertical().auto_shrink(false);
                    area.show(ui, |ui| {
                        ui.set_max_width(ui.available_width() - 10.0);
                        if let Some(trouble) = &self.trouble {
                            controls::trouble(ui, trouble);
                        }
                        running::show(ui, status, audio)
                    })
                    .inner
                });
                match pressed.inner {
                    Some(running::Pressed::Run(id)) if !self.asking.is_running() => {
                        self.run(&ctx, services, Question::Run(id));
                    }
                    Some(running::Pressed::Keys) => wishes.push(Wish::Keys),
                    _ => {}
                }
            }
            None => self.choosing(ui, services, &mut wishes),
        }
        wishes
    }

    fn unseen(&mut self) {
        self.picker.stop();
        self.watch = None;
    }

    fn may_close(&mut self, ctx: &Context, _services: &Arc<Services>) -> Leave {
        if let Some(Err(problem)) = self.saving.take() {
            self.trouble = Some(problem.message);
        }
        if self.saving.is_running() || self.dirty {
            ctx.request_repaint_after_secs(0.03);
            return Leave::Wait;
        }
        // A start that is on its way still reaches the resident.
        if self.asking.is_running() && self.asking.seconds() < 3.0 {
            ctx.request_repaint_after_secs(0.03);
            return Leave::Wait;
        }
        self.unseen();
        Leave::Yes
    }
}
