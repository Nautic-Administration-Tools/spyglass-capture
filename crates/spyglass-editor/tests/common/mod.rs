//! An editor without a window, with a fictional picture.
#![allow(dead_code)]
mod raster;

use egui::{
    pos2, Event, FontData, FontDefinitions, FontFamily, Modifiers, PointerButton, Pos2, Theme, Vec2,
};
use egui_kittest::{kittest::Queryable, Harness, TestRenderer};
use raster::Raster;
use spyglass_core::{
    document::{Annotation, Color, Document, Shape, Style},
    Bitmap, Point, Rect,
};
use spyglass_editor::{Editor, EditorAction};
use spyglass_ui_model::palette::{palette, Rgb};
use std::{cell::RefCell, rc::Rc, sync::Arc, time::Duration};

pub struct State {
    pub editor: Editor,
    pub actions: Vec<EditorAction>,
}

pub struct Stage {
    pub h: Harness<'static, State>,
    raster: Rc<RefCell<Raster>>,
    size: Vec2,
    scale: f32,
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

pub struct Setup {
    pub size: Vec2,
    pub scale: f32,
    pub theme: Theme,
    pub document: Document,
    pub picture: Bitmap,
}

impl Default for Setup {
    fn default() -> Self {
        Self {
            size: Vec2::new(1000.0, 680.0),
            scale: 1.0,
            theme: Theme::Light,
            document: Document::default(),
            picture: planner(),
        }
    }
}

impl Setup {
    pub fn open(self) -> Stage {
        let mut stage = self.unopened();
        stage.settle();
        stage
    }

    pub fn unopened(self) -> Stage {
        let picture = Arc::new(self.picture);
        let raster = Rc::new(RefCell::new(Raster::default()));
        let state = State {
            editor: Editor::open(picture, "Berth planner.png", self.document),
            actions: Vec::new(),
        };
        let h = Harness::builder()
            .with_size(self.size)
            .with_pixels_per_point(self.scale)
            .with_theme(self.theme)
            .with_os(egui::os::OperatingSystem::Windows)
            .with_step_dt(0.03)
            .allow_missing_glyphs()
            .renderer(Keep(raster.clone()))
            .with_context_setup(style)
            .build_ui_state(
                |ui, s: &mut State| {
                    let new = s.editor.ui(ui);
                    s.actions.extend(new);
                },
                state,
            );
        Stage {
            h,
            raster,
            size: self.size,
            scale: self.scale,
        }
    }
}

impl Stage {
    pub fn editor(&self) -> &Editor {
        &self.h.state().editor
    }
    pub fn document(&self) -> &Document {
        self.editor().document()
    }
    pub fn count(&self) -> usize {
        self.document().annotations.len()
    }
    pub fn last(&self) -> &Shape {
        &self.document().annotations.last().expect("a shape").shape
    }
    pub fn take_actions(&mut self) -> Vec<EditorAction> {
        std::mem::take(&mut self.h.state_mut().actions)
    }
    pub fn steps(&mut self, count: usize) {
        self.h.run_steps(count);
    }

