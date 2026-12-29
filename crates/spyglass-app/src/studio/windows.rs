//! The open windows. Each one repaints by itself; only opening and closing goes through here.
use super::{home_page::HomePage, workspace::Workspace};
use crate::{
    about::AboutPage,
    ai::{rules::RulesPage, work::WorkPage},
    audio::AudioPage,
    history::HistoryPage,
    page::{Leave, Page, Wish},
    recovery::Unfinished,
    services::Services,
    settings::SettingsPage,
    share::SharePage,
    theme::controls::return_focus,
};
use eframe::egui::{
    vec2, Context, IconData, Key, Modifiers, Ui, ViewportBuilder, ViewportCommand, ViewportId,
    WindowLevel,
};
use spyglass_ui_model::{icons::app_icon_rgba, studio::View};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

struct Window {
    page: Box<dyn Page>,
    /// The user wants to close it.
    closing: bool,
    /// Heard while it was minimized. egui repeats that until the window is drawn again.
    heard: bool,
    gone: bool,
    /// Drawn once already. A window is only visible after that, and then it comes to the front.
    drawn: bool,
    raised: bool,
}

#[derive(Clone)]
struct Slot {
    id: ViewportId,
    window: Arc<Mutex<Window>>,
}

/// Shared with the callbacks of the windows.
struct Common {
    services: Arc<Services>,
    unfinished: Arc<Unfinished>,
    wishes: Mutex<Vec<Wish>>,
}

pub struct Windows {
    slots: Vec<Slot>,
    common: Arc<Common>,
    icon: Arc<IconData>,
    number: u64,
}

fn lock<T>(value: &Mutex<T>) -> MutexGuard<'_, T> {
    value.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Puts a window above those of other programs. Windows may refuse the keyboard to a program that
/// the user did not click in, but a moment on the top level always brings the window in sight.
fn raise(ctx: &Context, id: ViewportId) {
    for level in [WindowLevel::AlwaysOnTop, WindowLevel::Normal] {
        ctx.send_viewport_cmd_to(id, ViewportCommand::WindowLevel(level));
    }
    ctx.send_viewport_cmd_to(id, ViewportCommand::Focus);
}

pub fn page(view: View) -> Box<dyn Page> {
    match view {
        View::Home => Box::new(HomePage::default()),
        View::Editor => Box::new(Workspace::empty()),
        View::History => Box::new(HistoryPage::default()),
        View::Settings => Box::new(SettingsPage::default()),
        View::About => Box::new(AboutPage::default()),
        View::Audio => Box::new(AudioPage::default()),
        View::Work => Box::new(WorkPage::default()),
        View::Rules(folder) => Box::new(RulesPage::new(folder)),
        View::Edit(file) => Box::new(Workspace::edit(file)),
        View::Share(file) => Box::new(SharePage::of_file(file)),
    }
}

/// Every window says which version it is.
pub fn window_title(title: &str) -> String {
    format!("{title} {}", spyglass_core::release::label())
}

pub fn builder(page: &dyn Page, icon: Arc<IconData>) -> ViewportBuilder {
    let size = page.size();
    ViewportBuilder::default()
        .with_title(window_title(&page.title()))
        .with_inner_size(size)
        // 900 x 600 pixels at 200%.
        .with_min_inner_size(vec2(size.x.min(450.0), size.y.min(300.0)))
        .with_icon(icon)
}

pub fn icon() -> Arc<IconData> {
    Arc::new(IconData {
        rgba: app_icon_rgba(64),
        width: 64,
        height: 64,
    })
}

impl Windows {
    /// The first page takes the window that eframe opens itself.
    pub fn new(services: Arc<Services>, unfinished: Arc<Unfinished>, first: Box<dyn Page>) -> Self {
        let mut this = Self {
            slots: Vec::new(),
            common: Arc::new(Common {
                services,
                unfinished,
                wishes: Mutex::default(),
            }),
            icon: icon(),
            number: 0,
        };
        this.add(ViewportId::ROOT, first);
        this
    }

