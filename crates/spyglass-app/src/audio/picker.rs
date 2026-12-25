//! The list of sound sources to tick, with a level meter beside each ticked one. The audio window
//! and the settings use the same one.
use super::probe::{waker, Heard, Listening, MISSING};
use crate::{
    services::Services,
    theme::{
        self, color, controls, edge, icons,
        widgets::{describe, show_focus, Action},
        RADIUS,
    },
};
use eframe::egui::{
    accesskit, pos2, vec2, FontId, Id, Rect, Role, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo,
};
use spyglass_core::{
    audio::{AudioSource, FoundSource},
    recording::Report,
};
use spyglass_ui_model::icons::Icon;

const METER: f32 = 96.0;
const WAITING: &str = "Not running now. Spyglass records it as soon as it starts.";

#[derive(Default)]
pub struct Picker {
    listening: Option<Box<dyn Listening>>,
    /// What the levels belong to.
    asked: Vec<AudioSource>,
    levels: Vec<u8>,
    /// `None` until the first list.
    found: Option<Vec<FoundSource>>,
    trouble: Option<String>,
    missing: bool,
}

type Belongs = fn(&AudioSource) -> bool;

struct Offer {
    source: AudioSource,
    hint: &'static str,
}

impl Picker {
    /// Stops the recorder. The last list stays.
    pub fn stop(&mut self) {
        self.listening = None;
        self.levels.clear();
        self.asked.clear();
    }

    pub fn is_listening(&self) -> bool {
        self.listening.is_some()
    }

    /// The recorder program is not there.
    pub fn is_missing(&self) -> bool {
        self.missing
    }

    fn hear(&mut self, ui: &Ui, services: &Services, chosen: &[AudioSource]) {
        let ctx = ui.ctx();
        if ctx.input(|i| i.viewport().minimized) == Some(true) {
            return self.stop();
        }
        if self.listening.is_none() && self.trouble.is_none() {
            match services.sounds.start(waker(ctx)) {
                Ok(listening) => {
                    self.listening = Some(listening);
                    self.asked.clear();
                    self.send(chosen);
                }
                Err(e) => {
                    spyglass_core::log::failed("Listing sound sources", format!("{e:#}"));
                    self.trouble = Some(MISSING.into());
                    self.missing = true;
                }
            }
        } else if self.asked != chosen {
            self.send(chosen);
        }
        while let Some(heard) = self.listening.as_mut().and_then(|l| l.next()) {
            match heard {
                Heard::Report(Report::Sources { found }) => self.found = Some(found),
                Heard::Report(Report::Levels { levels }) => self.levels = levels,
                Heard::Report(Report::Failed { message }) => {
                    self.trouble = Some(format!("{message}."));
                    self.stop();
                }
                Heard::Report(_) => {}
                Heard::Ended => {
                    self.trouble
                        .get_or_insert_with(|| "The list of devices stopped.".into());
                    self.stop();
                }
            }
        }
    }

    fn send(&mut self, chosen: &[AudioSource]) {
        if let Some(listening) = &mut self.listening {
            self.asked = chosen.to_vec();
            self.levels.clear();
            if listening.listen(chosen).is_err() {
                self.trouble = Some("The list of devices stopped.".into());
                self.stop();
            }
        }
    }

    fn level(&self, source: &AudioSource) -> u8 {
        let at = self.asked.iter().position(|s| s.is_same(source));
        at.and_then(|at| self.levels.get(at)).copied().unwrap_or(0)
    }

