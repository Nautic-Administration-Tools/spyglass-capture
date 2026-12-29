//! The editor window: the tools, the capture, and the history as a strip below it.
mod import;
mod recording;
mod side;
#[cfg(test)]
mod tests;
mod views;

use super::{
    home_page::{answer, LEAVE},
    windows::window_title,
};
use crate::{
    edit::EditPage,
    history::{self, HistoryPage, Picked},
    home::Resident,
    page::{Leave, Page, Wish},
    recovery::is_same,
    services::Services,
    work::Work,
};
use eframe::egui::{Context, Event, Key, Modifiers, Ui, Vec2, ViewportCommand};
use import::{import, Imported, Source, PICTURES};
use spyglass_core::history::{Entry, Kind};
use spyglass_ui_model::{commands::CommandId, studio::Question, studio::View};
use std::{
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
    time::Duration,
};

const SIZE: Vec2 = eframe::egui::vec2(1100.0, 760.0);
/// The recent captures take room that a lower window needs for the picture.
const LOW: f32 = 340.0;

/// The buttons before the tools, by their place.
const HISTORY: usize = 0;
const OPEN: usize = 1;
const CAPTURE: usize = 2;
const SETTINGS: usize = 3;
/// The last one, and only beside a picture.
const ABOUT: usize = 4;
const HELP: usize = 5;
const TEXT: usize = 6;

/// A capture that is wanted, and what to say about it.
#[derive(Clone)]
struct Target {
    file: PathBuf,
    welcome: Option<String>,
    /// A video or sound recording: it has no editor.
    recording: Option<Entry>,
}

impl Target {
    fn picture(file: PathBuf, welcome: Option<String>) -> Self {
        Self {
            file,
            welcome,
            recording: None,
        }
    }
}

/// What the editor can draw on. A recording or document has another view.
fn is_picture(file: &Path) -> bool {
    let extension = file
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default();
    // Also what comes from outside, as in `kind.rs` of `spyglass-ai`.
    const OTHERS: [&str; 14] = [
        "pdf", "m4a", "mp3", "wav", "wma", "flac", "aac", "3gp", "mp4", "mov", "m4v", "wmv", "avi",
        "mkv",
    ];
    !OTHERS
        .iter()
        .any(|other| extension.eq_ignore_ascii_case(other))
}

pub struct Workspace {
    /// By which this window is known to the others.
    number: u64,
    services: Option<Arc<Services>>,
    current: Option<EditPage>,
    /// The history, shown as the strip.
    history: HistoryPage,
    /// The video or sound recording that is shown in place of a picture.
    recording: Option<recording::Recording>,
    /// The capture that takes the place of this one, as soon as this one is saved.
    target: Option<Target>,
    /// A recording or document that was asked for by its file. The history says what it is.
    seeking: Option<PathBuf>,
    sought: Work<(PathBuf, Option<Entry>)>,
    /// That capture, while the user answers why this one cannot be saved.
    blocked: Option<Target>,
    strip_hidden: bool,
    side: side::Side,
    /// The dialog for "Open file".
    choosing: Work<Option<PathBuf>>,
    importing: Work<Imported>,
    resident: Resident,
    question: Work<Resident>,
    asked: bool,
    had_focus: bool,
    pasted: bool,
    trouble: Option<String>,
    titled: String,
}

impl Workspace {
    /// Without a capture: an empty canvas.
    pub fn empty() -> Self {
        static NUMBER: AtomicU64 = AtomicU64::new(0);
        Self {
            number: NUMBER.fetch_add(1, Ordering::Relaxed),
            services: None,
            current: None,
            history: HistoryPage::default(),
            recording: None,
            target: None,
            seeking: None,
            sought: Work::default(),
            blocked: None,
            strip_hidden: false,
            side: side::Side::default(),
            choosing: Work::default(),
            importing: Work::default(),
            resident: Resident::Unknown,
            question: Work::default(),
            asked: false,
            had_focus: false,
            pasted: false,
            trouble: None,
            titled: String::new(),
        }
    }

    /// Any capture. A recording or document is shown in place of a picture.
    pub fn edit(file: PathBuf) -> Self {
        if is_picture(&file) {
            return Self::with(EditPage::new(file));
        }
        Self {
            seeking: Some(file),
            ..Self::empty()
        }
    }

