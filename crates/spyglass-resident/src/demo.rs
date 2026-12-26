//! `SPYGLASS_DEMO=overlay|panel|countdown|recording|audio|video`: draws the real windows of the resident, over a
//! fictional desktop where one is needed, into PNG files. No window opens and nothing of the real screen is read. `SPYGLASS_SHOTS` is the
//! folder; without it the pictures go to `shots`. The home window belongs to `spyglass-studio`.
pub mod picture;

use crate::{blit::Target, overlay::Overlay, panel, text::Fonts, widgets::Attention};
use anyhow::{bail, Context, Result};
use spyglass_core::Rect;
use spyglass_ui_model::{
    commands::{Available, CommandId},
    flow::{
        panel_state::{Audio, PanelState, Step, Video},
        work, Frozen,
    },
    hotkeys::Binding,
    palette::palette,
    selection::{Choice, Mode, Source},
};
use std::{path::PathBuf, sync::Arc};
use winit::keyboard::{Key, ModifiersState, NamedKey};

pub fn write(view: &str) -> Result<()> {
    match view {
        "overlay" => overlay(),
        "panel" => panels(),
        "countdown" => countdown(),
        "recording" => recording(),
        "audio" => audio(),
        "video" => video(),
        "home" => bail!("Start spyglass-studio with SPYGLASS_DEMO=home for the home window"),
        _ => bail!("SPYGLASS_DEMO is overlay, panel, countdown, recording, audio or video"),
    }
}

fn save(name: &str, width: u32, height: u32, rgba: Vec<u8>) -> Result<()> {
    let folder = PathBuf::from(std::env::var_os("SPYGLASS_SHOTS").unwrap_or("shots".into()));
    std::fs::create_dir_all(&folder)?;
    let path = folder.join(name);
    image::save_buffer(&path, &rgba, width, height, image::ColorType::Rgba8)
        .with_context(|| format!("{} could not be written", path.display()))?;
    println!("{}", path.display());
    Ok(())
}

pub fn frozen() -> Arc<Frozen> {
    Arc::new(Frozen {
        frame: picture::frame(),
        monitors: picture::monitors(),
        windows: picture::windows(),
    })
}

/// Paints one monitor as its window would.
fn shot(overlay: &mut Overlay, monitor: usize, name: &str) -> Result<()> {
    let area = overlay.area(monitor);
    let mut pixels = vec![0u32; area.width as usize * area.height as usize];
    overlay.update(monitor);
    let mut target = Target {
        pixels: &mut pixels,
        width: area.width,
        height: area.height,
    };
    overlay.paint(
        monitor,
        &mut target,
        Rect::new(0, 0, area.width, area.height),
    );
    let rgba = pixels
        .iter()
        .flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8, 255]);
    save(name, area.width, area.height, rgba.collect())
}

fn overlay() -> Result<()> {
    let none = ModifiersState::empty();
    for dark in [false, true] {
        let theme = if dark { "dark" } else { "light" };
        let open = |mode| {
            Overlay::new(
                frozen(),
                mode,
                Available::ALL,
                palette(dark),
                Fonts::default(),
            )
        };

        let mut o = open(Mode::Region);
        o.pointer(0, 700.0, 520.0);
        shot(
            &mut o,
            0,
            &format!("overlay-{theme}-window-under-pointer.png"),
        )?;

        o.pointer(0, 160.0, 320.0);
        o.press(true, none);
        o.pointer(0, 936.0, 652.0);
        shot(&mut o, 0, &format!("overlay-{theme}-dragging.png"))?;
        o.press(false, ModifiersState::CONTROL);
        shot(&mut o, 0, &format!("overlay-{theme}-adjusting.png"))?;

        let mut o = open(Mode::Text);
        o.pointer(0, 1108.0, 446.0);
        o.press(true, none);
        o.pointer(0, 1420.0, 612.0);
        o.press(false, ModifiersState::CONTROL);
        o.key(&Key::Named(NamedKey::Tab), true, false, none);
        shot(&mut o, 0, &format!("overlay-{theme}-text.png"))?;

        // The second monitor: 100% scaling and a negative origin.
        let mut o = open(Mode::Region);
        o.pointer(1, 1100.0, 820.0);
        shot(&mut o, 1, &format!("overlay-{theme}-second-monitor.png"))?;
    }
    Ok(())
}

/// Every state of the recording bar, the countdown before a video and the panel after it, stacked
/// into one picture per theme.
fn recording() -> Result<()> {
    use crate::recording_view::{self, Shown};
    let fonts = Fonts::default();
    for dark in [false, true] {
        let p = palette(dark);
        let running = Shown {
            started: true,
            seconds: 83,
            ..Shown::default()
        };
        let states = [
            Shown::default(),
            running,
            Shown {
                paused: true,
                ..running
            },
            Shown {
                asking: true,
                ..running
            },
            Shown {
                stopping: true,
                ..running
            },
        ];
        let mut pictures: Vec<_> = states
            .into_iter()
            .map(|s| recording_view::draw(s, None, &fonts, p, 1.5).0)
            .collect();
        pictures.push(crate::countdown::draw(3, 3, true, false, &fonts, p, 1.5).0);
        let video = |early| {
            PanelState::video(Video {
                id: 1,
                file: "Harbour.mp4".into(),
                width: 1280,
                height: 720,
                ms: 83_000,
                early,
                notice: None,
            })
        };
        for state in [video(false), video(true)] {
            let attention = Attention::default();
            let drawn = panel::draw(&state, Available::ALL, attention, &fonts, p, 1.5);
            pictures.push(drawn.pixmap);
        }
        stack("recording", &pictures, dark)?;
    }
    Ok(())
}

