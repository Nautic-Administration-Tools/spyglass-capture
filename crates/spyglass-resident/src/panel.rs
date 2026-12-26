//! Draws the next-step panel: what happened, and what the user can do now.
use crate::{
    canvas::{Area, Canvas},
    text::{Fonts, Weight},
    widgets::{draw_close, Attention, Button, Control, Look},
};
use spyglass_core::{Bitmap, Rect};
use spyglass_platform::Monitor;
use spyglass_ui_model::{
    commands::Available,
    flow::panel_state::{Content, PanelAction, PanelState, Tone},
    icons::Icon,
    palette::{mix, Palette},
};
use tiny_skia::{Pixmap, PremultipliedColorU8};

const WIDTH: f32 = 376.0;
const PADDING: f32 = 12.0;
const THUMBNAIL: (f32, f32) = (104.0, 72.0);
const ACTIONS: f32 = 46.0;
const FIXES: f32 = 28.0;
const TITLE: f32 = 20.0;
const LINE: f32 = 17.0;
const GAP: f32 = 6.0;

pub struct Picture {
    pub pixmap: Pixmap,
    pub controls: Vec<Control<PanelAction>>,
}

pub fn draw(
    state: &PanelState,
    available: Available,
    attention: Attention,
    fonts: &Fonts,
    p: &Palette,
    scale: f32,
) -> Picture {
    let (tone, title, body) = state.status();
    let thumbnail = match &state.content {
        Content::Image(capture) => Some(capture),
        _ => None,
    };
    // Video and audio have no picture here, only a neutral tile.
    let video = match &state.content {
        Content::Video(video) => Some(video),
        _ => None,
    };
    let audio = match &state.content {
        Content::Audio(_) => Some(Icon::RecordAudio),
        _ => None,
    };
    let symbol = video.map(|_| Icon::CaptureVideo).or(audio);
    let tile = thumbnail.is_some() || symbol.is_some();
    let left = PADDING + if tile { THUMBNAIL.0 + 12.0 } else { 0.0 };
    let right = WIDTH - PADDING;

    // Words first: their height decides the height of the panel.
    let ruler = Canvas::new(1.0, 1.0, scale, fonts);
    let limit = (right - left - 2.0) * scale;
    let body = fonts.wrap(&body, 12.5 * scale, Weight::Regular, limit, 6);
    let size = thumbnail.map(|c| c.size());
    let size = size.or_else(|| video.map(|v| (v.width, v.height)));
    let size = size
        .filter(|(w, _)| tone != Tone::Bad && *w > 0)
        .map(|(w, h)| format!("{w} × {h} pixels"));
    let lines = body.len() + usize::from(size.is_some());
    let words = TITLE + LINE * lines as f32;
    let top = words.max(if tile { THUMBNAIL.1 } else { 0.0 });

    let mut controls = Vec::new();
    let close = Area::new(right - 22.0, PADDING - 5.0, 24.0, 24.0);
    let row = PADDING + top + 10.0;
    let mut buttons: Vec<Button> = Vec::new();
    let actions = state.actions(available);
    let mut height = PADDING + top + PADDING;
    if !actions.is_empty() {
        let count = actions.len().max(3) as f32;
        let width = (WIDTH - 2.0 * PADDING - GAP * (count - 1.0)) / count;
        for (i, command) in actions.iter().enumerate() {
            controls.push(Control {
                action: PanelAction::Run(command.id),
                area: Area::new(PADDING + (width + GAP) * i as f32, row, width, ACTIONS),
                name: command.label.to_owned(),
                selected: None,
            });
            let (icon, label) = (command.icon, command.short);
            buttons.push(Button {
                icon,
                label,
                key: None,
                look: Look::Outlined,
                selected: false,
            });
        }
        height = row + ACTIONS + PADDING;
    } else if let Content::Notice { fixes, .. } = &state.content {
        let (mut x, mut y) = (PADDING, row);
        let fixes = fixes
            .iter()
            .map(|(fix, label)| (PanelAction::Fix(*fix), fix.icon(), label));
        let own = state.buttons.iter().enumerate();
        let own = own.map(|(i, (icon, label))| (PanelAction::Notice(i), *icon, label));
        let all: Vec<_> = fixes.chain(own).collect();
        for (i, &(action, icon, label)) in all.iter().enumerate() {
            let look = if i == 0 { Look::Main } else { Look::Outlined };
            let button = Button {
                icon,
                label,
                key: None,
                look,
                selected: false,
            };
            let width = button.width(&ruler);
            // A button that does not fit beside the others starts a new row.
            if x > PADDING && x + width > right {
                (x, y) = (PADDING, y + FIXES + GAP);
            }
            controls.push(Control {
                action,
                area: Area::new(x, y, width, FIXES),
                name: label.clone(),
                selected: None,
            });
            buttons.push(button);
            x += width + GAP;
        }
        if !all.is_empty() {
            height = y + FIXES + PADDING;
        }
    }
    controls.push(Control {
        action: PanelAction::Close,
        area: close,
        name: "Close".into(),
        selected: None,
    });

    let mut c = Canvas::new(WIDTH, height, scale, fonts);
    let whole = Area::new(0.0, 0.0, WIDTH, height);
    c.fill(whole, 0.0, p.window);
    // The system rounds the corners by 8 points, so the line follows the same curve.
    c.outline(whole, 8.0, 1.0, p.border);
    if let Some(capture) = thumbnail {
        let place = Area::new(PADDING, PADDING, THUMBNAIL.0, THUMBNAIL.1);
        c.fill(place, 4.0, p.surface);
        picture(&mut c, place, &capture.thumbnail);
        c.outline(place, 0.0, 1.0, p.border);
    }
    if let Some(symbol) = symbol {
        let place = Area::new(PADDING, PADDING, THUMBNAIL.0, THUMBNAIL.1);
        c.fill(place, 4.0, p.surface);
        let icon = Area::new(
            place.x + place.w / 2.0 - 16.0,
            place.middle() - 16.0,
            32.0,
            32.0,
        );
        c.icon_in(icon, symbol, p.muted);
        c.outline(place, 0.0, 1.0, p.border);
    }
    let (icon, color) = match tone {
        Tone::Good => (Icon::Check, p.good),
        Tone::Working => (Icon::Working, p.muted),
        Tone::Bad => (Icon::Warning, p.bad),
    };
    let middle = PADDING + 8.0;
    c.icon_in(Area::new(left, middle - 7.5, 15.0, 15.0), icon, color);
    let room = (close.x - left - 26.0) * scale;
    let title = fonts.shorten(&title, 14.0 * scale, Weight::Semibold, room);
    c.text(&title, left + 21.0, middle, 14.0, Weight::Semibold, p.text);
    let mut y = PADDING + TITLE + LINE / 2.0 + 1.0;
    for line in &body {
        c.text(line, left, y, 12.5, Weight::Regular, p.text);
        y += LINE;
    }
    if let Some(size) = size {
        c.text(&size, left, y, 12.0, Weight::Regular, p.muted);
    }
    for (i, button) in buttons.iter().enumerate() {
        let (hot, focus) = (attention.hover == Some(i), attention.focus == Some(i));
        let area = controls[i].area;
        match button.look {
            Look::Outlined if area.h == ACTIONS => button.draw_stacked(&mut c, area, p, hot, focus),
            _ => button.draw(&mut c, area, p, hot, focus),
        }
    }
    let last = controls.len() - 1;
    draw_close(
        &mut c,
        close,
        p,
        attention.hover == Some(last),
        attention.focus == Some(last),
    );
    Picture {
        pixmap: c.pixmap,
        controls,
    }
}

