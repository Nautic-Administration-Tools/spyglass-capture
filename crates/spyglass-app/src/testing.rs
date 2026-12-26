//! Windows without a screen, on temporary folders and with stand-ins for the system. All content
//! is fictional.
use crate::{
    ai::system::fake::FakeAi,
    demo::raster::Raster,
    desktop::{Desktop, Filter},
    page::{Page, Wish},
    services::Services,
    theme,
};
use anyhow::Result;
use eframe::egui::{self, vec2, Key, Modifiers, Theme, Ui, Vec2};
use egui_kittest::{
    kittest::{NodeT, Queryable},
    Harness, TestRenderer,
};
use spyglass_core::{
    document::{Annotation, Color, Cover, Document, Shape, Style},
    history::{Kind, NewEntry},
    inbox::Inbox,
    paths::{Paths, Places},
    settings::Settings,
    Bitmap, Point, Rect,
};
use spyglass_platform::Clipboard;
use spyglass_platform::RecycleError;
use spyglass_render::Format;
use spyglass_ui_model::studio::{Question, Status};
use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    rc::Rc,
    sync::{Arc, Mutex},
    time::Duration,
};

#[path = "../../spyglass-share/tests/common/mod.rs"]
pub mod net;

/// Answers the file dialogs and remembers what was asked.
#[derive(Default)]
pub struct FakeDesktop {
    pub folder: Mutex<Option<PathBuf>>,
    pub file: Mutex<Option<PathBuf>>,
    pub new_file: Mutex<Option<PathBuf>>,
    pub shown: Mutex<Vec<PathBuf>>,
    pub opened: Mutex<Vec<PathBuf>>,
    pub recycled: Mutex<Vec<PathBuf>>,
    /// Why the recycle bin takes nothing.
    pub no_bin: Mutex<Option<String>>,
}

impl Desktop for FakeDesktop {
    fn choose_folder(&self, _: &str, _: Option<&Path>) -> Option<PathBuf> {
        self.folder.lock().unwrap().clone()
    }
    fn choose_file(&self, _: &str, _: Filter) -> Option<PathBuf> {
        self.file.lock().unwrap().clone()
    }
    fn choose_new_file(&self, _: &str, _: &Path, _: &[Filter]) -> Result<Option<PathBuf>> {
        Ok(self.new_file.lock().unwrap().clone())
    }
    fn show_in_folder(&self, file: &Path) -> Result<()> {
        self.shown.lock().unwrap().push(file.into());
        Ok(())
    }
    fn open_file(&self, file: &Path) -> Result<()> {
        self.opened.lock().unwrap().push(file.into());
        Ok(())
    }
    fn recycle(&self, file: &Path) -> Result<(), RecycleError> {
        if let Some(why) = self.no_bin.lock().unwrap().clone() {
            return Err(RecycleError::NotPossible(why));
        }
        std::fs::remove_file(file).map_err(|e| RecycleError::Failed(e.into()))?;
        self.recycled.lock().unwrap().push(file.into());
        Ok(())
    }
}

#[derive(Default)]
pub struct FakeClipboard {
    pub image: Mutex<Option<Bitmap>>,
    pub text: Mutex<Option<String>>,
}

impl Clipboard for FakeClipboard {
    fn set_image(&self, image: &Bitmap) -> Result<()> {
        *self.image.lock().unwrap() = Some(image.clone());
        Ok(())
    }
    fn set_text(&self, text: &str) -> Result<()> {
        *self.text.lock().unwrap() = Some(text.into());
        Ok(())
    }
    fn set_file(&self, file: &Path) -> Result<()> {
        *self.text.lock().unwrap() = Some(file.display().to_string());
        Ok(())
    }
    fn image(&self) -> Result<Option<Bitmap>> {
        Ok(self.image.lock().unwrap().clone())
    }
}

/// 24 December 2026, 10:14 UTC.
pub const NOW: i64 = 1_798_107_240_000;

pub struct World {
    pub folder: tempfile::TempDir,
    pub services: Arc<Services>,
    pub desktop: Arc<FakeDesktop>,
    pub clipboard: Arc<FakeClipboard>,
    pub keys: Arc<net::Store>,
    pub asked: Arc<Mutex<Vec<Question>>>,
    pub sounds: Arc<crate::demo::sounds::FakeSounds>,
    pub ai: Arc<FakeAi>,
}

pub fn paths(folder: &Path) -> Paths {
    let places = Places {
        forced_data: Some(folder.join("data")),
        pictures: Some(folder.join("Pictures")),
        ..Places::default()
    };
    Paths::choose(&places).unwrap()
}

impl World {
    pub fn new() -> Self {
        Self::with(Status::default(), |_| {})
    }

