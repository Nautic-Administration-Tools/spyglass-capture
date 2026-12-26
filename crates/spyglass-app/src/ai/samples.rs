//! Made-up results, jobs and documents for tests and pictures.
use crate::{
    page::{Page, Wish},
    services::Services,
    testing::{planner, views, Stage, World, NOW},
};
use eframe::egui::{vec2, CentralPanel, ScrollArea, Ui, Vec2};
use spyglass_core::{
    ai::{output::markdown, Page as Read, PageSource, Queue, Reading, ResultStore, Want, Work},
    history::{History, Kind, NewEntry},
};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

pub const TEXT: &str = "# Harbour notice\n\nBerth 4 is closed on **Friday**.\n\n\
                        - Move by 08:00\n- Ask the desk\n\n| Berth | Free |\n| --- | --- |\n| 5 | yes |";

pub fn store(world: &World) -> ResultStore {
    ResultStore::new(world.services.paths.ai())
}

pub fn queue(world: &World) -> Queue {
    Queue::new(world.services.paths.ai())
}

/// A picture in the history, without anything read.
pub fn capture(world: &World, name: &str) -> PathBuf {
    let file = world.capture(name, &planner(0));
    world.leave(&file, 1, name);
    file
}

/// A PDF from outside.
pub fn document(world: &World, name: &str) -> PathBuf {
    let folder = world.folder.path().join("inbox");
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join(name);
    std::fs::write(&file, b"%PDF-1.4 made up").unwrap();
    let history = History::open(&world.services.paths.history_file()).unwrap();
    let entry = NewEntry {
        path: file.clone(),
        time_ms: NOW - 1_800_000,
        kind: Kind::Document,
        width: 0,
        height: 0,
        app: String::new(),
        window_title: String::new(),
    };
    history.add(&entry).unwrap();
    file
}

/// What a machine found in this file.
pub fn read(world: &World, file: &Path, change: impl FnOnce(&mut Reading)) -> String {
    let store = store(world);
    let id = store.add(file).unwrap().id;
    store
        .change(&id, |r| {
            r.found.title = "Harbour notice".into();
            r.found.category = "Letter".into();
            r.found.application = "Planner".into();
            r.found.description = "A notice that berth 4 closes on Friday.".into();
            r.found.tags = vec!["harbour".into(), "berth".into()];
            r.found.pages = vec![Read {
                number: 1,
                source: PageSource::Quick,
                blocks: markdown::read(TEXT),
                check: None,
            }];
            change(r);
        })
        .unwrap();
    id
}

pub fn job(file: &Path, want: Want) -> Work {
    Work {
        file: file.into(),
        want: vec![want],
        ..Default::default()
    }
}

type Show = Box<dyn FnMut(&mut Ui, &Arc<Services>) + Send>;

/// One part of a window, as a window of its own.
pub struct Alone(pub Show, pub Vec2);

impl Page for Alone {
    fn title(&self) -> String {
        "Test".into()
    }
    fn size(&self) -> Vec2 {
        self.1
    }
    fn shows(&self, _: &spyglass_ui_model::studio::View) -> bool {
        false
    }
    fn show(&mut self, ui: &mut Ui, services: &Arc<Services>) -> Vec<Wish> {
        let (show, services) = (&mut self.0, services.clone());
        CentralPanel::default().show(ui, |ui| {
            ScrollArea::vertical()
                .auto_shrink(false)
                .show(ui, |ui| show(ui, &services));
        });
        Vec::new()
    }
}

pub fn alone(
    size: (f32, f32),
    show: impl FnMut(&mut Ui, &Arc<Services>) + Send + 'static,
) -> Alone {
    Alone(Box::new(show), vec2(size.0, size.1))
}

/// A picture of one state in light, dark, small and tiny.
pub fn pictures<P: Page + 'static>(
    world: &World,
    name: &str,
    page: impl Fn() -> P,
    ready: impl Fn(&mut Stage),
) {
    if !crate::testing::wants_shots() {
        return;
    }
    for (view, tag) in views() {
        let mut stage = world.open_as(page(), view);
        ready(&mut stage);
        stage.settle();
        stage.shot(&format!("{name}-{tag}"));
    }
}

/// The worker is alive when it said so just now.
pub fn now() -> i64 {
    let since = std::time::UNIX_EPOCH.elapsed().unwrap_or_default();
    since.as_millis() as i64
}