/// The thumbnail, fitted and never enlarged beyond one image pixel per screen pixel.
fn picture(c: &mut Canvas, place: Area, image: &Bitmap) {
    let place = place.shrink(1.0);
    let s = c.scale;
    let small =
        spyglass_ui_model::flow::work::shrink(image, (place.w * s) as u32, (place.h * s) as u32);
    let (w, h) = (small.width() as i32, small.height() as i32);
    let x0 = ((place.x + place.w / 2.0) * s) as i32 - w / 2;
    let y0 = (place.middle() * s) as i32 - h / 2;
    let width = c.pixmap.width() as i32;
    let pixels = c.pixmap.pixels_mut();
    for (i, p) in small.pixels().as_chunks::<4>().0.iter().enumerate() {
        let (x, y) = (x0 + i as i32 % w, y0 + i as i32 / w);
        // The round corners of a window are clear.
        let pixel = &mut pixels[(y * width + x) as usize];
        let back = [pixel.red(), pixel.green(), pixel.blue()];
        let alpha = f32::from(p[3]) / 255.0;
        let [r, g, b] = mix(back, [p[0], p[1], p[2]], alpha);
        if let Some(color) = PremultipliedColorU8::from_rgba(r, g, b, 255) {
            *pixel = color;
        }
    }
}

