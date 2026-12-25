use super::*;
use crate::demo;
use egui_kittest::{kittest::Queryable, Harness};
use spyglass_ui_model::commands::Available;

struct State {
    home: Home,
    resident: Resident,
    action: Option<HomeAction>,
}

fn harness(resident: Resident) -> Harness<'static, State> {
    let state = State {
        home: Home::default(),
        resident,
        action: None,
    };
    let show = |ui: &mut Ui, s: &mut State| {
        if let Some(action) = s.home.show(ui, &s.resident) {
            s.action = Some(action);
        }
    };
    Harness::builder()
        .with_size(SIZE)
        .with_context_setup(theme::install)
        .build_ui_state(show, state)
}

#[test]
fn a_click_starts_a_capture_and_later_parts_have_no_button() {
    let mut h = harness(Resident::Running(demo::status()));
    assert!(h.query_by_label("Edit").is_none());
    h.get_by_label("Capture a window").click();
    h.run();
    assert_eq!(
        h.state().action,
        Some(HomeAction::Run(CommandId::CaptureWindow))
    );
}

#[test]
fn every_way_to_capture_fits_in_the_window() {
    let mut status = demo::status();
    status.available.record_video = true;
    status.available.record_audio = true;
    let h = harness(Resident::Running(status));
    let last = h.get_by_label("Show the last capture").rect();
    assert!(h.query_by_label("Record audio").is_some());
    assert!(last.bottom() < SIZE.y - 40.0, "{last:?}");
}

#[test]
fn the_first_start_shows_the_key_and_lets_the_user_try_it() {
    let mut h = harness(Resident::Running(demo::status()));
    h.state_mut().home = Home::first("D:\\Captures");
    h.run();
    assert!(h.query_by_label("Press Print Screen").is_some());
    assert!(h.query_by_label("Capture a window").is_none(), "one thing");
    h.get_by_label("Try it now").click();
    h.run();
    let try_it = Some(HomeAction::Run(CommandId::CaptureRegion));
    assert_eq!(h.state().action, try_it);
    h.get_by_label("Show all ways to capture").click();
    h.run();
    h.run();
    assert!(h.query_by_label("Capture a window").is_some());

    // With a taken key it must not ask for that key.
    let mut h = harness(Resident::Running(demo::status_with_taken_key()));
    h.state_mut().home = Home::first("D:\\Captures");
    h.run();
    assert!(h.query_by_label("Press Print Screen").is_none());
    assert!(h
        .query_by_label("Use Ctrl + Shift + Print Screen")
        .is_some());
    assert!(h.query_by_label("Try it now").is_some());
}

#[test]
fn a_problem_with_the_settings_is_no_good_news() {
    let problem = "The settings file cannot be read.";
    let status = Status {
        note: Some(problem.into()),
        available: Available::ALL,
        ..demo::status()
    };
    let mut h = harness(Resident::Running(status));
    h.state_mut().home.settings_problem = Some(problem.into());
    h.run();
    assert_eq!(h.query_all_by_label_contains(problem).count(), 1);
    assert!(h.query_by_label("Your settings are not in use").is_some());
}

#[test]
fn a_key_fix_that_failed_is_no_good_news() {
    let icon = |bad| {
        let status = Status {
            note: Some("That did not work.".into()),
            note_is_bad: bad,
            ..demo::status()
        };
        note_icon(&status)
    };
    assert_eq!((icon(false), icon(true)), (Icon::Check, Icon::Warning));
}

#[test]
fn everything_can_be_found_and_started_with_the_keyboard() {
    let all = Status {
        available: Available::ALL,
        ..demo::status()
    };
    let mut h = harness(Resident::Running(all));
    let field = h.get_by_label("Search all actions");
    field.focus();
    field.type_text("ocr");
    h.run();
    assert!(h.query_by_label("Capture a window").is_none());
    h.key_press(egui::Key::Enter);
    h.run();
    assert_eq!(
        h.state().action,
        Some(HomeAction::Run(CommandId::CaptureText))
    );
}

#[test]
fn a_taken_key_and_a_missing_resident_offer_a_way_out() {
    let mut h = harness(Resident::Running(demo::status_with_taken_key()));
    h.get_by_label("Use Ctrl + Shift + Print Screen").click();
    h.run();
    assert_eq!(
        h.state().action,
        Some(HomeAction::FixKeys(KeyFix::UseSpare))
    );
    let mut h = harness(Resident::Failed);
    assert!(h.query_by_label("Spyglass did not start").is_some());
    h.get_by_label("Try again").click();
    h.run();
    assert_eq!(h.state().action, Some(HomeAction::StartResident));
    let mut h = harness(Resident::Absent);
    assert!(
        h.query_by_label("Capture an area").is_none(),
        "it would do nothing"
    );
    h.get_by_label("Start Spyglass").click();
    h.run();
    assert_eq!(h.state().action, Some(HomeAction::StartResident));
}

#[test]
fn search_offers_only_the_one_of_pause_and_resume_that_does_something() {
    for paused in [false, true] {
        let mut status = demo::status();
        status.available.audio_now = true;
        status.audio = Some(spyglass_core::audio::AudioNow {
            started: true,
            paused,
            ..Default::default()
        });
        let mut h = harness(Resident::Running(status));
        h.state_mut().home = Home::searching("audio recording");
        h.run();
        let has = |label| h.query_by_label(label).is_some();
        assert_eq!(has("Pause the audio recording"), !paused);
        assert_eq!(has("Resume the audio recording"), paused);
    }
}

#[test]
fn a_recording_that_failed_is_told_on_home() {
    let status = Status {
        audio_problem: Some("The disk is full".into()),
        ..demo::status()
    };
    let h = harness(Resident::Running(status));
    assert!(h.query_by_label("The disk is full.").is_some());
}