/// One picture with all of them below each other, on the colour of a desktop.
fn stack(name: &str, pictures: &[tiny_skia::Pixmap], dark: bool) -> Result<()> {
    let gap = 24;
    let width = pictures.iter().map(|p| p.width()).max().unwrap_or(1) + 2 * gap;
    let height = pictures.iter().map(|p| p.height() + gap).sum::<u32>() + gap;
    let back: [u8; 3] = if dark { [20, 24, 32] } else { [150, 160, 172] };
    let mut rgba = [back[0], back[1], back[2], 255].repeat((width * height) as usize);
    let mut y = gap;
    for picture in pictures {
        for (row, line) in picture
            .data()
            .chunks(picture.width() as usize * 4)
            .enumerate()
        {
            let start = ((y + row as u32) * width + gap) as usize * 4;
            rgba[start..start + line.len()].copy_from_slice(line);
        }
        y += picture.height() + gap;
    }
    let theme = if dark { "dark" } else { "light" };
    save(&format!("{name}-{theme}.png"), width, height, rgba)
}

/// Every state of the audio bar with made-up levels, and the panel after it.
fn audio() -> Result<()> {
    use crate::audio_view::{self, Shown};
    let fonts = Fonts::default();
    for dark in [false, true] {
        let p = palette(dark);
        let running = Shown {
            started: true,
            seconds: 754,
            meters: vec![6, 3],
            ..Shown::default()
        };
        let states = [
            Shown::default(),
            running.clone(),
            Shown {
                meters: vec![7, 2, 0, 5],
                seconds: 3723,
                ..running.clone()
            },
            Shown {
                paused: true,
                meters: vec![0, 0],
                ..running.clone()
            },
            Shown {
                notice: Some(
                    "Teams is not running yet. It is recorded as soon as it starts".into(),
                ),
                meters: vec![4, 0],
                ..running.clone()
            },
            Shown {
                asking: true,
                ..running.clone()
            },
            Shown {
                stopping: true,
                ..running
            },
        ];
        let mut pictures: Vec<_> = states
            .iter()
            .map(|s| audio_view::draw(s, None, &fonts, p, 1.5).0)
            .collect();
        for early in [false, true] {
            let state = PanelState::audio(Audio {
                id: 1,
                file: "Call.m4a".into(),
                ms: 754_000,
                early,
                notice: None,
            });
            let attention = Attention::default();
            pictures.push(panel::draw(&state, Available::ALL, attention, &fonts, p, 1.5).pixmap);
        }
        stack("audio", &pictures, dark)?;
    }
    Ok(())
}

/// The window before a video: looking for cameras, without one, with the webcam on and with
/// more sources.
fn video() -> Result<()> {
    use crate::video_setup;
    use spyglass_core::{audio::AudioSource, settings::Settings, video::Camera};
    use spyglass_ui_model::flow::{SetupAction, VideoChoices, VideoSetup, VideoTarget};
    let fonts = Fonts::default();
    let target = VideoTarget {
        area: Rect::new(150, 190, 1280, 720),
        ..VideoTarget::default()
    };
    let cameras = |names: &[&str]| {
        names
            .iter()
            .map(|n| Camera {
                id: (*n).into(),
                name: (*n).into(),
            })
            .collect::<Vec<_>>()
    };
    let looking = VideoSetup::new(target.clone(), VideoChoices::from(&Settings::default()));
    let mut none = looking.clone();
    none.found(Vec::new());
    let mut settings = Settings::default();
    settings.video.webcam.on = true;
    let mut webcam = VideoSetup::new(target.clone(), VideoChoices::from(&settings));
    webcam.found(cameras(&["Integrated Camera", "Desk camera"]));
    let app = |name: &str| AudioSource::App {
        program: format!("{name}.exe"),
        name: name.into(),
    };
    settings.video_countdown = 7;
    settings.video_sounds = vec![
        AudioSource::DefaultSpeakers,
        AudioSource::DefaultMicrophone,
        app("Teams"),
        app("Harbour radio"),
        AudioSource::Microphone {
            id: "1".into(),
            name: "Headset microphone (Wireless Audio Device)".into(),
        },
    ];
    let mut many = VideoSetup::new(target, VideoChoices::from(&settings));
    many.found(cameras(&[
        "Conference room camera with a long name (USB 2.0 Video Device)",
    ]));
    for dark in [false, true] {
        let p = palette(dark);
        let states = [
            (&looking, None, SetupAction::Record),
            (&none, None, SetupAction::Webcam),
            (&webcam, Some(0), SetupAction::Cancel),
            (&many, None, SetupAction::Record),
        ];
        let pictures: Vec<_> = states
            .into_iter()
            .map(|(s, hover, focus)| video_setup::draw(s, hover, Some(focus), &fonts, p, 1.5).0)
            .collect();
        stack("video", &pictures, dark)?;
    }
    Ok(())
}

