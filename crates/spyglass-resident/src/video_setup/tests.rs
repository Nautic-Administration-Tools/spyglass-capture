use super::*;
use spyglass_core::{audio::AudioSource, settings::Settings, video::Camera};
use spyglass_ui_model::{
    flow::{VideoChoices, VideoTarget},
    palette::{DARK, LIGHT},
};

fn setup(change: impl FnOnce(&mut Settings), cameras: Option<Vec<Camera>>) -> VideoSetup {
    let mut settings = Settings::default();
    change(&mut settings);
    let target = VideoTarget {
        area: Rect::new(0, 0, 3840, 2160),
        ..VideoTarget::default()
    };
    let mut setup = VideoSetup::new(target, VideoChoices::from(&settings));
    if let Some(cameras) = cameras {
        setup.found(cameras);
    }
    setup
}

fn cameras() -> Option<Vec<Camera>> {
    let camera = |id: &str| Camera {
        id: id.into(),
        name: "Integrated Camera with a very long name from its maker (0bda:5634)".into(),
    };
    Some(vec![camera("a"), camera("b")])
}

fn many_sources(s: &mut Settings) {
    s.video.webcam.on = true;
    s.video_countdown = 7;
    s.video_sounds = (0..12)
        .map(|i| AudioSource::App {
            program: format!("{i}.exe"),
            name: format!("A meeting program number {i}"),
        })
        .collect();
}

fn states() -> Vec<VideoSetup> {
    vec![
        setup(|_| {}, None),
        setup(|_| {}, Some(Vec::new())),
        setup(|_| {}, cameras()),
        setup(|s| s.video.webcam.on = true, cameras()),
        setup(many_sources, cameras()),
    ]
}

#[test]
fn every_state_fits_and_no_control_covers_another() {
    let fonts = Fonts::default();
    for state in states() {
        for (p, scale) in [(&LIGHT, 1.0), (&DARK, 2.0)] {
            let (pixmap, controls) = draw(&state, None, None, &fonts, p, scale);
            let (width, height) = size(&state, &fonts);
            assert_eq!(pixmap.width(), (width * scale).round() as u32);
            assert_eq!(pixmap.height(), (height * scale).round() as u32);
            for (i, c) in controls.iter().enumerate() {
                let a = c.area;
                assert!(a.x >= 0.0 && a.right() <= width, "{}", c.name);
                assert!(a.y >= 0.0 && a.bottom() <= height, "{}", c.name);
                assert!(!c.name.is_empty());
                for other in &controls[i + 1..] {
                    let b = other.area;
                    let apart = a.right() <= b.x
                        || b.right() <= a.x
                        || a.bottom() <= b.y
                        || b.bottom() <= a.y;
                    assert!(apart, "{} and {}", c.name, other.name);
                }
            }
        }
        // 1366 by 768 at 150%, with the taskbar.
        let (width, height) = size(&state, &fonts);
        assert!(width * 1.5 <= 1366.0 && height * 1.5 <= 768.0 - 72.0);
    }
}

#[test]
fn the_transcript_switch_is_kept_in_the_settings() {
    let mut settings = Settings::default();
    let mut choices = VideoChoices::from(&settings);
    assert!(!choices.transcript);
    choices.transcript = true;
    choices.apply(&mut settings);
    assert!(settings.ai.transcribe_video);
    let (_, controls) = draw(
        &setup(|_| {}, None),
        None,
        None,
        &Fonts::default(),
        &LIGHT,
        1.0,
    );
    let found = controls.iter().any(|c| c.action == SetupAction::Transcript);
    assert!(found);
    if let Some(folder) = std::env::var_os("SPYGLASS_SHOTS") {
        let state = setup(|s| s.ai.transcribe_video = true, cameras());
        for (look, palette) in [("light", &LIGHT), ("dark", &DARK)] {
            let (pixmap, _) = draw(&state, None, None, &Fonts::default(), palette, 1.25);
            let name = format!("video-setup-{look}.png");
            pixmap
                .save_png(std::path::Path::new(&folder).join(name))
                .unwrap();
        }
    }
}

#[test]
fn many_sources_end_in_one_chip_for_the_rest() {
    let fonts = Fonts::default();
    let state = setup(many_sources, None);
    let (_, controls) = draw(&state, None, None, &fonts, &LIGHT, 1.0);
    assert!(controls
        .iter()
        .any(|c| matches!(c.action, SetupAction::SoundsFrom(_))));
}

#[test]
fn the_window_stays_in_the_free_part_of_the_screen() {
    let free = Rect::new(0, 0, 1366, 696);
    for area in [
        Rect::new(0, 0, 100, 100),
        Rect::new(1300, 690, 60, 6),
        Rect::new(0, 0, 1366, 768),
        Rect::new(400, 300, 200, 100),
    ] {
        let at = place(area, 1.5, free, 1050, 438);
        assert_eq!(at.intersect(&free), Some(at), "{area:?}");
    }
    let small = fitting_scale(free, 2.0, 700.0, 320.0);
    assert!(700.0 * small <= 1366.0 && 320.0 * small <= 696.0);
    assert_eq!(fitting_scale(free, 1.0, 700.0, 320.0), 1.0);
}

#[test]
fn the_keyboard_reaches_every_control() {
    let fonts = Fonts::default();
    let state = setup(|s| s.video.webcam.on = true, cameras());
    let (_, controls) = draw(&state, None, None, &fonts, &LIGHT, 1.0);
    let mut focus = Some(SetupAction::Record);
    let named = |k| Key::Named(k);
    let mut seen = Vec::new();
    for _ in 0..controls.len() {
        assert_eq!(
            key(&controls, &mut focus, &named(NamedKey::Tab), false),
            None
        );
        seen.push(focus.unwrap());
    }
    assert!(controls.iter().all(|c| seen.contains(&c.action)));
    assert_eq!(focus, Some(SetupAction::Record), "it goes round");
    key(&controls, &mut focus, &named(NamedKey::ArrowLeft), false);
    assert_eq!(focus, Some(SetupAction::Cancel));
    let enter = |focus: &mut _| key(&controls, focus, &named(NamedKey::Enter), false);
    assert_eq!(enter(&mut focus), Some(SetupAction::Cancel));
    focus = Some(SetupAction::Cursor);
    assert_eq!(enter(&mut focus), Some(SetupAction::Record));
    assert_eq!(
        key(&controls, &mut focus, &named(NamedKey::Space), false),
        Some(SetupAction::Cursor)
    );
    assert_eq!(
        key(&controls, &mut focus, &named(NamedKey::Escape), false),
        Some(SetupAction::Cancel)
    );
    key(&controls, &mut focus, &named(NamedKey::Tab), true);
    assert_ne!(focus, Some(SetupAction::Cursor));
}