    pub fn made_with(file: PathBuf, welcome: String) -> Self {
        Self::with(EditPage::made_with(file, welcome))
    }

    fn with(page: EditPage) -> Self {
        Self {
            current: Some(page),
            ..Self::empty()
        }
    }

    fn say(&mut self, text: String) {
        match &mut self.current {
            Some(current) if current.is_open() => current.notify(text),
            _ => self.trouble = Some(text),
        }
    }

    /// Opens a capture in this window, or brings the window that has it to the front.
    fn request(&mut self, services: &Services, target: Target, wishes: &mut Vec<Wish>) {
        if services.is_edited_elsewhere(self.number, &target.file) {
            wishes.push(Wish::Open(View::Edit(target.file)));
            return;
        }
        self.trouble = None;
        self.blocked = None;
        if self.has(&target.file) {
            self.target = None;
        } else {
            self.target = Some(target);
        }
    }

    fn has(&self, file: &Path) -> bool {
        if self
            .recording
            .as_ref()
            .is_some_and(|r| r.entry.path == file)
        {
            return true;
        }
        let document = self.side.document.as_ref();
        if document.is_some_and(|d| d.path == file) {
            return true;
        }
        let view = View::Edit(file.to_path_buf());
        self.current.as_ref().is_some_and(|c| c.shows(&view))
    }

    /// Saves the capture here first, as closing does. When that fails, it stays.
    fn switch(&mut self, ctx: &Context, services: &Arc<Services>) -> Option<Wish> {
        let target = self.target.clone()?;
        if let Some(current) = &mut self.current {
            current.set_switching(true);
            match current.may_close(ctx, services) {
                Leave::Wait => return None,
                Leave::No => {
                    self.target = None;
                    if current.is_stuck() {
                        self.blocked = Some(target);
                    }
                    ctx.request_repaint();
                    return None;
                }
                Leave::Yes => {}
            }
        }
        // Edits of a sound recording are asked about first.
        if let Some(recording) = &mut self.recording {
            match recording.may_leave(ctx) {
                Leave::Wait => return None,
                Leave::No => {
                    self.target = None;
                    return None;
                }
                Leave::Yes => {}
            }
        }
        self.target = None;
        ctx.request_repaint();
        self.drop_document();
        if let Some(entry) = target.recording {
            self.current = None;
            if entry.kind == Kind::Document {
                self.recording = None;
                self.show_document(entry);
                return None;
            }
            self.recording = Some(recording::Recording::new(entry));
            return None;
        }
        self.recording = None;
        self.current = Some(match target.welcome {
            Some(text) => EditPage::made_with(target.file.clone(), text),
            None => EditPage::new(target.file.clone()),
        });
        Some(Wish::Opened(target.file))
    }

    fn choose(&mut self, ctx: &Context, services: &Arc<Services>) {
        if self.choosing.is_running() || self.importing.is_running() {
            return;
        }
        let services = services.clone();
        self.choosing.start(ctx, move |_| {
            let filter = ("Pictures", PICTURES);
            Ok(services.desktop.choose_file("Open a picture", filter))
        });
    }

    fn bring_in(&mut self, ctx: &Context, services: &Arc<Services>, source: Source) {
        if self.importing.is_running() {
            return;
        }
        self.trouble = None;
        let services = services.clone();
        self.importing
            .start(ctx, move |_| import(&services, source));
    }

    fn capture(&mut self, ctx: &Context, services: &Services) {
        // The user wants a picture of what lies behind this window.
        ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
        let question = Question::Run(CommandId::CaptureRegion);
        self.ask(ctx, services, question, LEAVE);
    }

    fn ask(&mut self, ctx: &Context, services: &Services, question: Question, delay: Duration) {
        let resident = services.resident.clone();
        let (window, id) = (ctx.clone(), ctx.viewport_id());
        self.question.start(ctx, move |job| {
            std::thread::sleep(delay);
            let answer = answer(&resident, &question, Duration::ZERO, job);
            if delay > Duration::ZERO && answer == Resident::Absent {
                window.send_viewport_cmd_to(id, ViewportCommand::Minimized(false));
            }
            Ok(answer)
        });
    }