fn countdown() -> Result<()> {
    let fonts = Fonts::default();
    for dark in [false, true] {
        let samples = [(3, false), (2, true), (1, false)];
        let drawn = samples.map(|(left, hovered)| {
            crate::countdown::draw(left, 3, false, hovered, &fonts, palette(dark), 1.5).0
        });
        let gap = 24;
        let (w, h) = (drawn[0].width(), drawn[0].height());
        let (width, height) = (w + 2 * gap, (h + gap) * drawn.len() as u32 + gap);
        let mut sheet = vec![0x5B_82_96u32; (width * height) as usize];
        let mut target = Target {
            pixels: &mut sheet,
            width,
            height,
        };
        let whole = target.bounds();
        for (i, pixmap) in drawn.into_iter().enumerate() {
            let y = (gap + (h + gap) * i as u32) as i32;
            let x = gap as i32;
            target.sprite(&crate::blit::Sprite { x, y, pixmap }, whole);
        }
        let rgba = sheet
            .iter()
            .flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8, 255]);
        let theme = if dark { "dark" } else { "light" };
        save(
            &format!("countdown-{theme}.png"),
            width,
            height,
            rgba.collect(),
        )?;
    }
    Ok(())
}

fn capture(area: Rect, mode: Mode) -> Result<spyglass_ui_model::hooks::Capture> {
    let choice = Choice {
        window: None,
        area,
        source: Source::Region,
        mode,
    };
    work::cut(1, &frozen(), choice).map_err(anyhow::Error::msg)
}

fn panels() -> Result<()> {
    let wide = || capture(Rect::new(150, 190, 1010, 690), Mode::Region);
    let small = || capture(Rect::new(775, 423, 152, 40), Mode::Region);
    let good = PanelState::image(wide()?, Step::Done, Step::Done);
    let mut text = PanelState::text(capture(Rect::new(1118, 400, 300, 200), Mode::Text)?);
    if let spyglass_ui_model::flow::panel_state::Content::Text { text, .. } = &mut text.content {
        *text = Some("Blue Marlin. Berth 9, starboard side. Pilot boards at 09:50".into());
    }
    text.clipboard = Step::Done;
    let binding = Binding {
        command: CommandId::CaptureRegion,
        keys: "PrintScreen".into(),
        problem: Some("PrintScreen is already used by another program".into()),
    };
    let full = "The disk is full".to_owned();
    let states = [
        ("done", good.clone()),
        (
            "saving",
            PanelState {
                save: Step::Working,
                ..good.clone()
            },
        ),
        (
            "small-capture",
            PanelState::image(small()?, Step::Done, Step::Done),
        ),
        (
            "not-saved",
            PanelState {
                save: Step::Failed(full),
                ..good.clone()
            },
        ),
        ("text", text),
        ("key-taken", PanelState::key_problem(&binding, false)),
        ("key-snipping-tool", PanelState::key_problem(&binding, true)),
    ];
    let fonts = Fonts::default();
    for dark in [false, true] {
        let p = palette(dark);
        // One sheet per theme, on the desktop colour, at 150% to judge the details.
        let scale = 1.5;
        let drawn: Vec<_> = states
            .iter()
            .enumerate()
            .map(|(i, (_, state))| {
                let hover = (i == 0).then_some(1);
                let focus = (i == 2).then_some(0);
                let attention = Attention { hover, focus };
                panel::draw(state, Available::ALL, attention, &fonts, p, scale).pixmap
            })
            .collect();
        let gap = 24;
        let width = drawn[0].width() * 2 + 3 * gap;
        let row = |i: usize| {
            drawn[i]
                .height()
                .max(drawn.get(i + 1).map_or(0, |d| d.height()))
        };
        let height = (0..drawn.len())
            .step_by(2)
            .map(|i| row(i) + gap)
            .sum::<u32>()
            + gap;
        let mut sheet = vec![0x5B_82_96u32; (width * height) as usize];
        let mut target = Target {
            pixels: &mut sheet,
            width,
            height,
        };
        let (whole, mut y) = (target.bounds(), gap);
        for (i, pixmap) in drawn.iter().enumerate() {
            let x = gap + (i as u32 % 2) * (pixmap.width() + gap);
            let sprite = crate::blit::Sprite {
                x: x as i32,
                y: y as i32,
                pixmap: pixmap.clone(),
            };
            target.sprite(&sprite, whole);
            if i % 2 == 1 {
                y += row(i - 1) + gap;
            }
        }
        let rgba = sheet
            .iter()
            .flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8, 255]);
        let theme = if dark { "dark" } else { "light" };
        save(&format!("panel-{theme}.png"), width, height, rgba.collect())?;
    }
    Ok(())
}