    /// Waits for the jobs that draw the picture.
    pub fn settle(&mut self) {
        for _ in 0..2000 {
            self.steps(2);
            if self.editor().is_settled() {
                self.steps(2);
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("the picture was never ready");
    }

    pub fn click(&mut self, label: &str) {
        self.h.get_by_label(label).click();
        self.steps(4);
    }
    pub fn has(&self, label: &str) -> bool {
        self.h.query_all_by_label(label).next().is_some()
    }
    pub fn key(&mut self, modifiers: Modifiers, key: egui::Key) {
        self.h.key_press_modifiers(modifiers, key);
        self.steps(4);
    }
    pub fn event(&mut self, event: Event) {
        self.h.event(event);
        self.steps(3);
    }

    /// A position in the picture on screen.
    pub fn at(&self, x: f32, y: f32) -> Pos2 {
        self.editor().position_on_screen(Point { x, y })
    }
    fn button(&mut self, pos: Pos2, button: PointerButton, pressed: bool) {
        self.h.event(Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers: Modifiers::NONE,
        });
        self.steps(1);
    }
    pub fn drag(&mut self, from: (f32, f32), to: (f32, f32)) {
        self.press_and_move(from, to);
        let end = self.at(to.0, to.1);
        self.button(end, PointerButton::Primary, false);
        self.steps(3);
    }
    pub fn press_and_move(&mut self, from: (f32, f32), to: (f32, f32)) {
        let (a, b) = (self.at(from.0, from.1), self.at(to.0, to.1));
        self.h.event(Event::PointerMoved(a));
        self.steps(2);
        self.button(a, PointerButton::Primary, true);
        for i in 1..=8 {
            self.h
                .event(Event::PointerMoved(a + (b - a) * (i as f32 / 8.0)));
        }
        self.steps(2);
    }
    pub fn click_at(&mut self, x: f32, y: f32) {
        self.click_with(x, y, PointerButton::Primary);
        // Not part of a later double click.
        self.steps(20);
    }
    pub fn click_with(&mut self, x: f32, y: f32, button: PointerButton) {
        let at = self.at(x, y);
        self.h.event(Event::PointerMoved(at));
        self.steps(2);
        self.button(at, button, true);
        self.button(at, button, false);
        self.steps(1);
    }

    pub fn picture(&mut self) -> Bitmap {
        let pixels = |v: f32| (v * self.scale).round() as u32;
        let mut canvas = Bitmap::new(pixels(self.size.x), pixels(self.size.y));
        let output = self.h.output();
        let primitives = self
            .h
            .ctx
            .tessellate(output.shapes.clone(), output.pixels_per_point);
        self.raster
            .borrow()
            .paint(&mut canvas, &primitives, output.pixels_per_point);
        canvas
    }
}

/// What the studio's theme does, as far as the editor can see it.
fn style(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let fallback = fonts.families[&FontFamily::Proportional].clone();
    let folder = std::env::var_os("WINDIR").map(|w| std::path::PathBuf::from(w).join("Fonts"));
    for (name, file, family) in [
        ("ui", "segoeui.ttf", FontFamily::Proportional),
        ("bold", "seguisb.ttf", FontFamily::Name("semibold".into())),
    ] {
        let mut chain = fallback.clone();
        let bytes = folder
            .as_ref()
            .and_then(|f| std::fs::read(f.join(file)).ok());
        if let Some(bytes) = bytes {
            fonts
                .font_data
                .insert(name.into(), Arc::new(FontData::from_owned(bytes)));
            chain.insert(0, name.into());
        }
        fonts.families.insert(family, chain);
    }
    ctx.set_fonts(fonts);
    for theme in [Theme::Light, Theme::Dark] {
        let p = palette(theme == Theme::Dark);
        let color = |[r, g, b]: Rgb| egui::Color32::from_rgb(r, g, b);
        ctx.style_mut_of(theme, |style| {
            style.visuals.window_fill = color(p.window);
            style.visuals.weak_text_color = Some(color(p.muted));
        });
    }
}

pub fn annotation(id: u64, shape: Shape, color: Color, width: f32) -> Annotation {
    Annotation {
        id,
        shape,
        style: Style { color, width },
    }
}

fn fill(b: &mut Bitmap, r: Rect, c: Color) {
    let width = b.width() as usize;
    for y in r.y as usize..r.bottom() as usize {
        for x in r.x as usize..r.right() as usize {
            let i = (y * width + x) * 4;
            b.pixels_mut()[i..i + 4].copy_from_slice(&c);
        }
    }
}

/// A made-up berth planner.
pub fn planner() -> Bitmap {
    const NAVY: Color = [22, 37, 61, 255];
    let mut b = Bitmap::new(1400, 900);
    for (area, color) in [
        (Rect::new(0, 0, 1400, 900), [244, 247, 250, 255]),
        (Rect::new(0, 0, 1400, 52), NAVY),
        (Rect::new(0, 52, 180, 848), [228, 235, 241, 255]),
        (Rect::new(0, 108, 180, 36), [200, 226, 226, 255]),
        (Rect::new(990, 80, 390, 410), [27, 34, 48, 255]),
        (Rect::new(200, 520, 1180, 350), [255; 4]),
    ] {
        fill(&mut b, area, color);
    }
    let mut words = Vec::new();
    let mut say = |x: f32, y: f32, text: &str, size: f32, color: Color| {
        let shape = Shape::Text {
            at: Point { x, y },
            text: text.into(),
            size,
        };
        words.push(annotation(words.len() as u64, shape, color, 1.0));
    };
    say(
        20.0,
        13.0,
        "Fictional Harbour - Berth planner",
        19.0,
        [255; 4],
    );
    for (i, name) in ["Overview", "Arrivals", "Berths", "Tides", "Crew"]
        .iter()
        .enumerate()
    {
        say(24.0, 76.0 + i as f32 * 40.0, name, 15.0, NAVY);
    }
    say(200.0, 88.0, "Expected arrivals", 21.0, NAVY);
    let ships = [
        "Sea Lantern",
        "Blue Heron",
        "Morning Tide",
        "Little Auk",
        "Copper Bay",
        "North Pier",
        "Silver Eel",
        "Quiet Water",
        "Old Compass",
    ];
    for (i, ship) in ships.iter().enumerate() {
        let top = 130 + i as i32 * 40;
        let shade = if i % 2 == 0 { 255 } else { 238 };
        fill(
            &mut b,
            Rect::new(200, top, 760, 40),
            [shade, shade, shade, 255],
        );
        let y = top as f32 + 10.0;
        say(216.0, y, ship, 15.0, NAVY);
        say(
            420.0,
            y,
            &format!("Berth {}", i + 3),
            15.0,
            [82, 96, 117, 255],
        );
        let mail = format!("harbour-{}@example.test", 1041 + i * 37);
        say(700.0, y, &mail, 15.0, [82, 96, 117, 255]);
    }
    for (i, line) in [
        "$ berth status --all",
        "berth 3  free    draught 7.2 m",
        "berth 4  busy    leaves 14:20",
        "warning: tide gauge 2 is slow",
    ]
    .iter()
    .enumerate()
    {
        say(
            1010.0,
            96.0 + i as f32 * 28.0,
            line,
            15.0,
            [205, 214, 228, 255],
        );
    }
    say(240.0, 540.0, "Arrivals per day", 17.0, NAVY);
    for (i, h) in [120, 180, 90, 210, 160, 240, 130].into_iter().enumerate() {
        let bar = Rect::new(240 + i as i32 * 58, 840 - h, 38, h as u32);
        fill(&mut b, bar, [150, 196, 200, 255]);
    }
    let words = Document {
        annotations: words,
        ..Document::default()
    };
    spyglass_render::render(&b, &words)
}

pub fn no_pointer() -> Pos2 {
    pos2(-10.0, -10.0)
}