    fn hear(&mut self, ctx: &Context, services: &Arc<Services>, wishes: &mut Vec<Wish>) {
        self.history.hear(ctx, services);
        if let Some(answered) = self.question.take() {
            self.resident = answered.unwrap_or(Resident::Absent);
        }
        // Spyglass may have started or stopped while another window was in front.
        let focused = ctx.input(|i| i.viewport().focused) == Some(true);
        let back = focused && !std::mem::replace(&mut self.had_focus, focused);
        self.had_focus = focused;
        if !self.question.is_running() && (back || !self.asked) {
            self.asked = true;
            self.ask(ctx, services, Question::Status, Duration::ZERO);
        }
        match self.choosing.take() {
            Some(Ok(Some(file))) => self.bring_in(ctx, services, Source::File(file)),
            Some(Err(problem)) => self.say(problem.message),
            Some(Ok(None)) | None => {}
        }
        self.seek(ctx, services, wishes);
        match self.importing.take() {
            Some(Ok((file, welcome))) => {
                self.request(services, Target::picture(file, welcome), wishes);
            }
            Some(Err(problem)) => self.say(problem.message),
            None => {}
        }
    }

    /// Asks for a file that has no picture, such as a sound recording.
    fn want(&mut self, services: &Services, file: PathBuf, wishes: &mut Vec<Wish>) {
        if is_picture(&file) {
            self.request(services, Target::picture(file, None), wishes);
        } else if !self.has(&file) || self.is_outdated(&file) {
            self.seeking = Some(file);
        }
    }

    /// The sound of the recording here went away or came back, so the page is another one.
    fn is_outdated(&self, file: &Path) -> bool {
        let shown = self.recording.as_ref().map(|r| &r.entry);
        shown
            .filter(|entry| entry.path == file)
            .is_some_and(|entry| match entry.kind {
                Kind::Audio => !file.exists(),
                Kind::Transcript => file.exists(),
                _ => false,
            })
    }

    fn seek(&mut self, ctx: &Context, services: &Arc<Services>, wishes: &mut Vec<Wish>) {
        match self.sought.take() {
            // Another one was asked for in the meantime.
            Some(Ok((file, _))) if self.seeking.as_ref() != Some(&file) => {}
            Some(Ok((file, Some(entry)))) => {
                self.seeking = None;
                // Else the page that is there would stay. Its edits are of sound that changed.
                self.recording
                    .take_if(|r| r.entry.path == file && r.entry.kind != entry.kind);
                let mut target = Target::picture(file, None);
                target.recording = Some(entry);
                self.request(services, target, wishes);
            }
            Some(Ok((file, None))) => {
                self.seeking = None;
                self.history.open_outside(ctx, services, &file);
            }
            Some(Err(problem)) => {
                self.seeking = None;
                self.say(problem.message);
            }
            None => {}
        }
        if let Some(file) = self.seeking.clone().filter(|_| !self.sought.is_running()) {
            let services = services.clone();
            self.sought.start(ctx, move |_| {
                let entry = history::entry_of(&services, &file)?;
                Ok((file, entry))
            });
        }
    }