    fn add(&mut self, id: ViewportId, page: Box<dyn Page>) {
        self.slots.push(Slot {
            id,
            window: Arc::new(Mutex::new(Window {
                page,
                closing: false,
                heard: false,
                gone: false,
                drawn: false,
                raised: false,
            })),
        });
    }

    fn add_new(&mut self, page: Box<dyn Page>) {
        self.number += 1;
        self.add(
            ViewportId::from_hash_of(("studio window", self.number)),
            page,
        );
    }

    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }

    #[cfg(test)]
    pub fn count(&self) -> usize {
        self.slots.len()
    }
    #[cfg(test)]
    pub fn last(&self) -> ViewportId {
        self.slots.last().expect("a window").id
    }
    #[cfg(test)]
    pub fn wish(&self, wish: Wish) {
        lock(&self.common.wishes).push(wish);
    }

    pub fn has_first(&self) -> bool {
        self.slots.iter().any(|slot| slot.id == ViewportId::ROOT)
    }

    pub fn forget_gone(&mut self) {
        self.slots.retain(|slot| !lock(&slot.window).gone);
    }

    /// Brings the window for this view to the front, switches an editor to it, or opens it.
    pub fn open(&mut self, ctx: &Context, view: View) {
        if let View::Edit(file) = &view {
            self.common.unfinished.opened(file);
        }
        let live = |slot: &&Slot| !lock(&slot.window).gone;
        let known = self
            .slots
            .iter()
            .filter(live)
            .find(|slot| lock(&slot.window).page.shows(&view));
        // A window that already has it may still have to leave its library.
        let known = match known {
            Some(slot) => {
                lock(&slot.window).page.take(&view);
                Some(slot)
            }
            None => self
                .slots
                .iter()
                .filter(live)
                .find(|slot| lock(&slot.window).page.take(&view)),
        };
        let Some(slot) = known else {
            return self.add_new(page(view));
        };
        let mut window = lock(&slot.window);
        if std::mem::take(&mut window.closing) {
            window.page.stays();
        }
        drop(window);
        ctx.send_viewport_cmd_to(slot.id, ViewportCommand::Minimized(false));
        raise(ctx, slot.id);
        ctx.request_repaint_of(slot.id);
    }

    /// For a request that arrives while perhaps nothing is drawn.
    pub fn open_for_outside(&mut self, ctx: &Context, view: View) {
        let before = self.slots.len();
        self.open(ctx, view);
        let nothing_drawn =
            ctx.input(|i| i.raw.viewports.values().all(|v| v.visible() == Some(false)));
        if self.slots.len() > before && nothing_drawn {
            // A new window can only come from a first window that is drawn.
            ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Minimized(false));
        }
    }

    /// Tells the pages that nobody sees them now.
    pub fn quiet_unseen(&self, ctx: &Context) {
        for slot in &self.slots {
            let hidden = ctx.input(|i| {
                let info = i.raw.viewports.get(&slot.id);
                info.is_some_and(|v| v.visible() == Some(false))
            });
            if hidden {
                lock(&slot.window).page.unseen();
            }
        }
    }

    /// Opens the settings at the keys.
    fn open_keys(&mut self, ctx: &Context) {
        self.open(ctx, View::Settings);
        for slot in &self.slots {
            let mut window = lock(&slot.window);
            if window.page.shows(&View::Settings) {
                window.page.show_keys();
            }
        }
    }

    /// Closes minimized windows. They draw nothing, so they do not hear it themselves.
    pub fn close_unseen(&self, ctx: &Context) {
        for slot in self.slots.iter().filter(|s| s.id != ViewportId::ROOT) {
            let unseen = ctx.input(|i| {
                let info = i.raw.viewports.get(&slot.id);
                info.filter(|v| v.visible() == Some(false))
                    .map(|v| v.close_requested())
            });
            let Some(asked) = unseen else { continue };
            let mut window = lock(&slot.window);
            let heard = std::mem::replace(&mut window.heard, asked);
            window.closing |= asked && !heard;
            window.close_step(ctx, slot.id, &self.common);
        }
    }

    /// Runs also while the first window is minimized or hidden, when nothing is drawn.
    pub fn close_first(&mut self, ctx: &Context, asked: bool) {
        let Some(slot) = self.slots.iter().find(|slot| slot.id == ViewportId::ROOT) else {
            return;
        };
        let mut window = lock(&slot.window);
        window.closing |= asked;
        window.close_step(ctx, slot.id, &self.common);
    }

    /// Draws the first window here, and tells egui which others exist.
    pub fn show(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        if let Some(first) = self.slots.iter().find(|slot| slot.id == ViewportId::ROOT) {
            lock(&first.window).show(ui, &self.common);
        }
        let wishes = std::mem::take(&mut *lock(&self.common.wishes));
        for wish in wishes {
            match wish {
                Wish::Open(view) => self.open(&ctx, view),
                Wish::Share(picture) => self.add_new(Box::new(SharePage::of_picture(picture))),
                Wish::Made { file, welcome } => {
                    self.add_new(Box::new(Workspace::made_with(file, welcome)));
                }
                Wish::Opened(file) => self.common.unfinished.opened(&file),
                Wish::Keys => self.open_keys(&ctx),
                Wish::Quit => {
                    for slot in &self.slots {
                        lock(&slot.window).closing = true;
                        ctx.request_repaint_of(slot.id);
                    }
                }
                // The window dealt with it itself.
                Wish::Close | Wish::Host(_) | Wish::PastePicture => {}
            }
        }
        self.forget_gone();
        for slot in self.slots.iter().filter(|s| s.id != ViewportId::ROOT) {
            let (id, window, common) = (slot.id, slot.window.clone(), self.common.clone());
            let builder = builder(&*lock(&window).page, self.icon.clone());
            ctx.show_viewport_deferred(slot.id, builder, move |ui, _| {
                let ctx = ui.ctx().clone();
                let mut window = lock(&window);
                let heard = std::mem::take(&mut window.heard);
                window.closing |= ctx.input(|i| i.viewport().close_requested()) && !heard;
                window.show(ui, &common);
                window.close_step(&ctx, id, &common);
            });
        }
    }
}

