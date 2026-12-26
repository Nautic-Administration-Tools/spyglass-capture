//! Hosts the editor: opens a capture, saves the edits all the time, and copies, saves or shares
//! the finished picture.
mod effects;
mod save;
#[cfg(test)]
mod tests;

use crate::{
    history::copy_image,
    page::{Leave, Page, Wish},
    picture::{self, Finished},
    recovery::is_same,
    services::Services,
    theme::{
        self, color, controls,
        widgets::{callout, Action, Look},
    },
    work::Work,
};
use effects::EffectPanel;
use eframe::egui::{self, vec2, CentralPanel, Context, Panel, Ui, Vec2};
use save::{overwrite, save_as, save_new};
use spyglass_core::{document::Document, library::Edit, registry::Problem, Bitmap};
use spyglass_editor::{Editor, EditorAction, HostButton, Offers, SaveState};
use spyglass_render::codec;
use spyglass_ui_model::{icons::Icon, studio::View};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

const SIZE: Vec2 = vec2(1100.0, 760.0);
/// Closing waits this long for the disk before it says that something is wrong.
const PATIENCE: Duration = Duration::from_secs(4);
const NOT_READY: &str = "One moment, the last action is not ready yet.";

/// What an action on the finished picture ends with.
enum Done {
    Said(String),
    Share(Finished),
    /// This new capture, and what to say about it.
    New(PathBuf, String),
    /// The file holds the finished picture now, so it must be opened anew. What to say about it.
    Replaced(String),
    Nothing,
}

struct Open {
    editor: Editor,
    edit: Edit,
    /// Something was handed over to be saved, or an earlier session ended without closing.
    touched: bool,
}

pub struct EditPage {
    file: PathBuf,
    opening: Work<(Bitmap, Edit)>,
    open: Option<Open>,
    failed: Option<Problem>,
    actions: Work<Done>,
    /// The running action can write over the capture. A change in the meantime would be lost.
    locked: bool,
    /// Taken while closing, for `report`.
    outcome: Option<Result<Done, Problem>>,
    /// The user wants to leave as soon as the action is ready.
    leaving: bool,
    /// That action failed, so the window stays to say so.
    stay: bool,
    effect: Option<EffectPanel>,
    /// The user wants to leave, since this moment.
    closing: Option<Instant>,
    /// The edits could not be saved while closing.
    stuck: Option<String>,
    save_problem: Option<String>,
    leave_anyway: bool,
    /// Said once the picture is there.
    welcome: Option<String>,
    /// The buttons of the window in the tool row.
    lead: Vec<HostButton>,
    /// Closing is only for another capture, so the window stays.
    switching: bool,
    /// A question of the window is in front.
    held: bool,
}

fn open(services: &Services, file: &Path) -> Result<(Bitmap, Edit), Problem> {
    // Another window for the same capture may have closed a moment ago.
    services.saver.flush();
    let edit = services.library.open(file)?;
    let bytes = std::fs::read(file).map_err(|e| {
        let text = format!("The capture {} cannot be opened.", file.display());
        Problem::new(text, e.to_string())
    })?;
    Ok((codec::decode(&bytes)?, edit))
}

impl EditPage {
    pub fn new(file: PathBuf) -> Self {
        Self {
            file,
            opening: Work::default(),
            open: None,
            failed: None,
            actions: Work::default(),
            locked: false,
            outcome: None,
            leaving: false,
            stay: false,
            effect: None,
            closing: None,
            stuck: None,
            save_problem: None,
            leave_anyway: false,
            welcome: None,
            lead: Vec::new(),
            switching: false,
            held: false,
        }
    }

    /// A capture that an effect just made. The other one is still open, so this one says what it is.
    pub fn made_with(file: PathBuf, welcome: String) -> Self {
        Self {
            welcome: Some(welcome),
            ..Self::new(file)
        }
    }

    pub fn file(&self) -> &Path {
        &self.file
    }

    pub fn set_lead(&mut self, lead: Vec<HostButton>) {
        self.lead = lead;
    }

    /// A panel of the window stands in the place of the properties.
    pub fn set_beside(&mut self, beside: bool) {
        if let Some(open) = &mut self.open {
            open.editor.set_beside(beside);
        }
    }

