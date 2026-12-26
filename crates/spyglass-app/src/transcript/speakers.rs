//! Who speaks: a name for each voice, and what to do when the voices are not right.
use super::{lines::time, Transcript};
use crate::{
    ai,
    services::Services,
    theme::{
        controls,
        widgets::{Action, Look},
    },
    work::Work,
};
use eframe::egui::{Key, Ui};
use spyglass_core::{
    ai::{voices, NamedBy, Reading, Voice, VoiceStore},
    registry::Problem,
    sound::Said,
};
use spyglass_ui_model::icons::Icon;
use std::sync::Arc;

/// People may be with more, but then "Find out" does no worse.
const MOST: u8 = 12;
/// Known names that are offered at once.
const OFFERED: usize = 8;

/// A speaker who gets a name.
pub(super) struct Naming {
    who: String,
    name: String,
    remember: bool,
    known: Work<Vec<String>>,
    names: Vec<String>,
    fresh: bool,
}

/// What a speaker without a name is called on the screen.
fn shown(name: &str) -> &str {
    if name.is_empty() {
        "One speaker"
    } else {
        name
    }
}

/// Those with a voice first, and then those whom the user put in a line.
fn all(result: &Reading) -> Vec<Voice> {
    let mut all = result.voices.clone();
    for line in &result.shown().segments {
        if !line.speaker.is_empty() && !all.iter().any(|v| v.name == line.speaker) {
            all.push(Voice {
                name: line.speaker.clone(),
                ..Voice::default()
            });
        }
    }
    all
}

/// "Speaker 3", when there are two.
fn next(speakers: &[Voice]) -> String {
    let mut number = speakers.len() + 1;
    loop {
        let name = format!("Speaker {number}");
        if !speakers.iter().any(|v| v.name == name) {
            return name;
        }
        number += 1;
    }
}