impl Window {
    fn show(&mut self, ui: &mut Ui, common: &Common) {
        if self.gone {
            return;
        }
        if !self.drawn {
            self.drawn = true;
            ui.ctx().request_repaint();
        } else if !self.raised {
            self.raised = true;
            raise(ui.ctx(), ui.ctx().viewport_id());
        }
        let mut wishes = common.unfinished.show(ui, &common.services);
        wishes.extend(self.page.show(ui, &common.services));
        let ctx = ui.ctx();
        return_focus(ctx);
        // The same in every window. Escape only ends what is in front.
        let leave = ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::W));
        if leave && ctx.memory(|m| m.top_modal_layer().is_none()) {
            self.closing = true;
        }
        self.closing |= wishes.iter().any(|wish| matches!(wish, Wish::Close));
        wishes.retain(|wish| !matches!(wish, Wish::Close));
        if !wishes.is_empty() {
            lock(&common.wishes).extend(wishes);
            ui.ctx().request_repaint_of(ViewportId::ROOT);
        }
    }

    fn close_step(&mut self, ctx: &Context, id: ViewportId, common: &Common) {
        if !self.closing || self.gone {
            return;
        }
        match self.page.may_close(ctx, &common.services) {
            Leave::Yes => {
                self.gone = true;
                ctx.request_repaint_of(ViewportId::ROOT);
            }
            Leave::Wait => {}
            Leave::No => {
                self.closing = false;
                // The user must see why it stays.
                ctx.send_viewport_cmd_to(id, ViewportCommand::Minimized(false));
            }
        }
    }
}