    /// The tab beside the properties. See `Editor::set_tab`.
    pub fn set_tab(&mut self, tab: Option<(usize, &'static str)>) {
        if let Some(open) = &mut self.open {
            open.editor.set_tab(tab);
        }
    }

    /// The user chose a tool or a shape, and wants to see its properties.
    pub fn take_wants_properties(&mut self) -> bool {
        let open = self.open.as_mut();
        open.is_some_and(|open| open.editor.take_wants_properties())
    }

    /// True when the editor is there, so it draws the tool row.
    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    pub fn has_failed(&self) -> bool {
        self.failed.is_some()
    }

    /// The edits could not be saved, and the user has not answered yet.
    pub fn is_stuck(&self) -> bool {
        self.stuck.is_some()
    }

    /// Nothing is wrong and nothing runs, so another capture can take its place.
    pub fn is_idle(&self) -> bool {
        self.stuck.is_none()
            && self.closing.is_none()
            && self.effect.is_none()
            && !self.actions.is_running()
    }

    /// Closing is for another capture, or no longer.
    pub fn set_switching(&mut self, switching: bool) {
        self.switching = switching;
    }

    pub fn hold(&mut self, held: bool) {
        self.held = held;
    }

    pub fn notify(&mut self, text: impl Into<String>) {
        if let Some(open) = &mut self.open {
            open.editor.notify(text);
        }
    }

    /// Hands over a text or a drag in progress, before the editor leaves the screen.
    pub fn pause(&mut self, services: &Services) {
        if let Some(open) = &mut self.open {
            if let Some(document) = open.editor.finish() {
                open.keep(services, document);
            }
        }
    }

    /// Goes on with the background work while the editor is not drawn.
    pub fn tick(&mut self, ctx: &Context, services: &Arc<Services>) -> Vec<Wish> {
        self.hear(ctx, services);
        self.report(services).into_iter().collect()
    }

    fn hear(&mut self, ctx: &Context, services: &Arc<Services>) {
        let waiting = self.open.is_none() && self.failed.is_none();
        if waiting && !self.opening.is_running() {
            let (services, file) = (services.clone(), self.file.clone());
            self.opening.start(ctx, move |_| open(&services, &file));
        }
        match self.opening.take() {
            Some(Ok((original, edit))) => {
                let document = edit.document.clone();
                let mut editor = Editor::open(Arc::new(original), &self.file, document);
                editor.set_offers(Offers {
                    save_as: true,
                    overwrite: true,
                    share: true,
                    // The resident cannot pin a picture from the studio yet.
                    pin: false,
                });
                if let Some(text) = self.welcome.take() {
                    editor.notify(text);
                }
                let touched = edit.is_unfinished();
                self.open = Some(Open {
                    editor,
                    edit,
                    touched,
                });
            }
            Some(Err(problem)) => self.failed = Some(problem),
            None => {}
        }
    }

    fn handle(
        &mut self,
        ctx: &Context,
        services: &Arc<Services>,
        action: EditorAction,
    ) -> Option<Wish> {
        let open = self.open.as_mut()?;
        match action {
            EditorAction::Autosave(document) => {
                open.keep(services, document);
                return None;
            }
            EditorAction::Close => return Some(Wish::Close),
            EditorAction::Effect(id) => {
                self.effect = EffectPanel::new(services, &id, open.editor.original().clone());
                return None;
            }
            EditorAction::Pin => return None,
            EditorAction::Host(at) => return Some(Wish::Host(at)),
            EditorAction::PasteImage => return Some(Wish::PastePicture),
            EditorAction::Copy
            | EditorAction::SaveAs
            | EditorAction::Overwrite
            | EditorAction::Share => {}
        }
        // One at a time: a second file dialog over the first would only confuse.
        if self.actions.is_running() {
            open.editor.notify(NOT_READY);
            return None;
        }
        self.locked = matches!(action, EditorAction::SaveAs | EditorAction::Overwrite);
        let original = open.editor.original().clone();
        let mut edit = open.edit.clone();
        edit.document = open.editor.document().clone();
        let (file, services) = (self.file.clone(), services.clone());
        self.actions.start(ctx, move |_| {
            // Always drawn from the document of this moment, so nothing that is hidden on the
            // screen can be in the result.
            let finished = Finished::draw(&original, &edit.document, &file);
            match action {
                EditorAction::Copy => {
                    copy_image(&services, &finished)?;
                    Ok(Done::Said("Copied. You can paste it now.".into()))
                }
                EditorAction::SaveAs => save_as(&services, &finished, &edit),
                EditorAction::Overwrite => overwrite(&services, &finished, &edit),
                _ => Ok(Done::Share(finished)),
            }
        });
        None
    }

    /// The results of the actions, and how saving goes.
    fn report(&mut self, services: &Services) -> Option<Wish> {
        let open = self.open.as_mut()?;
        if let Some(problem) = services.saver.take_problem(&open.edit) {
            self.save_problem = Some(problem.message.clone());
            open.editor
                .set_save_state(SaveState::Failed(problem.message));
        } else if services.saver.is_saved(&open.edit) {
            open.editor.set_save_state(SaveState::Saved);
        }
        let outcome = self.outcome.take().or_else(|| self.actions.take())?;
        self.locked = false;
        match outcome {
            Ok(Done::Said(text)) => open.editor.notify(text),
            Ok(Done::Share(finished)) => return Some(Wish::Share(finished)),
            Ok(Done::New(file, welcome)) => return Some(Wish::Made { file, welcome }),
            Ok(Done::Replaced(text)) => {
                self.welcome = Some(text);
                self.open = None;
            }
            Ok(Done::Nothing) => {}
            Err(problem) => {
                open.editor.notify(problem.message);
                self.stay = std::mem::take(&mut self.leaving);
            }
        }
        None
    }

    fn stuck_view(&mut self, ui: &mut Ui) -> Option<Wish> {
        let why = self.stuck.clone()?;
        let mut wish = None;
        callout(
            ui,
            Icon::Warning,
            "Your edits are not saved yet",
            &why,
            |ui| {
                let again = Action::new(Icon::TryAgain, "Try again").look(Look::Main);
                if again.show(ui).clicked() {
                    self.stuck = None;
                    wish = Some(Wish::Close);
                }
                if Action::new(Icon::Edit, "Keep editing").show(ui).clicked() {
                    self.stuck = None;
                }
                let label = match self.switching {
                    true => "Go on without the last edits",
                    false => "Close without the last edits",
                };
                let leave = Action::new(Icon::Delete, label);
                if leave.show(ui).clicked() {
                    self.leave_anyway = true;
                    wish = Some(Wish::Close);
                }
            },
        );
        wish
    }
}

impl Open {
    fn keep(&mut self, services: &Services, document: Document) {
        self.edit.document = document;
        self.touched = true;
        services.saver.changed(self.edit.clone());
    }
}

impl Page for EditPage {
    fn title(&self) -> String {
        format!("{} - Spyglass Capture", picture::stem(&self.file))
    }
    fn size(&self) -> Vec2 {
        SIZE
    }
    fn shows(&self, view: &View) -> bool {
        // Two editors of one capture would replace each other's edits.
        let same_name = |a: &Path, b: &Path| {
            let name = |path: &Path| path.file_name().map(|n| n.to_string_lossy().to_lowercase());
            name(a) == name(b)
        };
        // Only a file with this name is worth a look at the disk.
        matches!(view, View::Edit(file) if *file == self.file
            || same_name(file, &self.file) && is_same(file, &self.file))
    }