/// The lower right corner of a monitor. `work_area` is the part without the taskbar.
pub fn place(monitor: &Monitor, work_area: Option<Rect>, width: u32, height: u32) -> Rect {
    let px = |points: f32| (points * monitor.scale).round() as i32;
    // Without the real work area: the taskbar of Windows 11 is 48 points high.
    let free = work_area.unwrap_or_else(|| {
        let a = monitor.area;
        Rect::new(a.x, a.y, a.width, a.height.saturating_sub(px(48.0) as u32))
    });
    let x = free.right() - width as i32 - px(12.0);
    let y = free.bottom() - height as i32 - px(12.0);
    Rect::new(x, y, width, height)
}

#[cfg(test)]
mod tests {
    use super::*;
    use spyglass_ui_model::{
        commands::CommandId,
        fakes::FakeScreen,
        flow::{panel_state::Step, work, Frozen},
        hotkeys::{Binding, KeyFix},
        palette::{DARK, LIGHT},
        selection::{Choice, Mode, Source},
    };

    fn image_state() -> PanelState {
        let screen = FakeScreen::default();
        let frozen = Frozen {
            frame: screen.frame,
            monitors: screen.monitors,
            windows: Vec::new(),
        };
        let area = Rect::new(0, 0, 200, 100);
        let choice = Choice {
            window: None,
            area,
            source: Source::Region,
            mode: Mode::Region,
        };
        PanelState::image(
            work::cut(1, &frozen, choice).unwrap(),
            Step::Done,
            Step::Done,
        )
    }

    fn names(state: &PanelState, available: Available) -> Vec<String> {
        let fonts = Fonts::default();
        let picture = draw(state, available, Attention::default(), &fonts, &LIGHT, 1.25);
        let bounds = Area::new(
            0.0,
            0.0,
            picture.pixmap.width() as f32,
            picture.pixmap.height() as f32,
        );
        for (i, a) in picture.controls.iter().enumerate() {
            let c = a.area;
            assert!(
                bounds.contains((c.right() + 6.0) * 1.25, (c.bottom() + 6.0) * 1.25),
                "{}",
                a.name
            );
            for b in &picture.controls[i + 1..] {
                assert!(
                    !c.contains(b.area.x, b.area.y),
                    "{} covers {}",
                    a.name,
                    b.name
                );
            }
        }
        picture.controls.into_iter().map(|c| c.name).collect()
    }

    #[test]
    fn all_five_actions_have_a_label_and_missing_parts_have_no_button() {
        let all = names(&image_state(), Available::ALL);
        assert_eq!(all, ["Copy", "Edit", "Save as", "Share", "Pin", "Close"]);
        assert_eq!(
            names(&image_state(), Available::default()),
            ["Copy", "Pin", "Close"]
        );
    }

    #[test]
    fn a_taken_key_offers_ways_out() {
        let binding = Binding {
            command: CommandId::CaptureRegion,
            keys: "PrintScreen".into(),
            problem: Some("PrintScreen is already used by another program".into()),
        };
        let state = PanelState::key_problem(&binding, false);
        assert_eq!(
            names(&state, Available::ALL),
            ["Use Ctrl + Shift + Print Screen", "Try again", "Close"]
        );
        let state = PanelState::key_problem(&binding, true);
        assert_eq!(names(&state, Available::ALL).len(), 3);
        let fonts = Fonts::default();
        let p = draw(
            &state,
            Available::ALL,
            Attention::default(),
            &fonts,
            &DARK,
            1.0,
        );
        assert_eq!(
            p.controls[0].action,
            PanelAction::Fix(KeyFix::TakeFromSnippingTool)
        );
    }

    #[test]
    fn a_long_problem_makes_the_panel_higher() {
        let fonts = Fonts::default();
        let height = |state: &PanelState| {
            draw(
                state,
                Available::ALL,
                Attention::default(),
                &fonts,
                &LIGHT,
                1.0,
            )
            .pixmap
            .height()
        };
        let good = height(&image_state());
        let long = "The network drive with the captures is not available at this moment ".repeat(4);
        let bad = PanelState {
            save: Step::Failed(long),
            ..image_state()
        };
        assert!(height(&bad) > good);
    }

    #[test]
    fn the_panel_sits_in_the_lower_right_corner_of_its_monitor() {
        let left = Monitor {
            id: "left".into(),
            area: Rect::new(-2880, -300, 2880, 1620),
            scale: 1.5,
            primary: false,
        };
        assert_eq!(
            place(&left, None, 500, 200),
            Rect::new(-518, 1030, 500, 200)
        );
        let work = Some(Rect::new(-2880, -300, 2800, 1620));
        assert_eq!(
            place(&left, work, 500, 200),
            Rect::new(-598, 1102, 500, 200)
        );
    }
}
