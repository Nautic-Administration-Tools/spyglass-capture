//! The history window: every capture, with one search box.
mod bulk;
mod dates;
mod delete;
mod details;
mod filters;
mod grid;
mod groups;
mod librarian;
mod reading;
mod strip;
#[cfg(test)]
mod tests;
mod thumbs;

use crate::{
    page::{Leave, Notice, Page, Wish},
    picture::Finished,
    services::Services,
    theme::{self, color, controls},
    work::Work,
};
use dates::When;
use delete::Deleting;
pub use details::name;
use eframe::egui::{self, vec2, CentralPanel, Context, Key, Modifiers, Panel, Ui, Vec2};
pub use grid::paint_mark;
use groups::{GroupBy, Section};
use librarian::{Librarian, News, Order, PART};
pub use reading::undo_name;
use spyglass_core::{
    history::{CaptureFile, Entry, History, HistoryError, Kind, Query},
    inbox::Inbox,
    registry::{Problem, Shared},
};
use spyglass_ui_model::studio::View;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::Arc,
};
pub use strip::{Picked, RecordingAction};

/// When it was made, how large it is, and so on.
pub fn facts(entry: &Entry, services: &Services) -> String {
    details::facts(entry, services, false)
}
use thumbs::Thumbs;

const SIZE: Vec2 = vec2(960.0, 660.0);

/// Threads that need a window to wake.
struct Helpers {
    librarian: Librarian,
    thumbs: Thumbs,
}

/// What a background action of this window ends with.
enum Done {
    Said(&'static str),
    Found(i64, PathBuf),
    Recycled,
    /// Many were deleted. `kept` could not go to the recycle bin and are still there.
    Bulk {
        removed: usize,
        kept: usize,
    },
    /// The recycle bin does not take this file, for this reason.
    NoBin(Box<Entry>, String),
    /// The earlier name is back.
    Renamed,
    Nothing,
}

#[derive(Default)]
pub struct HistoryPage {
    helpers: Option<Helpers>,
    text: String,
    kind: Option<Kind>,
    when: When,
    pinned_only: bool,
    group: GroupBy,
    /// Where each group starts. `None` until the librarian has read them.
    sections: Option<Vec<Section>>,
    /// The groups of this round were asked for.
    sections_asked: bool,
    /// Goes up with every new search and every change.
    round: u64,
    /// Set until the first answer to a new search arrives.
    new_search: bool,
    parts: BTreeMap<u64, Vec<Entry>>,
    asked: BTreeSet<u64>,
    /// `None` until the first answer.
    total: Option<u64>,
    /// Place in the list and the capture itself.
    selected: Option<(usize, i64)>,
    grid: grid::Grid,
    deleting: Option<Deleting>,
    bulk: Option<bulk::Bulk>,
    work: Work<Done>,
    /// Files on their way to the recycle bin. Each one must also leave the list.
    recycling: Vec<Work<Done>>,
    /// The dialog for a capture that was moved.
    finding: Work<Done>,
    /// The user wants to close the window as soon as the work is done.
    leaving: bool,
    notice: Notice,
    trouble: Option<String>,
    unusable: Option<HistoryError>,
    /// Where the earlier history was put.
    backup: Option<PathBuf>,
    edit_round: u64,
    had_focus: bool,
    /// Of the bar at the bottom, as it was drawn last.
    details_height: f32,
    /// The same list as a strip under the editor.
    strip: strip::Strip,
    reading: reading::Reading,
}

impl HistoryPage {
    fn query(&self, services: &Services) -> Query {
        let now = (services.now_ms)();
        Query {
            text: self.text.clone(),
            from_ms: self.when.start_ms(now, services.local_minutes),
            before_ms: None,
            kinds: match self.kind {
                Some(kind) => vec![kind],
                None => self.strip.kinds(),
            },
            pinned_only: self.pinned_only,
            by_type: self.group == GroupBy::Type,
            tag: self.reading.tag.clone(),
            category: self.reading.category.clone(),
            to_check: self.reading.to_check,
        }
    }

    fn search(&mut self) {
        self.reload();
        self.new_search = true;
        self.sections = None;
        self.selected = None;
        self.reading.marked.clear();
        self.reading.anchor = None;
        self.grid.go_to_top();
    }

