//! Two columns: what is heard and seen on the left, the picture on the right, and the buttons
//! below. The size does not change while the window is open.
use crate::{
    canvas::{Area, Canvas},
    text::{Fonts, Weight},
    widgets::{chip, chip_width, Button, Control, Look},
};
use spyglass_core::{
    audio::AudioSource,
    video::{Corner, VideoQuality, VideoSize, WebcamSize, FRAME_RATES},
};
use spyglass_ui_model::{
    flow::{is_standard, SetupAction, VideoSetup},
    icons::Icon,
    palette::Palette,
};
use tiny_skia::Pixmap;

pub const WIDTH: f32 = 700.0;
const HEAD: f32 = 44.0;
const ROW: f32 = 34.0;
const FOOT: f32 = 56.0;
const HIGH: f32 = 28.0;
const GAP: f32 = 6.0;
/// Where the labels and the controls of each column start, and how wide its controls may be.
const LEFT: (f32, f32) = (16.0, 90.0);
const RIGHT: (f32, f32) = (362.0, 460.0);
const WIDE: f32 = 256.0;
/// Rows for sources that are not the speakers or the microphone of the system.
const SOURCE_ROWS: usize = 3;
/// Rows of the left column without the other sources.
const LEFT_ROWS: usize = 6;

/// A chip for a source that the user configured: its place, its width and what it does.
type Other = (usize, f32, f32, String, SetupAction, bool);

/// Lays out the other sources, row by row. With too many the last chip switches the rest.
fn others(setup: &VideoSetup, fonts: &Fonts) -> Vec<Other> {
    let width = |label: &str| fonts.width(label, 12.5, Weight::Regular);
    let sources: Vec<(usize, &AudioSource, bool)> = setup
        .choices
        .sounds
        .iter()
        .enumerate()
        .filter(|(_, (s, _))| !is_standard(s))
        .map(|(i, (s, on))| (i, s, *on))
        .collect();
    let mut placed: Vec<Other> = Vec::new();
    let (mut row, mut x) = (0, 0.0);
    for (n, (i, source, on)) in sources.iter().enumerate() {
        let label = shorten(source.label(), WIDE - 34.0, &width);
        let mut wide = chip_width(width(&label), true);
        if x + wide > WIDE {
            (row, x) = (row + 1, 0.0);
        }
        // The last row keeps room for one chip that stands for all that follow.
        let last = row + 1 == SOURCE_ROWS && n + 1 < sources.len() && x + wide + 130.0 > WIDE;
        if last || row >= SOURCE_ROWS {
            let left = sources.len() - n;
            let label = format!("{left} more sources");
            wide = chip_width(width(&label), true);
            let any = sources[n..].iter().any(|(.., on)| *on);
            let row = row.min(SOURCE_ROWS - 1);
            placed.push((row, x, wide, label, SetupAction::SoundsFrom(*i), any));
            break;
        }
        placed.push((row, x, wide, label, SetupAction::Sound(*i), *on));
        x += wide + GAP;
    }
    placed
}

/// With dots at the end when it is too long.
fn shorten(text: &str, limit: f32, width: &impl Fn(&str) -> f32) -> String {
    if width(text) <= limit {
        return text.to_owned();
    }
    let mut kept: String = text.to_owned();
    while !kept.is_empty() && width(&format!("{kept}…")) > limit {
        kept.pop();
    }
    format!("{}…", kept.trim_end())
}

fn source_rows(others: &[Other]) -> usize {
    others.last().map_or(0, |o| o.0 + 1)
}

/// Width and height in points.
pub fn size(setup: &VideoSetup, fonts: &Fonts) -> (f32, f32) {
    let rows = LEFT_ROWS + source_rows(&others(setup, fonts));
    (WIDTH, HEAD + ROW * rows as f32 + FOOT)
}

struct Page<'a, 'b> {
    c: Canvas<'a>,
    p: &'b Palette,
    hover: Option<usize>,
    focus: Option<SetupAction>,
    controls: Vec<Control<SetupAction>>,
}