    /// Ctrl+O, Ctrl+F, a dropped picture, and Ctrl+V when no editor is there to hear it.
    fn input(&mut self, ctx: &Context, services: &Arc<Services>) {
        if ctx.memory(|m| m.top_modal_layer().is_some()) {
            return;
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::O)) {
            self.choose(ctx, services);
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::F)) {
            self.strip_hidden = false;
            self.history.find();
        }
        let dropped = ctx.input(|i| i.raw.dropped_files.first().map(|f| f.path().to_owned()));
        if let Some(file) = dropped {
            self.bring_in(ctx, services, Source::File(file));
        }
        let editor = self.current.as_ref().is_some_and(EditPage::is_open);
        let sound = self.recording.as_ref().is_some_and(|r| r.takes_paste());
        if editor || sound || ctx.text_edit_focused() {
            return;
        }
        let events = ctx.input(|i| i.events.clone());
        for event in events {
            match event {
                Event::Paste(_) | Event::PasteImage(_) => {
                    self.pasted = true;
                    self.bring_in(ctx, services, Source::Clipboard);
                }
                // A picture alone gives no paste event, only the release of the key.
                Event::Key {
                    key: Key::V,
                    pressed: false,
                    modifiers,
                    ..
                } if modifiers.command && !std::mem::take(&mut self.pasted) => {
                    self.bring_in(ctx, services, Source::Clipboard);
                }
                _ => {}
            }
        }
    }

    fn pressed(
        &mut self,
        ctx: &Context,
        services: &Arc<Services>,
        button: usize,
        wishes: &mut Vec<Wish>,
    ) {
        match button {
            HISTORY => wishes.push(Wish::Open(View::History)),
            OPEN => self.choose(ctx, services),
            CAPTURE => self.capture(ctx, services),
            SETTINGS => wishes.push(Wish::Open(View::Settings)),
            ABOUT => wishes.push(Wish::Open(View::About)),
            HELP => {
                let help = spyglass_core::paths::help();
                if let Err(error) = services.desktop.open_file(&help) {
                    self.say(error.to_string());
                }
            }
            TEXT => self.side.text_open = !self.side.text_open,
            _ => {}
        }
        ctx.request_repaint();
    }

    fn picked(
        &mut self,
        ctx: &Context,
        services: &Arc<Services>,
        picked: Picked,
        wishes: &mut Vec<Wish>,
    ) {
        match picked {
            Picked::Hide => self.strip_hidden = true,
            // The sound came back from the recycle bin: the history must hear of it first.
            Picked::Open(entry) if entry.kind == Kind::Transcript && entry.path.exists() => {
                self.seeking = Some(entry.path);
            }
            Picked::Open(entry) if entry.kind != Kind::Transcript && !entry.path.exists() => {
                self.say("That file was moved or deleted. Right-click it to find it.".into());
            }
            Picked::Open(entry) => {
                let mut target = Target::picture(entry.path.clone(), None);
                // It has no picture, so the editor must not try to open it.
                target.recording = (entry.kind != Kind::Image).then_some(*entry);
                self.request(services, target, wishes);
            }
            // Shown again, now without the player.
            Picked::OnlyTranscript(file) => {
                if self
                    .recording
                    .as_ref()
                    .is_some_and(|r| r.entry.path == file)
                {
                    self.seeking = Some(file);
                }
            }
            // Its file is in the recycle bin, so the editor lets it go.
            Picked::Gone(file) => {
                let shown = self.current.as_ref();
                if shown.is_some_and(|c| c.file() == file && c.is_idle()) {
                    self.current = None;
                }
                self.recording.take_if(|r| r.entry.path == file);
                if self.side.document.as_ref().is_some_and(|d| d.path == file) {
                    self.drop_document();
                }
            }
        }
        ctx.request_repaint();
    }

    /// What the windows of the capture and of the library ask for.
    fn handle(
        &mut self,
        ctx: &Context,
        services: &Arc<Services>,
        asked: Vec<Wish>,
        was_stuck: bool,
    ) -> Vec<Wish> {
        let mut wishes = Vec::new();
        let failed = self.current.as_ref().is_some_and(EditPage::has_failed);
        let history = |w: &Wish| matches!(w, Wish::Open(View::History));
        // A capture that cannot be opened gives way to the empty canvas, and the window stays.
        let give_way = failed && asked.iter().any(history);
        for wish in asked {
            match wish {
                Wish::Open(View::History) if give_way => {
                    self.current = None;
                    wishes.push(Wish::Open(View::History));
                }
                Wish::Close if give_way => {}
                // The answer to "not saved yet" goes on to the other capture.
                Wish::Close if was_stuck && self.blocked.is_some() => {
                    self.target = self.blocked.take();
                    ctx.request_repaint();
                }
                Wish::Open(View::Edit(file)) => self.want(services, file, &mut wishes),
                Wish::Host(button) => self.pressed(ctx, services, button, &mut wishes),
                Wish::PastePicture => self.bring_in(ctx, services, Source::Clipboard),
                other => wishes.push(other),
            }
        }
        // "Keep editing".
        if self.current.as_ref().is_none_or(|c| !c.is_stuck()) {
            self.blocked = None;
        }
        wishes
    }

    /// Tells the other windows what is in this editor, and names the window.
    fn announce(&mut self, ctx: &Context, services: &Services) {
        let mut files: Vec<&Path> = self.current.iter().map(EditPage::file).collect();
        let coming = self.target.iter().filter(|t| t.recording.is_none());
        files.extend(coming.map(|t| t.file.as_path()));
        services.set_editing(self.number, &files);
        let title = self.title();
        if title != self.titled {
            ctx.send_viewport_cmd(ViewportCommand::Title(window_title(&title)));
            self.titled = title;
        }
    }
}