    fn reload(&mut self) {
        self.round += 1;
        self.asked.clear();
        self.sections_asked = false;
    }

    fn entry(&self, index: usize) -> Option<&Entry> {
        let part = self.parts.get(&(index as u64 / u64::from(PART)))?;
        part.get(index % PART as usize)
    }

    fn selected_entry(&self) -> Option<&Entry> {
        let (index, id) = self.selected?;
        self.entry(index).filter(|e| e.id == id)
    }

    fn ask(&self, order: Order) {
        if let Some(helpers) = &self.helpers {
            helpers.librarian.ask(order);
        }
    }

    /// Asks for the parts that these places need, and drops parts that are far away.
    fn need(&mut self, places: std::ops::Range<usize>, services: &Services) {
        let part = |place: usize| place as u64 / u64::from(PART);
        let (first, last) = (part(places.start), part(places.end.max(1) - 1));
        self.parts
            .retain(|index, _| *index + 2 >= first && *index <= last + 2);
        self.asked
            .retain(|index| *index + 2 >= first && *index <= last + 2);
        if self.group != GroupBy::Nothing && !std::mem::replace(&mut self.sections_asked, true) {
            self.ask(Order::Sections {
                round: self.round,
                query: self.query(services),
                by: self.group,
                now_ms: (services.now_ms)(),
                local_minutes: services.local_minutes,
            });
        }
        for index in first..=last {
            if self.asked.insert(index) {
                self.ask(Order::Part {
                    round: self.round,
                    query: self.query(services),
                    index,
                });
            }
        }
    }

    /// Call it before drawing the strip.
    pub fn hear(&mut self, ctx: &Context, services: &Arc<Services>) {
        let helpers = self.helpers.get_or_insert_with(|| Helpers {
            librarian: Librarian::start(ctx, &services.paths, services.captures()),
            thumbs: Thumbs::start(ctx, services),
        });
        helpers.thumbs.begin(ctx);
        let edits = services.edit_round();
        if std::mem::replace(&mut self.edit_round, edits) != edits {
            helpers.thumbs.forget_all();
            self.reload();
        }
        let focused = ctx.input(|i| i.viewport().focused) == Some(true);
        if focused && !self.had_focus {
            if let Some(helpers) = &mut self.helpers {
                helpers.thumbs.look_again();
            }
        }
        self.had_focus = focused;
        self.hear_reading(ctx, services);
        while let Some(news) = self.helpers.as_ref().and_then(|h| h.librarian.news()) {
            self.take(news);
        }
        self.hear_work();
    }

    fn hear_work(&mut self) {
        let recycled = self.recycling.iter_mut().map(Work::take);
        let results: Vec<_> = [self.work.take(), self.finding.take()]
            .into_iter()
            .chain(recycled)
            .flatten()
            .collect();
        self.recycling.retain(Work::is_running);
        for result in results {
            match result {
                Ok(Done::Said(text)) => self.notice.set(text),
                Ok(Done::Found(id, path)) => self.ask(Order::Found(id, path)),
                Ok(Done::Recycled) => {
                    self.reload();
                    self.notice.set("The capture is in the recycle bin.");
                }
                Ok(Done::Bulk { removed, kept }) => {
                    self.reload();
                    self.ask(Order::Results);
                    let done = format!("{removed} removed from the history.");
                    if kept == 0 {
                        self.notice.set(done);
                    } else {
                        self.trouble = Some(format!(
                            "{done} {kept} could not go to the recycle bin. They are still there."
                        ));
                    }
                }
                Ok(Done::NoBin(entry, why)) => {
                    self.deleting = Some(Deleting::for_good(*entry, why));
                }
                Ok(Done::Renamed) => self.after_renaming(),
                Ok(Done::Nothing) => {}
                Err(problem) => self.trouble = Some(problem.message),
            }
        }
    }