    fn show(&mut self, ui: &mut Ui, services: &Arc<Services>) -> Vec<Wish> {
        let ctx = ui.ctx().clone();
        let p = theme::current(&ctx);
        self.hear(&ctx, services);
        let mut wishes = Vec::new();
        let frame = egui::Frame::new().fill(color(p.window)).inner_margin(16);
        if let Some(problem) = &self.failed {
            CentralPanel::default().frame(frame).show(ui, |ui| {
                let title = "This capture cannot be opened";
                callout(ui, Icon::Warning, title, &problem.message, |ui| {
                    let history = Action::new(Icon::OpenHistory, "Open the history");
                    if history.show(ui).clicked() {
                        wishes.push(Wish::Open(View::History));
                        wishes.push(Wish::Close);
                    }
                    if Action::new(Icon::Close, "Close").show(ui).clicked() {
                        wishes.push(Wish::Close);
                    }
                });
            });
            return wishes;
        }
        let Some(open) = &mut self.open else {
            CentralPanel::default().frame(frame).show(ui, |ui| {
                controls::muted(ui, "Opening the picture...");
            });
            return wishes;
        };
        let tools = services.tools();
        let effects = tools.registry.effects().iter().map(|effect| {
            let d = effect.descriptor();
            (d.id.clone(), d.label.clone())
        });
        open.editor.set_effects(effects.collect());
        open.editor.set_lead(self.lead.clone());
        if self.stuck.is_some() {
            Panel::top("not saved")
                .frame(egui::Frame::new().fill(color(p.window)).inner_margin(8))
                .show(ui, |ui| wishes.extend(self.stuck_view(ui)));
        }
        let busy = self.held || self.locked || self.effect.is_some() || self.closing.is_some();
        let Some(open) = &mut self.open else {
            return wishes;
        };
        let actions = if busy {
            // The keyboard belongs to the panel in front.
            ui.add_enabled_ui(false, |ui| open.editor.ui(ui)).inner
        } else {
            open.editor.ui(ui)
        };
        for action in actions {
            wishes.extend(self.handle(&ctx, services, action));
        }
        wishes.extend(self.report(services));
        if let (Some(panel), Some(open)) = (&mut self.effect, &self.open) {
            match panel.show(&ctx, services, open.editor.document()) {
                effects::Answer::Open => {}
                effects::Answer::Close => self.effect = None,
                // Another one would take the place of the first, and nobody would hear how that ends.
                effects::Answer::Keep(..) if self.actions.is_running() => {
                    if let Some(open) = &mut self.open {
                        open.editor.notify(NOT_READY);
                    }
                }
                effects::Answer::Keep(image, effect) => {
                    self.effect = None;
                    let (services, file) = (services.clone(), self.file.clone());
                    self.actions.start(&ctx, move |_| {
                        let (file, moved) = save_new(&services, &file, &image)?;
                        let usual =
                            format!("New capture with {effect}. The one before is unchanged.");
                        Ok(Done::New(file, moved.unwrap_or(usual)))
                    });
                }
            }
        }
        wishes
    }

