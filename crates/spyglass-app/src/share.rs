//! The share window: where to, who can see it, one yes for each destination, then the link.
pub mod memory;
mod place;
#[cfg(test)]
mod tests;
mod views;

use crate::{
    history::{copy_text, note_link},
    page::{Leave, Notice, Page, Wish},
    picture::{self, Finished},
    plugins::install::Installer,
    services::Services,
    theme::{self, color, controls},
    work::Work,
};
use eframe::egui::{self, vec2, CentralPanel, Context, Panel, ScrollArea, TextureHandle, Ui, Vec2};
use place::Place;
use spyglass_core::{
    log,
    registry::{Disclosure, Problem, Shared},
};
use spyglass_ui_model::studio::View;
use std::{path::PathBuf, sync::Arc};

const SIZE: Vec2 = vec2(560.0, 560.0);

enum Step {
    Choosing,
    /// The first time for this destination: the user sees where the picture goes.
    Asking(Disclosure),
    Sending(Work<Shared>),
    Done(Shared),
    Failed(Problem),
}

pub struct SharePage {
    /// The file whose finished picture is still to be made.
    file: PathBuf,
    picture: Option<Finished>,
    making: Work<Finished>,
    /// There is no picture that can be shared safely.
    unusable: Option<Problem>,
    preview: Option<TextureHandle>,
    place: Option<Place>,
    reading: Work<Place>,
    folder: Work<Option<PathBuf>>,
    storing: Work<String>,
    copying: Work<()>,
    approving: Work<()>,
    installer: Installer,
    step: Step,
    notice: Notice,
    trouble: Option<String>,
    started: bool,
}

impl SharePage {
    /// A capture with its saved edits.
    pub fn of_file(file: PathBuf) -> Self {
        Self {
            file,
            picture: None,
            making: Work::default(),
            unusable: None,
            preview: None,
            place: None,
            reading: Work::default(),
            folder: Work::default(),
            storing: Work::default(),
            copying: Work::default(),
            approving: Work::default(),
            installer: Installer::default(),
            step: Step::Choosing,
            notice: Notice::default(),
            trouble: None,
            started: false,
        }
    }

    /// A picture from the editor, as it is on the screen.
    pub fn of_picture(picture: Finished) -> Self {
        Self {
            picture: Some(picture.clone()),
            ..Self::of_file(picture.original)
        }
    }

    fn choose(&mut self, ctx: &Context, services: &Arc<Services>, id: String) {
        let services = services.clone();
        self.trouble = None;
        self.reading
            .start(ctx, move |_| place::read(&services, &id));
    }

    /// After a change to the destination or its keys.
    fn read_again(&mut self, ctx: &Context, services: &Arc<Services>) {
        if let Some(id) = self.place.as_ref().map(|place| place.id().to_owned()) {
            self.choose(ctx, services, id);
        }
    }

    fn start(&mut self, ctx: &Context, services: &Arc<Services>) {
        if self.picture.is_none() {
            let (services, file) = (services.clone(), self.file.clone());
            self.making
                .start(ctx, move |_| Finished::load(&services, &file));
        }
        if let Some(id) = place::first(services) {
            self.choose(ctx, services, id);
        }
    }

    fn hear(&mut self, ctx: &Context, services: &Arc<Services>) {
        if !std::mem::replace(&mut self.started, true) {
            self.start(ctx, services);
        }
        match self.making.take() {
            Some(Ok(picture)) => self.picture = Some(picture),
            Some(Err(problem)) => self.unusable = Some(problem),
            None => {}
        }
        if let (None, Some(picture)) = (&self.preview, &self.picture) {
            let small = picture::shrink(&picture.image, 320, 200);
            self.preview = Some(picture::texture(ctx, "share preview", &small));
        }
        // In the other steps the user reads about this place, or the picture is on its way there.
        let choosing = matches!(self.step, Step::Choosing);
        match self.reading.take_if(choosing) {
            Some(Ok(place)) => self.place = Some(place),
            Some(Err(problem)) => {
                self.place = None;
                self.trouble = Some(problem.message);
            }
            None => {}
        }
        if let Some(Ok(Some(folder))) = self.folder.take() {
            match place::set_folder(services, &folder) {
                Ok(id) => self.choose(ctx, services, id),
                Err(problem) => self.trouble = Some(problem.message),
            }
        }
        match self.storing.take() {
            Some(Ok(text)) if !text.is_empty() => self.notice.set(text),
            Some(Err(problem)) => {
                self.read_again(ctx, services);
                self.trouble = Some(problem.message);
            }
            _ => {}
        }
        match self.copying.take() {
            Some(Ok(())) => self.notice.set("Copied. You can paste it now."),
            Some(Err(problem)) => self.trouble = Some(problem.message),
            None => {}
        }
        match self.approving.take() {
            Some(Ok(())) => {
                self.step = Step::Choosing;
                self.read_again(ctx, services);
            }
            Some(Err(problem)) => self.step = Step::Failed(problem),
            None => {}
        }
        if let Step::Sending(work) = &mut self.step {
            match work.take() {
                Some(Ok(shared)) => self.step = Step::Done(shared),
                Some(Err(problem)) => self.step = Step::Failed(problem),
                None => {}
            }
        }
    }