    fn take(&mut self, news: News) {
        match news {
            News::Sections { round, sections } => {
                if round == self.round {
                    self.sections = Some(sections);
                }
            }
            News::Part { round, .. } if round != self.round => {}
            News::Part { index, part, .. } => {
                if std::mem::take(&mut self.new_search) {
                    self.parts.clear();
                } else if let Some(before) = self.total {
                    // New captures come in at the start of the strip.
                    self.strip.added += part.total.saturating_sub(before);
                }
                self.unusable = None;
                self.total = Some(part.total);
                // New captures push the chosen one to another place.
                if let Some((_, id)) = self.selected {
                    if let Some(at) = part.entries.iter().position(|e| e.id == id) {
                        let place = index as usize * PART as usize + at;
                        self.selected = Some((place, id));
                    }
                }
                if let Some((_, id)) = self.reading.anchor {
                    if let Some(at) = part.entries.iter().position(|e| e.id == id) {
                        self.reading.anchor = Some((index as usize * PART as usize + at, id));
                    }
                }
                self.parts.insert(index, part.entries);
            }
            News::Older(time_ms, old) => self.hear_older(time_ms, old),
            News::Facets(facets) => self.reading.facets = facets,
            News::Located(file, place) => self.strip.located(&file, place),
            News::Changed => {
                self.strip.changed();
                self.reload();
            }
            News::Unusable(problem) => self.unusable = Some(problem),
            News::Fresh(backup) => {
                self.unusable = None;
                self.backup = Some(backup);
                self.parts.clear();
                self.reload();
            }
            News::Failed(problem) => self.trouble = Some(problem.to_string()),
        }
    }

    /// Runs an action on the chosen capture.
    fn act(&mut self, ctx: &Context, services: &Arc<Services>, act: Act) -> Option<Wish> {
        let entry = self.selected_entry()?.clone();
        self.act_on(ctx, services, entry, act)
    }

    fn act_on(
        &mut self,
        ctx: &Context,
        services: &Arc<Services>,
        entry: Entry,
        act: Act,
    ) -> Option<Wish> {
        // A sound or video has no picture to copy.
        let act = match act {
            Act::Copy if entry.kind != Kind::Image => Act::CopyFile,
            other => other,
        };
        match act {
            Act::Text => {
                self.toggle_text();
                return None;
            }
            Act::UndoName => {
                self.undo_name(ctx, services, &entry);
                return None;
            }
            // The file is from outside and stays where it is.
            Act::Delete if entry.kind == Kind::Document && self.reading.marked.len() < 2 => {
                self.ask(Order::Delete(entry.id, CaptureFile::Keep));
                self.selected = None;
                self.notice
                    .set("Removed from the history. The file is still there.");
                return None;
            }
            _ => {}
        }
        // The editor shows everything but an animation. Play is the usual program.
        if (act == Act::Play && entry.kind != Kind::Image)
            || (act == Act::Edit && entry.kind == Kind::Animation)
        {
            self.open_outside(ctx, services, &entry.path);
            return None;
        }
        let services = services.clone();
        let path = entry.path.clone();
        self.trouble = None;
        match act {
            Act::Edit | Act::Play => return Some(Wish::Open(View::Edit(path))),
            Act::CopyFile => self.work.start(ctx, move |_| {
                copy_file(&services, &path)?;
                Ok(Done::Said(
                    "The file is copied. Paste it in a folder or a message.",
                ))
            }),
            Act::Share => return Some(Wish::Open(View::Share(path))),
            Act::Copy => self.work.start(ctx, move |job| {
                // The editor may have saved a moment ago.
                services.saver.flush();
                let picture = Finished::load(&services, &path)?;
                if job.cancelled() {
                    // The user copied another one in the meantime, and that one must stay.
                    return Ok(Done::Nothing);
                }
                copy_image(&services, &picture)?;
                Ok(Done::Said("Copied. You can paste it now."))
            }),
            Act::CopyLink => self.work.start(ctx, move |_| {
                copy_text(&services, entry.link.as_deref().unwrap_or_default())?;
                Ok(Done::Said("The link is copied. You can paste it now."))
            }),
            Act::ShowInFolder => self.work.start(ctx, move |_| {
                let shown = services.desktop.show_in_folder(&path);
                shown.map_err(|e| Problem::new(format!("{e}."), format!("{e:#}")))?;
                Ok(Done::Nothing)
            }),
            Act::Find if self.finding.is_running() => {}
            Act::Find => self.finding.start(ctx, move |_| {
                let extensions = &["png", "jpg", "jpeg", "webp", "gif", "mp4", "m4a"];
                let chosen = services
                    .desktop
                    .choose_file("Where is this capture now?", ("Captures", extensions));
                Ok(chosen.map_or(Done::Nothing, |path| Done::Found(entry.id, path)))
            }),
            Act::Pin => self.ask(Order::Pin(entry.id, !entry.pinned)),
            Act::Delete if self.reading.marked.len() > 1 => self.delete_chosen(),
            Act::Delete => self.deleting = Some(Deleting::new(entry)),
            Act::Text | Act::UndoName => {}
        }
        None
    }

