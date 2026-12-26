//! The lines of a transcript: hear one, correct one, say that it is right.
use super::{Around, Transcript};
use crate::{
    ai, history,
    services::Services,
    theme::{
        self, color, controls,
        widgets::{describe, show_focus, Action, Look},
    },
    work::Work,
};
use eframe::egui::{
    self,
    text::{LayoutJob, TextFormat},
    Align, FontSelection, Label, RichText, Role, Sense, Ui, UiBuilder, WidgetInfo,
};
use spyglass_core::{
    ai::{Reading, Subtitles},
    sound::Said,
};
use spyglass_ui_model::icons::Icon;
use std::sync::Arc;

/// "1:05", "1:02:09"
pub(crate) fn time(ms: u64) -> String {
    let s = ms / 1000;
    match s / 3600 {
        0 => format!("{}:{:02}", s / 60, s % 60),
        hours => format!("{hours}:{:02}:{:02}", s / 60 % 60, s % 60),
    }
}

impl Transcript {
    pub(super) fn lines(
        &mut self,
        ui: &mut Ui,
        services: &Arc<Services>,
        result: &Reading,
        around: Around<'_>,
        may_redo: bool,
    ) -> Option<u64> {
        let said = Self::said(result, around.edit);
        self.tools(ui, services, result, &said, may_redo);
        let mut play = self.speakers(ui, services, result, &said, around.edit.is_some(), may_redo);
        if said.is_empty() {
            controls::muted(ui, "Everything that was said is cut out of the recording.");
        }
        let playing = around.playing_ms.and_then(|at| {
            let found = said.iter().rev().find(|s| s.segment.from_ms <= at);
            found
                .filter(|s| at < s.segment.to_ms)
                .map(|s| (s.index, s.segment.from_ms))
        });
        let playable = around.edit.is_some();
        for line in &said {
            let now = playing == Some((line.index, line.segment.from_ms));
            if self.correcting {
                self.field(ui, services, result, line);
            } else if let Some(from) = row(ui, line, now, playable) {
                play = Some(from);
            }
        }
        let follow = playing.map(|p| p.0);
        if follow != self.followed {
            self.followed = follow;
        }
        play
    }

    fn tools(
        &mut self,
        ui: &mut Ui,
        services: &Arc<Services>,
        result: &Reading,
        said: &[Said],
        may_redo: bool,
    ) {
        ui.horizontal_wrapped(|ui| {
            let copy = Action::new(Icon::Copy, "Copy text").show(ui);
            if copy.clicked() {
                let segments: Vec<_> = said.iter().map(|s| s.segment.clone()).collect();
                let text = Subtitles::Txt.write(&segments);
                self.notice = Some(match history::copy_text(services, &text) {
                    Ok(()) => "The text is copied. You can paste it now.".into(),
                    Err(problem) => problem.message,
                });
            }
            let save = Action::new(Icon::SaveAs, "Save transcript as").show(ui);
            if save.clicked() {
                let segments = said.iter().map(|s| s.segment.clone()).collect();
                self.save_as(ui.ctx(), services, result.clone(), segments);
            }
            let correct = Action::new(Icon::Edit, "Correct text")
                .selected(self.correcting)
                .show(ui);
            if correct.clicked() {
                self.correcting = !self.correcting;
                self.flush();
            }
            if result.reviewed {
                controls::muted(ui, "Checked");
            } else {
                let right = Action::new(Icon::Check, "Looks right").show(ui);
                if right.clicked() {
                    self.change(ui.ctx(), services, result.id.clone(), |r| r.reviewed = true);
                }
            }
            if may_redo {
                let again = Action::new(Icon::TryAgain, "Transcribe again").look(Look::Quiet);
                if again.show(ui).clicked() {
                    let work = self.work(services, true);
                    self.ask(ui, services, work);
                }
            }
        });
        if result.needs_check() {
            for check in &result.checks {
                controls::trouble(ui, check);
            }
        }
    }