    /// The user pressed Share. The first time, that only leads to the question.
    fn share(&mut self, ctx: &Context, services: &Arc<Services>) {
        let Some(place) = &self.place else { return };
        let what = place.disclosure();
        if services.share_memory.needs_a_yes(place.id(), &what) {
            self.step = Step::Asking(what);
        } else {
            self.send(ctx, services);
        }
    }

    /// The user pressed the button that names the server.
    fn agree(&mut self, ctx: &Context, services: &Arc<Services>, what: &Disclosure) {
        let Some(place) = &self.place else { return };
        match services.share_memory.agree(place.id(), what) {
            Ok(()) => self.send(ctx, services),
            Err(problem) => self.step = Step::Failed(problem),
        }
    }

    /// Runs once for each press. Nothing here tries again by itself, because the first attempt
    /// may have arrived.
    fn send(&mut self, ctx: &Context, services: &Arc<Services>) {
        let (Some(place), Some(picture)) = (&self.place, &self.picture) else {
            return;
        };
        // The plugin can be turned off or removed while this window is open.
        if let Err(problem) = place::find(services, place.id()) {
            (self.step, self.place) = (Step::Choosing, None);
            self.trouble = Some(problem.message);
            return;
        }
        let (place, picture, services) = (place.clone(), picture.clone(), services.clone());
        services.share_memory.set_last(place.id());
        let mut work = Work::default();
        work.start(ctx, move |job| {
            let to = &place.destination;
            let item = picture.export(|kind| to.accepts(kind))?;
            let shared = to.send(&item, &place.values, job)?;
            if let Err(e) = note_link(&services, &picture.original, &shared) {
                log::failed("Adding a link to the history", e);
            }
            Ok(shared)
        });
        self.step = Step::Sending(work);
    }

    fn copy(&mut self, ctx: &Context, services: &Arc<Services>, text: String) {
        let services = services.clone();
        self.copying
            .start(ctx, move |_| copy_text(&services, &text));
    }
}

impl Page for SharePage {
    fn title(&self) -> String {
        "Share - Spyglass Capture".into()
    }
    fn size(&self) -> Vec2 {
        SIZE
    }
    fn shows(&self, view: &View) -> bool {
        // A picture from the editor is not the same as the file.
        let still_choosing = matches!(self.step, Step::Choosing);
        self.making.is_running() && still_choosing && *view == View::Share(self.file.clone())
    }

    fn show(&mut self, ui: &mut Ui, services: &Arc<Services>) -> Vec<Wish> {
        let ctx = ui.ctx().clone();
        let p = theme::current(&ctx);
        self.hear(&ctx, services);
        let mut wishes = Vec::new();
        let frame = |fill| {
            let margin = egui::Margin::symmetric(16, 10);
            egui::Frame::new().fill(color(fill)).inner_margin(margin)
        };
        Panel::bottom("share state")
            .frame(frame(p.base))
            .show(ui, |ui| {
                let notice = self.notice.text(&ctx);
                let spoken = notice.is_some();
                let text = match (notice, &self.step) {
                    (Some(text), _) => text,
                    (_, Step::Sending(_)) => "Your capture stays on this computer as well.".into(),
                    (_, Step::Done(_) | Step::Failed(_)) => {
                        "Your capture is still on this computer.".into()
                    }
                    _ => "Nothing is sent until you press the button.".into(),
                };
                let text = controls::muted(ui, &text);
                if spoken {
                    controls::announce(&text);
                }
            });
        CentralPanel::default()
            .frame(frame(p.window))
            .show(ui, |ui| {
                ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                    ui.set_max_width(ui.available_width() - 10.0);
                    self.picture_line(ui);
                    ui.add_space(8.0);
                    wishes = self.step_view(ui, services);
                });
            });
        let added = self.installer.show(&ctx, services, &mut self.notice);
        if let Some(plugin) = added {
            // A picture that is on its way must still tell how that ends.
            if !matches!(self.step, Step::Sending(_)) {
                self.step = Step::Choosing;
            }
            if let Some(id) = place::of_plugin(services, &plugin) {
                self.choose(&ctx, services, id);
            }
        }
        wishes
    }

    /// Closing stops a picture that is on its way. When the program ends before that, a part of a
    /// file could stay behind, or a link that already came could be lost.
    fn may_close(&mut self, ctx: &Context, services: &Arc<Services>) -> Leave {
        self.hear(ctx, services);
        let sending = match &self.step {
            Step::Sending(work) => {
                work.cancel();
                true
            }
            _ => false,
        };
        let adding = self.installer.finish().is_none();
        if sending || adding || self.storing.is_running() || self.copying.is_running() {
            ctx.request_repaint_after_secs(0.03);
            return Leave::Wait;
        }
        Leave::Yes
    }
}