    pub fn open_outside(&mut self, ctx: &Context, services: &Arc<Services>, path: &Path) {
        let (services, path) = (services.clone(), path.to_path_buf());
        self.trouble = None;
        self.work.start(ctx, move |_| {
            let opened = services.desktop.open_file(&path);
            opened.map_err(|e| Problem::new(format!("{e}."), format!("{e:#}")))?;
            Ok(Done::Nothing)
        });
    }

    fn shortcuts(&mut self, ctx: &Context) -> Option<Act> {
        if self.deleting.is_some() || self.bulk.is_some() || !self.grid.has_focus {
            return None;
        }
        let copy = ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Copy)));
        let pressed = |key| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, key));
        match () {
            _ if copy => Some(Act::Copy),
            _ if pressed(Key::Enter) => Some(Act::Edit),
            _ if pressed(Key::Delete) => Some(Act::Delete),
            _ => None,
        }
    }

    fn is_missing(&self, id: i64) -> bool {
        let known = self.helpers.as_ref().and_then(|h| h.thumbs.known(id));
        matches!(known, Some(thumbs::Thumb::Missing))
    }

    fn is_edited(&self, id: i64) -> bool {
        let known = self.helpers.as_ref().and_then(|h| h.thumbs.known(id));
        matches!(known, Some(thumbs::Thumb::Edited(_)))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Edit,
    /// Opens in the player of the system.
    Play,
    Copy,
    CopyFile,
    Share,
    CopyLink,
    ShowInFolder,
    Find,
    Pin,
    Delete,
    /// Shows or hides "Text and tags".
    Text,
    UndoName,
}

impl HistoryPage {
    /// Call it after drawing the list or the strip.
    pub fn end(&mut self) {
        if let Some(helpers) = &mut self.helpers {
            helpers.thumbs.end();
        }
    }
}

impl Page for HistoryPage {
    fn title(&self) -> String {
        "History - Spyglass Capture".into()
    }
    fn size(&self) -> Vec2 {
        SIZE
    }
    fn shows(&self, view: &View) -> bool {
        *view == View::History
    }

    fn show(&mut self, ui: &mut Ui, services: &Arc<Services>) -> Vec<Wish> {
        let ctx = ui.ctx().clone();
        let p = theme::current(&ctx);
        self.hear(&ctx, services);
        let mut act = self.shortcuts(&ctx);
        let frame = |fill| {
            let margin = egui::Margin::symmetric(12, 8);
            egui::Frame::new().fill(color(fill)).inner_margin(margin)
        };
        Panel::top("history filters")
            .frame(frame(p.window))
            .show(ui, |ui| self.filters(ui));
        // In a narrow window "Text and tags" takes the place of the list.
        if self.text_side(ui, services) {
            // Its keys, such as Delete, are not for a list that nobody sees.
            self.grid.has_focus = false;
            self.end();
            self.ask_delete(&ctx, services);
            self.ask_bulk(&ctx, services);
            let wish = act.and_then(|act| self.act(&ctx, services, act));
            return wish.into_iter().collect();
        }
        // Filled in after the captures, so that Tab goes from the search to them and then to the
        // actions.
        let mut below = None;
        Panel::bottom("history details")
            .frame(frame(p.window))
            .show(ui, |ui| {
                let size = vec2(ui.available_width(), self.details_height);
                let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                below = Some(ui.new_child(egui::UiBuilder::new().max_rect(rect)));
            });
        CentralPanel::default().frame(frame(p.base)).show(ui, |ui| {
            self.messages(ui);
            match self.total {
                None if self.unusable.is_none() => {
                    controls::muted(ui, "Opening the history...");
                    self.need(0..1, services);
                }
                None => {}
                Some(0) => {
                    self.empty(ui);
                    self.need(0..1, services);
                }
                Some(total) => act = self.show_grid(ui, services, total as usize).or(act),
            }
        });
        if let Some(mut below) = below {
            if self.reading.marked.len() > 1 {
                self.several(&mut below, services);
            } else {
                act = self.details(&mut below, services).or(act);
            }
            let height = below.min_rect().height();
            if (height - self.details_height).abs() > 0.5 {
                self.details_height = height;
                ctx.request_repaint();
            }
        }
        self.end();
        self.ask_delete(&ctx, services);
        self.ask_bulk(&ctx, services);
        let wish = act.and_then(|act| self.act(&ctx, services, act));
        wish.into_iter().collect()
    }