impl Page<'_, '_> {
    fn label(&mut self, column: (f32, f32), row: usize, text: &str) {
        let y = HEAD + ROW * row as f32 + HIGH / 2.0;
        self.c
            .text(text, column.0, y, 12.5, Weight::Regular, self.p.muted);
    }

    /// One switch or one choice. `quiet` greys it out.
    #[allow(clippy::too_many_arguments)]
    fn chip(
        &mut self,
        area: Area,
        label: &str,
        name: String,
        action: SetupAction,
        on: bool,
        tick: bool,
        quiet: bool,
    ) {
        let hot = self.hover == Some(self.controls.len()) && !quiet;
        let focus = self.focus == Some(action);
        chip(
            &mut self.c,
            area,
            label,
            self.p,
            on,
            tick,
            hot,
            focus,
            quiet,
        );
        self.controls.push(Control {
            action,
            area,
            name,
            selected: Some(on),
        });
    }

    /// Chips of equal width that fill the column.
    fn choices(
        &mut self,
        column: (f32, f32),
        row: usize,
        all: &[(&str, String, SetupAction, bool)],
    ) {
        let width = (WIDE - 32.0 - GAP * (all.len() as f32 - 1.0)) / all.len() as f32;
        for (i, (label, name, action, on)) in all.iter().enumerate() {
            let x = column.1 + i as f32 * (width + GAP);
            let area = Area::new(x, HEAD + ROW * row as f32, width, HIGH);
            self.chip(area, label, name.clone(), *action, *on, false, false);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn switch(
        &mut self,
        x: f32,
        row: usize,
        label: &str,
        name: String,
        action: SetupAction,
        on: bool,
        quiet: bool,
    ) -> f32 {
        let text = self.c.text_width(label, 12.5, Weight::Regular);
        let area = Area::new(x, HEAD + ROW * row as f32, chip_width(text, true), HIGH);
        self.chip(area, label, name, action, on, true, quiet);
        area.right()
    }

    fn left(&mut self, setup: &VideoSetup, others: &[Other]) {
        let sounds = &setup.choices.sounds;
        self.label(LEFT, 0, "Sound");
        let mut x = LEFT.1;
        for (source, label) in [
            (AudioSource::DefaultSpeakers, "Computer sound"),
            (AudioSource::DefaultMicrophone, "Microphone"),
        ] {
            let Some(i) = sounds.iter().position(|(s, _)| *s == source) else {
                continue;
            };
            let action = SetupAction::Sound(i);
            x = self.switch(x, 0, label, label.into(), action, sounds[i].1, false) + GAP;
        }
        for (row, x, wide, label, action, on) in others {
            let area = Area::new(LEFT.1 + x, HEAD + ROW * (1 + row) as f32, *wide, HIGH);
            let name = match action {
                SetupAction::Sound(i) => format!("Record {}", sounds[*i].0.label()),
                _ => format!("Record {label}"),
            };
            self.chip(area, label, name, *action, *on, true, false);
        }

        let mut row = 1 + source_rows(others);
        let webcam = &setup.choices.options.webcam;
        let note = setup.webcam_note();
        self.label(LEFT, row, "Webcam");
        let name = match note {
            Some(note) => format!("Webcam. {note}"),
            None => "Webcam".into(),
        };
        let quiet = note.is_some() && !webcam.on;
        let word = if webcam.on { "On" } else { "Off" };
        let end = self.switch(
            LEFT.1,
            row,
            word,
            name,
            SetupAction::Webcam,
            webcam.on,
            quiet,
        );
        if let Some(note) = note {
            let y = HEAD + ROW * row as f32 + HIGH / 2.0;
            self.c
                .text(note, end + 10.0, y, 12.5, Weight::Regular, self.p.muted);
        }
        if !webcam.on {
            return;
        }
        row += 1;
        if let Some(camera) = setup.camera() {
            self.label(LEFT, row, "Camera");
            let width = |t: &str| self.c.text_width(t, 12.5, Weight::Regular);
            let more = setup.cameras.as_ref().is_some_and(|c| c.len() > 1);
            // The arrow says that there are others.
            let arrow = if more { "  ›" } else { "" };
            let label = shorten(&camera.name, WIDE - 36.0, &width) + arrow;
            let area = Area::new(LEFT.1, HEAD + ROW * row as f32, WIDE, HIGH);
            let name = match more {
                true => format!("Camera: {}. Press for the next one", camera.name),
                false => format!("Camera: {}", camera.name),
            };
            self.chip(
                area,
                &label,
                name,
                SetupAction::NextCamera,
                false,
                false,
                false,
            );
        }
        row += 1;
        self.label(LEFT, row, "Corner");
        let half = (WIDE - GAP) / 2.0;
        for (i, (corner, label)) in [
            (Corner::TopLeft, "Top left"),
            (Corner::TopRight, "Top right"),
            (Corner::BottomLeft, "Bottom left"),
            (Corner::BottomRight, "Bottom right"),
        ]
        .into_iter()
        .enumerate()
        {
            let x = LEFT.1 + (i % 2) as f32 * (half + GAP);
            let area = Area::new(x, HEAD + ROW * (row + i / 2) as f32, half, HIGH);
            let name = format!("Webcam in the {} corner", label.to_lowercase());
            let on = webcam.corner == corner;
            let action = SetupAction::Corner(corner);
            self.chip(area, label, name, action, on, false, false);
        }
        row += 2;
        self.label(LEFT, row, "Size");
        let sizes = [
            (WebcamSize::Small, "Small"),
            (WebcamSize::Medium, "Medium"),
            (WebcamSize::Large, "Large"),
        ]
        .map(|(size, label)| {
            let name = format!("{label} webcam");
            let on = webcam.size == size;
            (label, name, SetupAction::WebcamSize(size), on)
        });
        let width = (WIDE - 2.0 * GAP) / 3.0;
        for (i, (label, name, action, on)) in sizes.iter().enumerate() {
            let x = LEFT.1 + i as f32 * (width + GAP);
            let area = Area::new(x, HEAD + ROW * row as f32, width, HIGH);
            self.chip(area, label, name.clone(), *action, *on, false, false);
        }
    }

    fn right(&mut self, setup: &VideoSetup) {
        let options = &setup.choices.options;
        self.label(RIGHT, 0, "Quality");
        let qualities = [
            (VideoQuality::Small, "Small file"),
            (VideoQuality::Normal, "Normal"),
            (VideoQuality::High, "High"),
        ]
        .map(|(quality, label)| {
            let name = format!("Quality: {label}");
            let on = options.quality == quality;
            (label, name, SetupAction::Quality(quality), on)
        });
        self.choices(RIGHT, 0, &qualities);

        self.label(RIGHT, 1, "Frame rate");
        let labels = FRAME_RATES.map(|rate| rate.to_string());
        let rates: Vec<_> = FRAME_RATES
            .iter()
            .zip(&labels)
            .map(|(rate, label)| {
                let name = format!("Frame rate: {rate} pictures a second");
                let on = options.frame_rate == *rate;
                (label.as_str(), name, SetupAction::FrameRate(*rate), on)
            })
            .collect();
        self.choices(RIGHT, 1, &rates);

        self.label(RIGHT, 2, "Largest size");
        let sizes = [
            (VideoSize::Original, "Original"),
            (VideoSize::P1080, "1080p"),
            (VideoSize::P720, "720p"),
        ]
        .map(|(size, label)| {
            let name = format!("Largest size: {label}");
            (label, name, SetupAction::Size(size), options.size == size)
        });
        self.choices(RIGHT, 2, &sizes);

        self.label(RIGHT, 3, "Mouse pointer");
        let on = options.cursor;
        let word = if on { "On" } else { "Off" };
        let name = "Mouse pointer".into();
        self.switch(RIGHT.1, 3, word, name, SetupAction::Cursor, on, false);

        self.label(RIGHT, 4, "Countdown");
        let now = setup.choices.countdown;
        // The studio can set any number of seconds. It is shown as one more choice.
        let mut all = vec![0, 3, 5, 10];
        if !all.contains(&now) {
            all.push(now);
            all.sort_unstable();
        }
        let labels: Vec<String> = all
            .iter()
            .map(|s| match s {
                0 => "Off".into(),
                s => format!("{s} s"),
            })
            .collect();
        let seconds: Vec<_> = all
            .iter()
            .zip(&labels)
            .map(|(s, label)| {
                let name = match s {
                    0 => "Countdown: off".into(),
                    s => format!("Countdown: {s} seconds"),
                };
                (label.as_str(), name, SetupAction::Countdown(*s), now == *s)
            })
            .collect();
        self.choices(RIGHT, 4, &seconds);

        let label = "Write a transcript afterwards";
        let on = setup.choices.transcript;
        // Without sound there is nothing to write.
        let silent = !setup.choices.sounds.iter().any(|(_, on)| *on);
        let action = SetupAction::Transcript;
        self.switch(RIGHT.0, 5, label, label.into(), action, on, silent && !on);
    }

    fn foot(&mut self, setup: &VideoSetup, top: f32) {
        self.c
            .fill(Area::new(16.0, top, WIDTH - 32.0, 1.0), 0.0, self.p.border);
        let y = top + (FOOT - HIGH) / 2.0;
        let label = "Show this before every video";
        let text = self.c.text_width(label, 12.5, Weight::Regular);
        let area = Area::new(16.0, y, chip_width(text, true), HIGH);
        let on = setup.choices.ask_first;
        self.chip(
            area,
            label,
            label.into(),
            SetupAction::AskFirst,
            on,
            true,
            false,
        );

        let mut x = WIDTH - 16.0;
        let mut buttons = Vec::new();
        for (icon, label, key, action, look) in [
            (
                Icon::CaptureVideo,
                "Record",
                "Enter",
                SetupAction::Record,
                Look::Main,
            ),
            (
                Icon::Close,
                "Cancel",
                "Esc",
                SetupAction::Cancel,
                Look::Outlined,
            ),
        ] {
            let button = Button {
                icon,
                label,
                key: Some(key),
                look,
                selected: false,
            };
            x -= button.width(&self.c);
            let area = Area::new(x, y, button.width(&self.c), HIGH);
            buttons.push((button, area, action));
            x -= 8.0;
        }
        // Cancel stands first, and so it comes first for Tab too.
        for (button, area, action) in buttons.into_iter().rev() {
            let hot = self.hover == Some(self.controls.len());
            let focus = self.focus == Some(action);
            button.draw(&mut self.c, area, self.p, hot, focus);
            self.controls.push(Control {
                action,
                area,
                name: button.label.into(),
                selected: None,
            });
        }
    }
}

pub fn draw(
    setup: &VideoSetup,
    hover: Option<usize>,
    focus: Option<SetupAction>,
    fonts: &Fonts,
    p: &Palette,
    scale: f32,
) -> (Pixmap, Vec<Control<SetupAction>>) {
    let others = others(setup, fonts);
    let (width, height) = size(setup, fonts);
    let mut page = Page {
        c: Canvas::new(width, height, scale, fonts),
        p,
        hover,
        focus,
        controls: Vec::new(),
    };
    let whole = Area::new(0.0, 0.0, width, height);
    page.c.fill(whole, 0.0, p.window);
    page.c.outline(whole, 8.0, 1.0, p.border);
    page.c.icon(
        Area::new(16.0, 14.0, 16.0, 16.0),
        Icon::CaptureVideo,
        page.p,
    );
    page.c
        .text("Record a video", 40.0, 22.0, 15.0, Weight::Semibold, p.text);
    let area = setup.target.area;
    let what = format!("{} × {} pixels", area.width, area.height);
    let at = width - 16.0 - page.c.text_width(&what, 12.5, Weight::Regular);
    page.c.text(&what, at, 22.0, 12.5, Weight::Regular, p.muted);

    page.left(setup, &others);
    page.right(setup);
    page.foot(setup, height - FOOT);
    (page.c.pixmap, page.controls)
}