    fn field(&mut self, ui: &mut Ui, services: &Arc<Services>, result: &Reading, line: &Said) {
        let index = line.index;
        let at = time(line.segment.from_ms);
        let response = ui
            .horizontal(|ui| {
                controls::muted(ui, &at);
                self.choose_speaker(ui, services, result, line);
                let text = &line.segment.text;
                let draft = self.drafts.entry(index);
                let draft = draft.or_insert_with(|| (text.clone(), text.clone()));
                let width = ui.available_width() - 4.0;
                controls::field(ui, &format!("Text at {at}"), &mut draft.1, "", width)
            })
            .inner;
        let Some(draft) = self.drafts.get_mut(&index) else {
            return;
        };
        if response.lost_focus() && draft.0 != draft.1 {
            let (before, text) = draft.clone();
            self.drafts.remove(&index);
            self.change(ui.ctx(), services, result.id.clone(), move |r| {
                correct(r, index, &before, &text);
            });
        } else if !response.has_focus() && !response.lost_focus() {
            // Follows the disk, as long as nobody types here.
            *draft = (line.segment.text.clone(), line.segment.text.clone());
        }
    }

    pub(super) fn change(
        &mut self,
        ctx: &egui::Context,
        services: &Arc<Services>,
        id: String,
        change: impl FnOnce(&mut Reading) + Send + 'static,
    ) {
        let store = ai::results(services);
        // Another correction may still be on its way; each reads the result again under a lock.
        let mut writing = Work::default();
        writing.start(ctx, move |_| {
            let done = store.change(&id, change);
            Ok(done
                .err()
                .map(|e| format!("The change could not be saved: {e}.")))
        });
        self.writing.push(writing);
    }
}

/// Changes one line, unless something else is there by now: the number can belong to another line
/// after a new transcript.
pub(super) fn correct(result: &mut Reading, index: usize, before: &str, now: &str) {
    let mut shown = result.shown().clone();
    let line = shown.segments.get_mut(index);
    if let Some(line) = line.filter(|line| line.text == before) {
        now.clone_into(&mut line.text);
        result.corrected = Some(shown);
    }
}

/// One line. A click plays from there, when there is sound to play.
fn row(ui: &mut Ui, line: &Said, now: bool, playable: bool) -> Option<u64> {
    let p = theme::current(ui.ctx());
    let segment = &line.segment;
    let at = time(segment.from_ms);
    let who = match segment.speaker.is_empty() {
        true => String::new(),
        false => format!("{}: ", segment.speaker),
    };
    let sense = if playable {
        Sense::click()
    } else {
        Sense::hover()
    };
    let background = ui.painter().add(egui::Shape::Noop);
    let inner = ui.scope_builder(UiBuilder::new().sense(sense), |ui| {
        ui.horizontal_top(|ui| {
            ui.set_width(ui.available_width());
            let small = RichText::new(&at).size(12.0).color(color(p.muted));
            ui.add_sized([52.0, 18.0], Label::new(small).selectable(false));
            let mut text = LayoutJob::default();
            let font = FontSelection::Default.resolve(ui.style());
            let part = |tint| TextFormat::simple(font.clone(), color(tint));
            text.append(&who, 0.0, part(p.accent));
            text.append(&segment.text, 0.0, part(p.text));
            ui.add(Label::new(text).wrap().selectable(!playable));
        });
    });
    let response = inner.response;
    if playable {
        let name = format!("Play from {at}: {who}{}", segment.text);
        response.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), &name));
    }
    if now {
        describe(&response, |node| node.set_description("Playing now"));
    }
    if now || (playable && (response.hovered() || response.has_focus())) {
        let rect = response.rect.expand2(egui::vec2(4.0, 1.0));
        let fill = egui::Shape::rect_filled(rect, theme::RADIUS, color(p.hover));
        ui.painter().set(background, fill);
        if now {
            let mut bar = rect;
            bar.set_width(3.0);
            ui.painter().rect_filled(bar, 1.0, color(p.accent));
        }
    }
    if now && !ui.clip_rect().contains_rect(response.rect) {
        response.scroll_to_me(Some(Align::Center));
    }
    if playable {
        show_focus(ui, &response, response.rect);
    }
    (playable && response.clicked()).then_some(segment.from_ms)
}