    /// What was asked for is still done, such as a copy or the deletion of a file.
    fn may_close(&mut self, ctx: &Context, _services: &Arc<Services>) -> Leave {
        self.flush_text();
        self.hear_work();
        let librarian = self.helpers.as_ref().map(|h| &h.librarian);
        let changing = librarian.is_some_and(Librarian::is_changing);
        // After the question above, so no failure is missed.
        while let Some(news) = self.helpers.as_ref().and_then(|h| h.librarian.news()) {
            self.leaving |= matches!(news, News::Failed(_));
            self.take(news);
        }
        if changing || self.work.is_running() || !self.recycling.is_empty() {
            self.leaving = true;
            ctx.request_repaint_after_secs(0.03);
            return Leave::Wait;
        }
        // It failed, or it needs another answer. The user must see that first.
        let news = self.trouble.is_some() || self.deleting.is_some();
        match std::mem::take(&mut self.leaving) && news {
            true => Leave::No,
            false => Leave::Yes,
        }
    }

    fn stays(&mut self) {
        self.leaving = false;
    }
}

pub fn copy_image(services: &Services, picture: &Finished) -> Result<(), Problem> {
    let copied = services.clipboard.set_image(&picture.image);
    copied.map_err(|e| {
        let text = "The clipboard is in use by another program. Try again.";
        Problem::new(text, format!("{e:#}"))
    })
}

pub fn copy_file(services: &Services, file: &Path) -> Result<(), Problem> {
    let copied = services.clipboard.set_file(file);
    copied.map_err(|e| {
        let text = "The file could not be copied. Try again.";
        Problem::new(text, format!("{e:#}"))
    })
}

pub fn copy_text(services: &Services, text: &str) -> Result<(), Problem> {
    let copied = services.clipboard.set_text(text);
    copied.map_err(|e| {
        let text = "The clipboard is in use by another program. Try again.";
        Problem::new(text, format!("{e:#}"))
    })
}

/// Remembers the link of a shared capture. A capture that is not in the history is no problem.
/// One that was just taken can still wait in the inbox.
pub fn note_link(services: &Services, file: &Path, shared: &Shared) -> Result<(), HistoryError> {
    let history = History::open(&services.paths.history_file())?;
    history.take_in(&Inbox::new(services.paths.inbox()))?;
    history.take_in_results(&crate::ai::results(services))?;
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    let query = Query {
        text: name.into_owned(),
        ..Query::default()
    };
    let found = history.page(&query, 0, 200)?;
    for entry in found.entries.iter().filter(|e| e.path == file) {
        let (link, delete) = (shared.link.as_deref(), shared.delete_link.as_deref());
        history.set_shared(entry.id, link, delete)?;
    }
    services.edits_changed();
    Ok(())
}

/// The capture of a file. One that was just made can still wait in the inbox.
pub fn entry_of(services: &Services, file: &Path) -> Result<Option<Entry>, HistoryError> {
    let history = History::open(&services.paths.history_file())?;
    history.take_in(&Inbox::new(services.paths.inbox()))?;
    history.take_in_results(&crate::ai::results(services))?;
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    let query = Query {
        text: name.into_owned(),
        ..Query::default()
    };
    let found = history.page(&query, 0, 200)?;
    Ok(found.entries.into_iter().find(|e| e.path == file))
}