    /// Found sources of one kind, and the chosen ones that are not there now.
    fn group(&self, chosen: &[AudioSource], belongs: fn(&AudioSource) -> bool) -> Vec<Offer> {
        let found = self.found.as_deref().unwrap_or_default();
        let mut here: Vec<_> = found.iter().filter(|f| belongs(&f.source)).collect();
        here.sort_by_key(|f| (!f.active, f.source.label().to_lowercase()));
        let mut all: Vec<_> = here
            .into_iter()
            .map(|f| Offer {
                source: f.source.clone(),
                hint: match (&f.source, f.active) {
                    (AudioSource::App { .. }, true) => "Playing sound now",
                    (_, true) => "Windows uses this one now",
                    _ => "",
                },
            })
            .collect();
        for source in chosen.iter().filter(|s| belongs(s)) {
            if !all.iter().any(|offer| offer.source.is_same(source)) {
                let hint = match source {
                    _ if self.found.is_none() => "",
                    AudioSource::App { .. } => WAITING,
                    _ => "Not connected now.",
                };
                let source = source.clone();
                all.push(Offer { source, hint });
            }
        }
        all
    }

    /// True when the choice changed.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        services: &Services,
        chosen: &mut Vec<AudioSource>,
    ) -> bool {
        self.hear(ui, services, chosen);
        let before = chosen.clone();
        if let Some(trouble) = self.trouble.clone() {
            controls::trouble(ui, &trouble);
            let again = Action::new(Icon::TryAgain, "Try again");
            if again.show(ui).clicked() {
                self.trouble = None;
                self.missing = false;
                ui.ctx().request_repaint();
            }
        }
        for source in [AudioSource::DefaultSpeakers, AudioSource::DefaultMicrophone] {
            let offer = Offer { source, hint: "" };
            self.row(ui, &offer, chosen);
        }
        if let Some(text) = heard_twice(chosen) {
            controls::trouble(ui, &text);
        }
        let groups: [(&str, Belongs); 3] = [
            ("Microphones", |s| {
                matches!(s, AudioSource::Microphone { .. })
            }),
            ("Apps", |s| matches!(s, AudioSource::App { .. })),
            ("Speakers and headsets", |s| {
                matches!(s, AudioSource::Speakers { .. })
            }),
        ];
        for (name, belongs) in groups {
            let offers = self.group(chosen, belongs);
            if offers.is_empty() {
                continue;
            }
            ui.add_space(6.0);
            controls::heading(ui, name);
            for offer in offers {
                self.row(ui, &offer, chosen);
            }
        }
        if self.found.is_none() && self.is_listening() {
            controls::muted(ui, "Looking for devices and apps...");
        }
        *chosen != before
    }

    fn row(&self, ui: &mut Ui, offer: &Offer, chosen: &mut Vec<AudioSource>) {
        let at = chosen.iter().position(|s| s.is_same(&offer.source));
        let level = at.map(|_| self.level(&offer.source));
        if tick(ui, at.is_some(), offer.source.label(), offer.hint, level) {
            match at {
                Some(at) => {
                    chosen.remove(at);
                }
                None => chosen.push(offer.source.clone()),
            }
            ui.ctx().request_repaint();
        }
    }
}

/// One short line when an app is ticked and also the speakers that play it.
fn heard_twice(chosen: &[AudioSource]) -> Option<String> {
    let speakers = chosen.iter().find(|s| s.is_speakers())?;
    let apps: Vec<_> = chosen
        .iter()
        .filter(|s| matches!(s, AudioSource::App { .. }))
        .map(AudioSource::label)
        .collect();
    let (who, verb, them) = match apps.as_slice() {
        [] => return None,
        [one] => ((*one).to_owned(), "is", "it"),
        _ => ("The ticked apps".to_owned(), "are", "they"),
    };
    let speakers = match speakers {
        AudioSource::DefaultSpeakers => "all sound of this computer",
        other => other.label(),
    };
    Some(format!(
        "{who} {verb} already part of {speakers}, so {them} would be heard twice."
    ))
}

