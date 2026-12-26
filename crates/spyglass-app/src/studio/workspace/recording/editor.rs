//! The state of the sound editor: the edit, the selection, the view on the waveform, playing and
//! the work in the background. Drawing is in `wave` and `controls_bar`.
use super::{
    controls_bar,
    save::{self, Saved},
    wave::Drag,
};
use crate::{page::Leave, services::Services, theme::controls, work::Work};
use eframe::egui::{Context, Ui};
use spyglass_core::{
    history::Entry,
    job::JobContext,
    registry::Problem,
    sound::{Edit, History, Peaks, Piece},
};
use spyglass_platform::sound::{Player, SoundFile, Speaker};
use std::{
    path::Path,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

/// The rate at which the file is read for the waveform.
const DRAWN_RATE: u32 = 8_000;
/// The closest that the view goes in.
pub const CLOSEST_MS: f64 = 500.0;

/// What the reading of the file gives, while it goes on.
pub struct Reading {
    pub peaks: Peaks,
    /// As the file says, or as it was found at the end.
    pub length_ms: u64,
    pub done: bool,
    pub problem: Option<String>,
}

pub fn lock(reading: &Mutex<Reading>) -> MutexGuard<'_, Reading> {
    reading.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The question about edits that were not saved.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Asked {
    Now,
    Saving,
    /// Saving over the recording itself.
    Overwriting,
    Discard,
    Keep,
}

pub struct Editor {
    pub entry: Entry,
    pub reading: Arc<Mutex<Reading>>,
    loading: Work<()>,
    /// The length of the file is final.
    settled: bool,
    pub history: History,
    pub speaker: Box<dyn Speaker>,
    pub was_playing: bool,
    pub cursor: u64,
    /// Where a selection by keyboard or Shift+click starts.
    pub anchor: Option<u64>,
    pub selection: Option<(u64, u64)>,
    pub clipboard: Vec<Piece>,
    /// What the waveform shows: its start and its length. 0 long: everything.
    pub view: (f64, f64),
    pub drag: Option<Drag>,
    pub wave_id: Option<eframe::egui::Id>,
    pub more: bool,
    /// The two fields of the selection while somebody types in one.
    pub typed: [String; 2],
    pub saving: Work<Option<Saved>>,
    /// The user chose to save, over the recording itself or not. The page starts it.
    wanted: Option<bool>,
    saved: Option<Saved>,
    pub notice: Option<String>,
    pub asked: Option<Asked>,
}

impl Editor {
    pub fn new(entry: &Entry) -> Self {
        let reading = Arc::new(Mutex::new(Reading {
            peaks: Peaks::new(DRAWN_RATE, 1),
            length_ms: 0,
            done: false,
            problem: None,
        }));
        Self {
            entry: entry.clone(),
            reading,
            loading: Work::default(),
            settled: false,
            history: History::new(Edit::new(0)),
            speaker: Box::new(Player::new(&entry.path)),
            was_playing: false,
            cursor: 0,
            anchor: None,
            selection: None,
            clipboard: Vec::new(),
            view: (0.0, 0.0),
            drag: None,
            wave_id: None,
            more: false,
            typed: Default::default(),
            saving: Work::default(),
            wanted: None,
            saved: None,
            notice: None,
            asked: None,
        }
    }

    /// The file has another name now. The edits stay.
    pub fn follow(&mut self, file: &Path) {
        self.stop();
        self.entry.path = file.into();
        self.speaker = Box::new(Player::new(file));
    }

    /// The edit, once the length of the file is known.
    pub fn edit(&self) -> Option<&Edit> {
        (self.history.edit().original_length() > 0).then(|| self.history.edit())
    }

    pub fn length(&self) -> u64 {
        self.history.edit().length()
    }

    pub fn is_changed(&self) -> bool {
        let edit = self.history.edit();
        edit.original_length() > 0 && !edit.is_unchanged()
    }

    pub fn is_playing(&self) -> bool {
        self.speaker.now().playing
    }

    pub fn playing_ms(&self) -> Option<u64> {
        let now = self.speaker.now();
        now.playing.then_some(now.position_ms)
    }

    pub fn take_saved(&mut self) -> Option<Saved> {
        self.saved.take()
    }

    /// The time at which the next thing happens: the playhead, or the cursor.
    pub fn at(&self) -> u64 {
        self.playing_ms().unwrap_or(self.cursor).min(self.length())
    }

    pub fn play_from(&mut self, ms: u64) {
        self.notice = None;
        let ms = if ms >= self.length() { 0 } else { ms };
        self.cursor = ms;
        self.speaker.play(self.history.edit(), ms);
        self.was_playing = true;
    }

    /// Plays from the cursor, or the selection from its start. Pauses when it plays.
    pub fn play_or_pause(&mut self) {
        if self.is_playing() {
            self.cursor = self.speaker.now().position_ms;
            self.speaker.pause();
            self.was_playing = false;
            return;
        }
        let from = match self.selection {
            Some((from, to)) if !(from..to).contains(&self.cursor) => from,
            _ => self.cursor,
        };
        self.play_from(from);
    }

    pub fn stop(&mut self) {
        if self.is_playing() {
            self.speaker.stop();
            self.was_playing = false;
        }
    }

    pub fn select(&mut self, a: u64, b: u64) {
        let length = self.length();
        let (from, to) = (a.min(b).min(length), a.max(b).min(length));
        self.selection = (to > from).then_some((from, to));
    }

    pub fn clear_selection(&mut self) {
        (self.selection, self.anchor) = (None, None);
    }

    /// Changes the edit as one step of undo. The sound stops, because it plays the old edit.
    pub fn change<T>(&mut self, change: impl FnOnce(&mut Edit) -> T) -> T {
        self.stop();
        self.notice = None;
        let result = self.history.change(change);
        self.fit();
        result
    }

    /// Keeps the cursor and the view inside a sound that became shorter.
    pub fn fit(&mut self) {
        let length = self.length();
        self.cursor = self.cursor.min(length);
        if let Some((a, b)) = self.selection {
            self.select(a, b);
        }
        self.view = clamp_view(self.view, length);
    }

    pub fn undo(&mut self) {
        self.stop();
        self.history.undo();
        self.fit();
    }

    pub fn redo(&mut self) {
        self.stop();
        self.history.redo();
        self.fit();
    }

    pub fn delete(&mut self) {
        let Some((from, to)) = self.selection else {
            return;
        };
        self.change(|e| e.delete(from, to));
        self.clear_selection();
        self.cursor = from.min(self.length());
    }

    pub fn keep(&mut self) {
        let Some((from, to)) = self.selection else {
            return;
        };
        self.change(|e| e.keep(from, to));
        self.clear_selection();
        self.cursor = 0;
        self.view = (0.0, 0.0);
    }

    pub fn copy(&mut self) {
        if let Some((from, to)) = self.selection {
            self.clipboard = self.history.edit().copy(from, to);
            self.notice = Some("Copied. Choose Paste to put it in at the cursor.".into());
        }
    }

    pub fn cut(&mut self) {
        if self.selection.is_some() {
            self.copy();
            self.delete();
        }
    }

    /// Puts the copied sound in at the cursor, or in place of the selection.
    pub fn paste(&mut self) {
        if self.clipboard.is_empty() {
            return;
        }
        let pieces = self.clipboard.clone();
        let length: u64 = pieces.iter().map(Piece::length).sum();
        let over = self.selection;
        let at = over.map_or(self.cursor, |s| s.0);
        self.change(|e| {
            if let Some((from, to)) = over {
                e.delete(from, to);
            }
            e.insert(at, &pieces);
        });
        self.select(at, at + length);
        self.cursor = at;
    }

    /// For what works on the selection and keeps it.
    pub fn on_selection(&mut self, change: impl FnOnce(&mut Edit, u64, u64)) {
        if let Some((from, to)) = self.selection {
            self.change(|e| change(e, from, to));
        }
    }

    pub fn move_selection(&mut self, to: u64) {
        let Some((from, end)) = self.selection else {
            return;
        };
        if let Some((a, b)) = self.change(|e| e.move_range(from, end, to)) {
            self.selection = Some((a, b));
            self.cursor = a;
        }
    }

    fn load(&mut self, ctx: &Context) {
        if self.loading.is_running() || lock(&self.reading).done {
            return;
        }
        let (path, reading) = (self.entry.path.clone(), self.reading.clone());
        let window = ctx.clone();
        let viewport = ctx.viewport_id();
        self.loading.start(ctx, move |job| {
            read(&path, &reading, job, &|| {
                window.request_repaint_of(viewport)
            });
            Ok(())
        });
    }

    /// Takes over what the background work found.
    fn hear(&mut self, ctx: &Context, services: &Arc<Services>) {
        let _ = self.loading.take_if(lock(&self.reading).done);
        let (length, done) = {
            let reading = lock(&self.reading);
            (reading.length_ms, reading.done)
        };
        if !self.settled && length > 0 {
            let edit = self.history.edit();
            let untouched = !self.history.can_undo() && !self.history.can_redo();
            if edit.original_length() != length && untouched {
                self.history = History::new(Edit::new(length));
                self.fit();
            }
            self.settled = done;
        }
        match self.saving.take() {
            Some(Ok(Some(saved))) => {
                self.saved = Some(saved);
                services.captures_changed();
            }
            Some(Ok(None)) => self.notice = Some("Not saved. Your changes are still here.".into()),
            Some(Err(Problem { message, .. })) => {
                self.notice = Some(message);
                self.asked = None;
            }
            None => {}
        }
        // The end was reached, or the speakers gave up.
        let now = self.speaker.now();
        if self.was_playing && !now.playing {
            self.was_playing = false;
            self.cursor = now.position_ms.min(self.length());
        }
        if now.playing {
            ctx.request_repaint_after(Duration::from_millis(30));
        }
        if let Some(problem) = now.problem {
            self.notice = Some(problem);
        }
    }

    /// The whole file was read, so nothing here holds it any more.
    pub fn can_overwrite(&self) -> bool {
        self.settled && !self.loading.is_running()
    }

    /// As a new recording, or over this one.
    pub fn save(&mut self, over: bool) {
        self.wanted = Some(over);
    }

    pub fn take_wanted(&mut self) -> Option<bool> {
        self.wanted.take()
    }

    pub fn start_saving(&mut self, ctx: &Context, services: &Arc<Services>, over: bool) {
        if self.saving.is_running() {
            return;
        }
        self.stop();
        self.notice = None;
        let (services, entry) = (services.clone(), self.entry.clone());
        let edit = self.history.edit().clone();
        let window = ctx.clone();
        let viewport = ctx.viewport_id();
        self.saving.start(ctx, move |job| {
            let draw = || window.request_repaint_of(viewport);
            let save = if over { save::overwrite } else { save::export };
            save(&services, &entry, &edit, job, &draw)
        });
    }

    pub fn may_leave(&mut self, ctx: &Context) -> Leave {
        if !self.is_changed() || self.saved.is_some() {
            return Leave::Yes;
        }
        match self.asked {
            None => {
                self.stop();
                self.asked = Some(Asked::Now);
                ctx.request_repaint();
                Leave::Wait
            }
            Some(Asked::Now | Asked::Saving | Asked::Overwriting) => Leave::Wait,
            Some(Asked::Discard) => Leave::Yes,
            Some(Asked::Keep) => {
                self.asked = None;
                Leave::No
            }
        }
    }

    pub fn stays(&mut self) {
        self.asked = None;
    }

    fn question(&mut self, ui: &mut Ui) {
        if self.asked != Some(Asked::Now) {
            return;
        }
        let ctx = ui.ctx().clone();
        let can_overwrite = self.can_overwrite();
        let (answer, closed) = controls::dialog(
            &ctx,
            "unsaved sound",
            "Keep your changes to this recording?",
            |ui| controls_bar::question(ui, can_overwrite),
        );
        let answer = answer.or(closed.then_some(Asked::Keep));
        if let Some(answer) = answer {
            self.asked = Some(answer);
            if matches!(answer, Asked::Saving | Asked::Overwriting) {
                self.save(answer == Asked::Overwriting);
            }
            ctx.request_repaint();
        }
    }

    pub fn show(&mut self, ui: &mut Ui, services: &Arc<Services>) {
        let ctx = ui.ctx().clone();
        self.load(&ctx);
        self.hear(&ctx, services);
        self.keys(&ctx);
        self.toolbar(ui);
        self.waveform(ui);
        self.selection_line(ui);
        self.question(ui);
    }
}

/// A view that stays inside the sound.
pub fn clamp_view((from, long): (f64, f64), length: u64) -> (f64, f64) {
    let length = length as f64;
    if long <= 0.0 || long >= length {
        return (0.0, 0.0);
    }
    let long = long.max(CLOSEST_MS);
    (from.clamp(0.0, (length - long).max(0.0)), long)
}

/// Reads the whole file once for the waveform, a stretch at a time.
fn read(path: &Path, reading: &Mutex<Reading>, job: &JobContext, draw: &dyn Fn()) {
    let failed = |problem: String| {
        let mut reading = lock(reading);
        (reading.problem, reading.done) = (Some(problem), true);
    };
    let mut sound = match SoundFile::open(path, DRAWN_RATE, 1) {
        Ok(sound) => sound,
        Err(problem) => return failed(problem),
    };
    lock(reading).length_ms = sound.length_ms();
    draw();
    let mut drawn = Instant::now();
    loop {
        if job.cancelled() {
            return;
        }
        match sound.read() {
            Ok(Some(samples)) => lock(reading).peaks.push(&samples),
            Ok(None) => break,
            Err(problem) => return failed(problem),
        }
        if drawn.elapsed() > Duration::from_millis(100) {
            drawn = Instant::now();
            draw();
        }
    }
    let mut reading = lock(reading);
    reading.peaks.finish();
    reading.length_ms = reading.peaks.length_ms();
    reading.done = true;
}