impl Page for Workspace {
    fn title(&self) -> String {
        match (&self.current, &self.recording) {
            (Some(current), _) => current.title(),
            (None, Some(shown)) => {
                format!("{} - Spyglass Capture", history::name(&shown.entry))
            }
            (None, None) => match &self.side.document {
                Some(entry) => format!("{} - Spyglass Capture", history::name(entry)),
                None => "Editor - Spyglass Capture".into(),
            },
        }
    }

    fn size(&self) -> Vec2 {
        SIZE
    }

    fn shows(&self, view: &View) -> bool {
        match view {
            View::Editor => true,
            View::Edit(file) => {
                let coming = self.target.as_ref().is_some_and(|t| is_same(&t.file, file))
                    || self.seeking.as_ref().is_some_and(|f| is_same(f, file));
                coming || self.has(file)
            }
            _ => false,
        }
    }

    fn take(&mut self, view: &View) -> bool {
        let idle = self.target.is_none()
            && self.blocked.is_none()
            && self.current.as_ref().is_none_or(EditPage::is_idle);
        match view {
            View::Edit(file) if self.is_outdated(file) => self.seeking = Some(file.clone()),
            View::Edit(file) if self.has(file) => self.target = None,
            View::Edit(file) if idle && !is_picture(file) => self.seeking = Some(file.clone()),
            View::Edit(file) if idle => {
                self.target = Some(Target::picture(file.clone(), None));
                // So that no other window opens it in the meantime.
                if let Some(services) = &self.services {
                    let mut files: Vec<&Path> = self.current.iter().map(EditPage::file).collect();
                    files.push(file);
                    services.set_editing(self.number, &files);
                }
            }
            _ => return false,
        }
        true
    }

    fn show(&mut self, ui: &mut Ui, services: &Arc<Services>) -> Vec<Wish> {
        let ctx = ui.ctx().clone();
        self.services = Some(services.clone());
        let mut wishes = Vec::new();
        self.hear(&ctx, services, &mut wishes);
        self.input(&ctx, services);
        let was_stuck = self.current.as_ref().is_some_and(EditPage::is_stuck);
        let asked = self.draw(ui, services, &mut wishes);
        wishes.extend(self.handle(&ctx, services, asked, was_stuck));
        wishes.extend(self.switch(&ctx, services));
        self.announce(&ctx, services);
        wishes
    }

    fn may_close(&mut self, ctx: &Context, services: &Arc<Services>) -> Leave {
        self.side.flush();
        // A picture that is being brought in must reach the disk.
        if self.importing.is_running() {
            ctx.request_repaint_after_secs(0.03);
            return Leave::Wait;
        }
        if let Some(current) = &mut self.current {
            current.set_switching(false);
            self.target = None;
            self.blocked = None;
            match current.may_close(ctx, services) {
                Leave::Yes => {}
                other => {
                    return other;
                }
            }
        }
        if let Some(recording) = &mut self.recording {
            match recording.may_leave(ctx) {
                Leave::Yes => {}
                other => return other,
            }
        }
        let leave = self.history.may_close(ctx, services);
        match leave {
            Leave::Yes => services.set_editing(self.number, &[]),
            Leave::No => self.stays(),
            Leave::Wait => {}
        }
        leave
    }

    fn unseen(&mut self) {
        self.side.unseen();
    }

    fn stays(&mut self) {
        if let Some(current) = &mut self.current {
            current.stays();
        }
        if let Some(recording) = &mut self.recording {
            recording.stays();
        }
        self.history.stays();
    }
}