/// A check box with its label, a line under it, and the meter. True when it was pressed.
fn tick(ui: &mut Ui, on: bool, label: &str, hint: &str, level: Option<u8>) -> bool {
    let p = theme::current(ui.ctx());
    let width = ui.available_width();
    let text_width = (width - 34.0 - METER - 12.0).max(80.0);
    let wrap = |ui: &Ui, text: &str, size: f32, ink, width| {
        let font = FontId::proportional(size);
        ui.painter().layout(text.into(), font, ink, width)
    };
    let name = wrap(ui, label, 13.0, color(p.text), text_width);
    // The line under it has the whole width, also under the meter.
    let more = (!hint.is_empty()).then(|| wrap(ui, hint, 11.5, color(p.muted), width - 38.0));
    let head = name.size().y.max(18.0) + 10.0;
    let height = head + more.as_ref().map_or(0.0, |m| m.size().y - 2.0);
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::CheckBox, ui.is_enabled(), on, label));
    if !hint.is_empty() {
        describe(&response, |node| node.set_description(hint));
    }
    if response.hovered() {
        ui.painter().rect_filled(rect, RADIUS, color(p.hover));
    }
    let middle = rect.top() + head / 2.0;
    let square = Rect::from_center_size(pos2(rect.left() + 13.0, middle), Vec2::splat(16.0));
    let (fill, line) = match on {
        true => (color(p.accent), color(p.accent)),
        false => (color(p.window), color(p.muted)),
    };
    let stroke = Stroke::new(1.5, line);
    ui.painter()
        .rect(square, 3.0, fill, stroke, StrokeKind::Inside);
    if on {
        icons::paint_in(
            ui.painter(),
            square.shrink(2.0),
            Icon::Check,
            color(p.on_accent),
        );
    }
    let top = middle - name.size().y / 2.0;
    ui.painter()
        .galley(pos2(rect.left() + 30.0, top), name, color(p.text));
    if let Some(more) = more {
        let at = pos2(rect.left() + 30.0, rect.top() + head - 6.0);
        ui.painter().galley(at, more, color(p.muted));
    }
    if let Some(level) = level {
        let area = Rect::from_min_size(
            pos2(rect.right() - METER - 6.0, middle - 4.0),
            vec2(METER, 8.0),
        );
        meter(ui, response.id.with("level"), area, label, level);
    }
    show_focus(ui, &response, rect);
    response.clicked()
}

/// How full the bar is. Peaks of speech are small numbers, so the scale is in decibels.
fn fill(level: u8) -> f32 {
    if level == 0 {
        return 0.0;
    }
    let decibels = 20.0 * (f32::from(level.min(100)) / 100.0).log10();
    ((decibels + 48.0) / 48.0).clamp(0.04, 1.0)
}

pub fn meter(ui: &mut Ui, id: Id, area: Rect, of: &str, level: u8) {
    let p = theme::current(ui.ctx());
    let response = ui.interact(area, id, Sense::hover());
    let name = format!("Level of {of}");
    response.widget_info(|| WidgetInfo::labeled(Role::ProgressIndicator, true, &name));
    describe(&response, |node| {
        node.set_numeric_value(f64::from(level));
        node.set_min_numeric_value(0.0);
        node.set_max_numeric_value(100.0);
        node.set_live(accesskit::Live::Off);
    });
    let line = Stroke::new(1.0, color(edge(p)));
    ui.painter()
        .rect(area, 4.0, color(p.window), line, StrokeKind::Inside);
    if level > 0 {
        let mut part = area.shrink(1.5);
        part.set_width(part.width() * fill(level));
        let ink = match level >= 98 {
            true => color(p.warn),
            false => color(p.accent),
        };
        ui.painter().rect_filled(part, 3.0, ink);
    }
}

/// "All sound of this computer, My microphone".
pub fn summary(sources: &[AudioSource]) -> String {
    let names: Vec<_> = sources.iter().map(AudioSource::label).collect();
    names.join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_warning_and_the_scale() {
        let teams = AudioSource::App {
            program: "teams.exe".into(),
            name: "Teams".into(),
        };
        let mut chosen = vec![teams, AudioSource::DefaultMicrophone];
        assert_eq!(heard_twice(&chosen), None);
        chosen.push(AudioSource::DefaultSpeakers);
        assert_eq!(
            heard_twice(&chosen).as_deref(),
            Some(
                "Teams is already part of all sound of this computer, so it would be heard twice."
            )
        );
        assert_eq!((fill(0), fill(100)), (0.0, 1.0));
        assert!(fill(10) > 0.5);
    }
}