    /// Nobody answers the studio.
    pub fn without_resident() -> Self {
        let mut world = Self::new();
        let services = Arc::get_mut(&mut world.services).expect("not shared yet");
        services.resident = Arc::new(|_| anyhow::bail!("nobody is there"));
        world
    }

    /// `prepare` fills the folder before the services read it.
    pub fn with(status: Status, prepare: impl FnOnce(&Paths)) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let paths = paths(folder.path());
        prepare(&paths);
        if !paths.settings_file().exists() {
            let settings = Settings {
                capture_folder: Some(folder.path().join("captures")),
                ..Settings::default()
            };
            settings.save(&paths.settings_file()).unwrap();
        }
        let desktop = Arc::new(FakeDesktop::default());
        let clipboard = Arc::new(FakeClipboard::default());
        let keys = Arc::new(net::Store::default());
        let asked: Arc<Mutex<Vec<Question>>> = Arc::default();
        let questions = asked.clone();
        let resident = Arc::new(move |question: &Question| {
            questions.lock().unwrap().push(question.clone());
            Ok(status.clone())
        });
        let mut services = Services::new(
            paths,
            clipboard.clone(),
            keys.clone(),
            desktop.clone(),
            resident,
        );
        services.local_minutes = |_| 0;
        let sounds = Arc::new(crate::demo::sounds::FakeSounds::default());
        services.sounds = sounds.clone();
        services.now_ms = || NOW;
        let ai = Arc::new(FakeAi::default());
        services.ai = ai.clone();
        services.http = net::quick();
        services.load_tools(false);
        Self {
            folder,
            services: Arc::new(services),
            desktop,
            clipboard,
            keys,
            asked,
            sounds,
            ai,
        }
    }

    pub fn capture(&self, name: &str, picture: &Bitmap) -> PathBuf {
        let folder = self.folder.path().join("captures");
        let bytes = spyglass_render::encode(picture, Format::PngFast).unwrap();
        let library = &self.services.library;
        library
            .save_original(&folder, name, "png", &bytes)
            .unwrap()
            .path
    }

    /// As the resident does it.
    pub fn leave(&self, path: &Path, hours_ago: i64, title: &str) {
        let entry = NewEntry {
            path: path.into(),
            time_ms: NOW - hours_ago * 3_600_000,
            kind: Kind::Image,
            width: 1280,
            height: 720,
            app: "Planner".into(),
            window_title: title.into(),
        };
        Inbox::new(self.services.paths.inbox())
            .leave(&entry)
            .unwrap();
    }

    pub fn shown(&self) -> Vec<PathBuf> {
        self.desktop.shown.lock().unwrap().clone()
    }

    pub fn open(&self, page: impl Page + 'static) -> Stage {
        self.open_as(page, View::default())
    }

    pub fn open_as(&self, page: impl Page + 'static, view: View) -> Stage {
        Stage::new(self.services.clone(), Box::new(page), view)
    }
}

#[derive(Clone, Copy)]
pub struct View {
    pub size: Option<Vec2>,
    pub scale: f32,
    pub theme: Theme,
}

impl Default for View {
    fn default() -> Self {
        Self {
            size: None,
            scale: 1.0,
            theme: Theme::Light,
        }
    }
}

/// So that a test can take a window as the studio makes it.
impl Page for Box<dyn Page> {
    fn title(&self) -> String {
        (**self).title()
    }
    fn size(&self) -> Vec2 {
        (**self).size()
    }
    fn shows(&self, view: &spyglass_ui_model::studio::View) -> bool {
        (**self).shows(view)
    }
    fn show(&mut self, ui: &mut Ui, services: &Arc<Services>) -> Vec<Wish> {
        (**self).show(ui, services)
    }
    fn take(&mut self, view: &spyglass_ui_model::studio::View) -> bool {
        (**self).take(view)
    }
    fn unseen(&mut self) {
        (**self).unseen();
    }
    fn show_keys(&mut self) {
        (**self).show_keys();
    }
    fn stays(&mut self) {
        (**self).stays();
    }
    fn may_close(&mut self, ctx: &egui::Context, services: &Arc<Services>) -> crate::page::Leave {
        (**self).may_close(ctx, services)
    }
}

pub struct State {
    pub page: Box<dyn Page>,
    pub wishes: Vec<Wish>,
}

struct Keep(Rc<RefCell<Raster>>);

impl TestRenderer for Keep {
    fn handle_delta(&mut self, delta: &mut egui::TexturesDelta) {
        let mut raster = self.0.borrow_mut();
        raster.update(delta);
        raster.free(delta);
        delta.clear();
    }
}

/// One window.
pub struct Stage {
    pub h: Harness<'static, State>,
    raster: Rc<RefCell<Raster>>,
    size: Vec2,
    scale: f32,
}