    /// The document goes to the disk first. When that fails, the window stays and says so.
    fn may_close(&mut self, ctx: &Context, services: &Arc<Services>) -> Leave {
        let Some(open) = &mut self.open else {
            return Leave::Yes;
        };
        if self.leave_anyway {
            // Only the end of the program may stop waiting for them.
            if !self.switching {
                services.give_up_edits();
            }
            return Leave::Yes;
        }
        // A file that is being saved may not be cut off, and the user must hear when it fails.
        if self.outcome.is_none() {
            self.outcome = self.actions.take();
        }
        // All edits are in the file now, so nothing is left to save.
        if matches!(self.outcome, Some(Ok(Done::Replaced(_)))) {
            self.open = None;
            return Leave::Yes;
        }
        if matches!(self.outcome, Some(Ok(Done::Share(_) | Done::New(..)))) {
            // The next pass opens the other window first.
            ctx.request_repaint();
            return Leave::Wait;
        }
        self.leaving = self.actions.is_running();
        if self.leaving {
            ctx.request_repaint_after_secs(0.03);
            return Leave::Wait;
        }
        if std::mem::take(&mut self.stay) || matches!(self.outcome, Some(Err(_))) {
            self.closing = None;
            ctx.request_repaint();
            return Leave::No;
        }
        let Some(since) = self.closing else {
            if let Some(document) = open.editor.finish() {
                open.edit.document = document;
                open.touched = true;
            }
            if !open.touched {
                return Leave::Yes;
            }
            self.save_problem = None;
            self.closing = Some(Instant::now());
            services.saver.finished(open.edit.clone());
            ctx.request_repaint_after_secs(0.03);
            return Leave::Wait;
        };
        if services.saver.is_saved(&open.edit) {
            services.edits_changed();
            return Leave::Yes;
        }
        let late = since.elapsed() > PATIENCE;
        if self.save_problem.is_none() && !late {
            ctx.request_repaint_after_secs(0.03);
            return Leave::Wait;
        }
        let slow = "The disk does not answer. Wait a moment and try again.";
        self.stuck = Some(self.save_problem.take().unwrap_or_else(|| slow.into()));
        self.closing = None;
        Leave::No
    }

    fn stays(&mut self) {
        self.closing = None;
        self.leaving = false;
    }
}