impl Transcript {
    /// The row above the lines. Returns a moment to play from.
    pub(super) fn speakers(
        &mut self,
        ui: &mut Ui,
        services: &Arc<Services>,
        result: &Reading,
        said: &[Said],
        playable: bool,
        may_redo: bool,
    ) -> Option<u64> {
        let speakers = all(result);
        if result.voices.is_empty() {
            let can = may_redo && services.settings.get().ai.tell_speakers;
            if can && !said.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    let tell = Action::new(Icon::Person, "Tell speakers apart").look(Look::Quiet);
                    if tell.show(ui).clicked() {
                        let work = self.work(services, true);
                        self.ask(ui, services, work);
                    }
                });
            }
        }
        if speakers.is_empty() {
            return None;
        }
        let talks = |name: &str| -> u64 {
            let mine = said.iter().filter(|s| s.segment.speaker == name);
            mine.map(|s| s.segment.to_ms.saturating_sub(s.segment.from_ms))
                .sum()
        };
        ui.horizontal_wrapped(|ui| {
            for voice in &speakers {
                let long = time(talks(&voice.name));
                let label = format!("{}  ·  {long}", shown(&voice.name));
                let name = format!("Name {}, who speaks {long}", shown(&voice.name));
                let is_open = self.naming.as_ref().is_some_and(|n| n.who == voice.name);
                let chip = Action::new(Icon::Person, &label)
                    .name(&name)
                    .selected(is_open);
                if chip.show(ui).clicked() {
                    self.naming = (!is_open).then(|| Naming::new(ui, services, voice));
                    self.counting = false;
                }
            }
            if may_redo && !result.voices.is_empty() {
                let wrong = Action::new(Icon::TryAgain, "Wrong number of speakers?")
                    .look(Look::Quiet)
                    .selected(self.counting);
                if wrong.show(ui).clicked() {
                    self.counting = !self.counting;
                    self.naming = None;
                }
            }
        });
        let guessed = speakers.iter().any(|v| v.named_by == NamedBy::Spyglass);
        if self.naming.is_none() && guessed {
            controls::muted(
                ui,
                "Spyglass recognised a voice. Click a name when it is not right.",
            );
        } else if self.naming.is_none() && speakers.iter().all(|v| v.named_by == NamedBy::Nobody) {
            controls::muted(ui, "Click a speaker to give a name.");
        }
        if self.counting && may_redo {
            controls::card(ui, |ui| {
                self.how_many(ui);
                controls::muted(
                    ui,
                    "Two speakers who are one person? Give both the same name instead.",
                );
                let again = Action::new(Icon::TryAgain, "Transcribe again").look(Look::Main);
                let again = again.name("Transcribe again with this number of speakers");
                if again.show(ui).clicked() {
                    self.counting = false;
                    let work = self.work(services, true);
                    self.ask(ui, services, work);
                }
            });
        }
        self.naming(ui, services, result, &speakers, said, playable)
    }

    pub(super) fn how_many(&mut self, ui: &mut Ui) {
        let numbers = (1..=MOST).map(|n| (Some(n), n.to_string()));
        let options: Vec<_> = std::iter::once((None, "Find out".to_owned()))
            .chain(numbers)
            .collect();
        ui.horizontal_wrapped(|ui| {
            controls::muted(ui, "Number of speakers");
            controls::dropdown(ui, "Number of speakers", 120.0, &mut self.count, &options);
        });
    }

    fn naming(
        &mut self,
        ui: &mut Ui,
        services: &Arc<Services>,
        result: &Reading,
        speakers: &[Voice],
        said: &[Said],
        playable: bool,
    ) -> Option<u64> {
        let naming = self.naming.as_mut()?;
        let Some(voice) = speakers.iter().find(|v| v.name == naming.who) else {
            // It got another name in the meantime.
            self.naming = None;
            return None;
        };
        if let Some(Ok(names)) = naming.known.take() {
            naming.names = names;
        }
        let remembers = services.settings.get().ai.remember_voices;
        let (mut play, mut save, mut close) = (None, false, false);
        controls::card(ui, |ui| {
            let who = shown(&naming.who);
            controls::text(ui, &format!("Who is {who}?"));
            let label = format!("Name of {who}");
            let width = ui.available_width().min(280.0);
            let field = controls::field(ui, &label, &mut naming.name, "Name", width);
            if std::mem::take(&mut naming.fresh) {
                field.request_focus();
            }
            save = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            let typed = naming.name.trim().to_lowercase();
            let fits = |n: &&String| n.to_lowercase().starts_with(&typed) && **n != naming.name;
            let offered: Vec<_> = naming.names.iter().filter(fits).take(OFFERED).collect();
            let mut chosen = None;
            if !offered.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    for name in offered {
                        let say = format!("Use the name {name}");
                        let known = Action::new(Icon::Person, name).name(&say).look(Look::Quiet);
                        if known.show(ui).clicked() {
                            chosen = Some(name.clone());
                        }
                    }
                });
            }
            if let Some(name) = chosen {
                naming.name = name;
            }
            let name = naming.name.trim();
            if name != naming.who && speakers.iter().any(|v| v.name == name) {
                controls::muted(ui, &format!("Both become {name}, as one speaker."));
            }
            if !remembers {
                controls::muted(ui, "Remembering voices is off in the settings.");
            } else if voice.is_clear() {
                ui.horizontal_wrapped(|ui| {
                    controls::switch(ui, &mut naming.remember, "Remember this voice");
                    controls::text(ui, "Remember this voice");
                });
                controls::muted(
                    ui,
                    "Spyglass then knows this voice in the next recording. It stays on this computer.",
                );
            } else if voice.print.is_empty() {
                controls::muted(
                    ui,
                    "Spyglass did not listen to this voice, so it cannot remember it.",
                );
            } else {
                controls::muted(ui, "This voice is too short to remember.");
            }
            ui.horizontal_wrapped(|ui| {
                let button = Action::new(Icon::Check, "Save name").look(Look::Main);
                save |= button.show(ui).clicked();
                let mine = said.iter().filter(|s| s.segment.speaker == naming.who);
                let longest = mine.max_by_key(|s| s.segment.to_ms - s.segment.from_ms);
                if let Some(line) = longest.filter(|_| playable) {
                    let say = format!("Listen to {who}");
                    if Action::new(Icon::Play, "Listen")
                        .name(&say)
                        .show(ui)
                        .clicked()
                    {
                        play = Some(line.segment.from_ms);
                    }
                }
                close = Action::new(Icon::Close, "Cancel")
                    .name("Cancel naming")
                    .show(ui)
                    .clicked();
            });
        });
        if save && !naming.name.trim().is_empty() {
            let (who, name) = (naming.who.clone(), naming.name.trim().to_owned());
            // A choice that was not offered changes nothing.
            let remember = (remembers && voice.is_clear()).then_some(naming.remember);
            self.name_speaker(ui, services, result.id.clone(), who, name, remember);
            close = true;
        }
        if close {
            self.naming = None;
        }
        play
    }

    fn name_speaker(
        &mut self,
        ui: &Ui,
        services: &Arc<Services>,
        id: String,
        who: String,
        name: String,
        remember: Option<bool>,
    ) {
        // Lines that are being typed keep their place, but are written first.
        self.flush();
        let (store, people) = (ai::results(services), VoiceStore::new(services.paths.ai()));
        let services = services.clone();
        let mut writing = Work::default();
        writing.start(ui.ctx(), move |_| {
            let mut voice = None;
            let done = store.change(&id, |r| voice = voices::rename(r, &who, &name));
            if let Err(e) = done {
                return Ok(Some(format!("The name could not be saved: {e}.")));
            }
            services.captures_changed();
            let learned = match (voice, remember) {
                (Some(voice), Some(remember)) => people.learn(&id, &voice, remember),
                _ => Ok(()),
            };
            Ok(learned
                .err()
                .map(|e| format!("The name is saved, but the voice could not be remembered: {e}.")))
        });
        self.writing.push(writing);
    }

    /// Beside a line that is corrected.
    pub(super) fn choose_speaker(
        &mut self,
        ui: &mut Ui,
        services: &Arc<Services>,
        result: &Reading,
        line: &Said,
    ) {
        let speakers = all(result);
        if speakers.is_empty() {
            return;
        }
        let new = next(&speakers);
        let mut options: Vec<_> = speakers
            .iter()
            .map(|v| (v.name.clone(), shown(&v.name).to_owned()))
            .collect();
        options.push((new, "Somebody else".to_owned()));
        let mut who = line.segment.speaker.clone();
        let name = format!("Speaker at {}", time(line.segment.from_ms));
        if controls::dropdown(ui, &name, 160.0, &mut who, &options) {
            let (index, text) = (line.index, line.segment.text.clone());
            self.change(ui.ctx(), services, result.id.clone(), move |r| {
                let mut shown = r.shown().clone();
                let line = shown.segments.get_mut(index);
                if let Some(line) = line.filter(|line| line.text == text) {
                    line.speaker = who;
                    r.corrected = Some(shown);
                }
            });
        }
    }
}

impl Naming {
    fn new(ui: &Ui, services: &Arc<Services>, voice: &Voice) -> Self {
        let has_name = voice.named_by != NamedBy::Nobody;
        let store = VoiceStore::new(services.paths.ai());
        let mut known = Work::default();
        known.start(ui.ctx(), move |_| {
            let people = store
                .read()
                .map_err(|e| Problem::new(e.to_string(), "voices"))?;
            Ok(people.people.into_iter().map(|p| p.name).collect())
        });
        Self {
            who: voice.name.clone(),
            name: match has_name {
                true => voice.name.clone(),
                false => String::new(),
            },
            remember: true,
            known,
            names: Vec::new(),
            fresh: true,
        }
    }
}