impl Stage {
    fn new(services: Arc<Services>, page: Box<dyn Page>, view: View) -> Self {
        let raster = Rc::new(RefCell::new(Raster::default()));
        let size = view.size.unwrap_or(page.size());
        let state = State {
            page,
            wishes: Vec::new(),
        };
        let shared = services.clone();
        let h = Harness::builder()
            .with_size(size)
            .with_pixels_per_point(view.scale)
            .with_theme(view.theme)
            .with_os(egui::os::OperatingSystem::Windows)
            .with_step_dt(0.05)
            .allow_missing_glyphs()
            .renderer(Keep(raster.clone()))
            .with_context_setup(theme::install)
            .build_ui_state(
                move |ui: &mut Ui, s: &mut State| {
                    // The harness keeps a margin that a real window does not have.
                    let all = ui.ctx().content_rect();
                    let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(all));
                    ui.set_clip_rect(all);
                    let new = s.page.show(&mut ui, &shared);
                    theme::controls::return_focus(ui.ctx());
                    s.wishes.extend(new);
                },
                state,
            );
        Self {
            h,
            raster,
            size,
            scale: view.scale,
        }
    }

    pub fn steps(&mut self, count: usize) {
        self.h.run_steps(count);
    }

    /// Draws until it is true. Background work needs real time.
    pub fn until(&mut self, what: &str, mut done: impl FnMut(&mut Self) -> bool) {
        for _ in 0..1500 {
            self.steps(1);
            if done(self) {
                self.steps(3);
                return;
            }
            std::thread::sleep(Duration::from_millis(4));
        }
        panic!("waited in vain for: {what}");
    }

    pub fn wait_for(&mut self, label: &str) {
        self.until(label, |s| s.has(label));
    }

    /// Any text that contains this.
    pub fn has(&self, label: &str) -> bool {
        self.h.query_all_by_label_contains(label).next().is_some()
    }

    /// The control with exactly this name. Scrolls to it, as people do.
    pub fn click(&mut self, label: &str) {
        self.until(label, |s| {
            s.h.query_all_by_label(label).any(|n| is_control(&n))
        });
        let window = egui::Rect::from_min_size(egui::Pos2::ZERO, self.size).shrink(50.0);
        let node = self.control(label);
        if !window.contains_rect(node.rect()) {
            node.scroll_to_me();
            self.steps(20);
        }
        let node = self.control(label);
        node.click();
        self.steps(4);
    }

    fn control<'a>(&'a self, label: &'a str) -> egui_kittest::Node<'a> {
        let mut all = self.h.query_all_by_label(label);
        all.find(is_control).expect("it was there")
    }

    /// Presses Tab until the round is complete. Gives the names in that order.
    pub fn walk(&mut self) -> Vec<String> {
        let mut names: Vec<String> = Vec::new();
        let mut first = None;
        for _ in 0..200 {
            self.key(Modifiers::NONE, Key::Tab);
            let all = self.h.root().children_recursive();
            let Some(node) = all.into_iter().find(|n| n.is_focused()) else {
                continue;
            };
            let (id, name) = (node.accesskit_node().id(), node.accesskit_node().label());
            let role = node.accesskit_node().role();
            let window = egui::Rect::from_min_size(egui::Pos2::ZERO, self.size);
            assert!(
                window.intersects(node.rect()),
                "{name:?} has the keyboard and is not in view"
            );
            if first == Some(id) {
                return names;
            }
            first.get_or_insert(id);
            let name = name.unwrap_or_default();
            assert!(
                !name.trim().is_empty(),
                "{role:?} after {names:?} has no name"
            );
            names.push(name);
        }
        panic!("Tab never comes back: {names:?}");
    }

    /// Some control explains itself with this.
    pub fn explains(&self, text: &str) -> bool {
        let all = self.h.root().children_recursive();
        all.into_iter().any(|node| {
            let node = node.accesskit_node();
            node.description().is_some_and(|d| d.contains(text))
        })
    }

    /// The names of everything that can be used now.
    pub fn usable(&self) -> Vec<String> {
        use egui::accesskit::{Action, Role};
        let all = self.h.root().children_recursive();
        let mut names = Vec::new();
        for node in all {
            let node = node.accesskit_node();
            let data = node.data();
            let is_one = !matches!(
                node.role(),
                Role::Label | Role::Heading | Role::GenericContainer | Role::ScrollView
            );
            if is_one && data.supports_action(Action::Focus) && !node.is_disabled() {
                names.push(node.label().unwrap_or_default());
            }
        }
        names
    }

    /// What a screen reader says by itself when this text appears.
    pub fn is_announced(&self, text: &str) -> bool {
        let mut all = self.h.query_all_by_label_contains(text);
        all.any(|n| n.accesskit_node().live() != egui::accesskit::Live::Off)
    }

    pub fn type_in(&mut self, label: &str, text: &str) {
        let field = self.control(label);
        field.focus();
        field.type_text(text);
        self.steps(3);
    }

    pub fn key(&mut self, modifiers: Modifiers, key: Key) {
        self.h.key_press_modifiers(modifiers, key);
        self.steps(4);
    }

    pub fn wishes(&mut self) -> Vec<Wish> {
        std::mem::take(&mut self.h.state_mut().wishes)
    }

    /// Lets background work finish that has no visible end.
    pub fn settle(&mut self) {
        for _ in 0..60 {
            self.steps(1);
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    pub fn picture(&self) -> Bitmap {
        let pixels = |v: f32| (v * self.scale).round() as u32;
        let mut canvas = Bitmap::new(pixels(self.size.x), pixels(self.size.y));
        let output = self.h.output();
        let shapes = output.shapes.clone();
        let primitives = self.h.ctx.tessellate(shapes, output.pixels_per_point);
        self.raster
            .borrow()
            .paint(&mut canvas, &primitives, output.pixels_per_point);
        canvas
    }

    /// Writes a picture for people to look at, when `SPYGLASS_SHOTS` names a folder.
    pub fn shot(&self, name: &str) {
        let Some(folder) = std::env::var_os("SPYGLASS_SHOTS") else {
            return;
        };
        let image = self.picture();
        let bytes = spyglass_render::encode(&image, Format::PngFast).unwrap();
        let path = PathBuf::from(folder).join(format!("{name}.png"));
        spyglass_core::files::write_atomic(&path, &bytes).unwrap();
    }
}

/// Not the text beside it with the same words.
fn is_control(node: &egui_kittest::Node<'_>) -> bool {
    use egui::accesskit::Role;
    !matches!(
        node.accesskit_node().role(),
        Role::Label | Role::Heading | Role::Dialog
    )
}

pub fn wants_shots() -> bool {
    std::env::var_os("SPYGLASS_SHOTS").is_some()
}

/// Normal light and dark, and 900 x 600 at 150% and at 200%.
pub fn views() -> [(View, &'static str); 4] {
    let view = |theme, scale, size| View { size, scale, theme };
    [
        (view(Theme::Light, 1.5, None), "light"),
        (view(Theme::Dark, 1.5, None), "dark"),
        (view(Theme::Light, 1.5, Some(vec2(600.0, 400.0))), "small"),
        (view(Theme::Light, 2.0, Some(vec2(450.0, 300.0))), "tiny"),
    ]
}

pub fn annotation(id: u64, shape: Shape, color: Color) -> Annotation {
    Annotation {
        id,
        shape,
        style: Style { color, width: 3.0 },
    }
}

/// Where `planner` shows something private.
pub const PRIVATE: Rect = Rect {
    x: 400,
    y: 160,
    width: 300,
    height: 40,
};

pub fn hidden() -> Document {
    let shape = Shape::Redact {
        area: PRIVATE,
        cover: Cover::Solid,
    };
    Document {
        annotations: vec![annotation(1, shape, [20, 30, 40, 255])],
        crop: None,
        next_id: 2,
    }
}

/// A made-up program window. `tone` makes pictures differ.
pub fn planner(tone: u8) -> Bitmap {
    let mut shapes = Vec::new();
    let mut add = |shape, color| shapes.push(annotation(shapes.len() as u64, shape, color));
    let filled = |x, y, width, height| Shape::Box {
        area: Rect::new(x, y, width, height),
        filled: true,
    };
    let say = |x: f32, y: f32, text: &str, size: f32| Shape::Text {
        at: Point { x, y },
        text: text.into(),
        size,
    };
    let navy = [22, 37, 61, 255];
    add(
        filled(0, 0, 800, 44),
        [22, 60 + tone / 2, 90 + tone / 2, 255],
    );
    add(say(16.0, 10.0, "Fictional Harbour", 18.0), [255; 4]);
    for row in 0..7 {
        let y = 70 + row * 48;
        let shade = if row % 2 == 0 { 255 } else { 236 };
        add(filled(20, y, 760, 44), [shade, shade, shade, 255]);
        let berth = format!("Berth {}", row + 3 + i32::from(tone) / 40);
        add(say(36.0, y as f32 + 10.0, &berth, 16.0), navy);
        let mail = format!("crew-{}@example.test", 104 + row);
        add(say(420.0, y as f32 + 10.0, &mail, 16.0), navy);
    }
    let mut back = Bitmap::new(800, 450);
    for pixel in back.pixels_mut().as_chunks_mut::<4>().0 {
        *pixel = [240, 244, 248, 255];
    }
    let document = Document {
        annotations: shapes,
        crop: None,
        next_id: 1000,
    };
    spyglass_render::render(&back, &document)
}
