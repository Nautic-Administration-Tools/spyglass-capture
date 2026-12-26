use super::*;
use crate::ai::samples::*;
use crate::testing::World;
use egui_kittest::kittest::Queryable;
use spyglass_core::ai::State;

fn asking(file: std::path::PathBuf, want: Want) -> Alone {
    let mut requester = Requester::default();
    let mut asked = false;
    alone((640.0, 520.0), move |ui, services| {
        let ctx = ui.ctx().clone();
        if !std::mem::replace(&mut asked, true) {
            requester.ask(&ctx, services, vec![job(&file, want)]);
        }
        requester.show(&ctx, services);
    })
}

#[test]
fn a_first_transcript_asks_shows_progress_and_can_be_stopped() {
    let world = World::new();
    let file = capture(&world, "Harbour meeting");
    let page = || asking(file.clone(), Want::Transcript);
    let mut stage = world.open(page());
    stage.wait_for("Download and transcribe");
    assert!(stage.has("Licence:") && stage.has("disk space"));
    pictures(&world, "download-offer", page, |s| {
        s.wait_for("Download and transcribe")
    });
    in_view(&world, &file);
    stage.click("Choose another model");
    stage.wait_for("Choose a speech model");
    stage.shot("download-models");
    stage.click("Back");
    stage.click("Download and transcribe");
    stage.wait_for("Continue in the background");
    let folder = world.services.paths.ai();
    stage.until("agreed", |_| Part::Parakeet.is_agreed(&folder));
    assert!(world.ai.started.load(std::sync::atomic::Ordering::SeqCst) > 0);
    let status = spyglass_core::ai::Status {
        beat_ms: crate::ai::samples::now(),
        download: Some((Part::Parakeet, 250_000_000, 670_000_000)),
        ..Default::default()
    };
    queue(&world).set_status(&status).unwrap();
    stage.wait_for("Downloading Parakeet");
    stage.shot("download-loading");
    stage.click("Stop the download");
    stage.until("stopped", |_| queue(&world).list(State::Waiting).is_empty());
    assert!(!Part::Parakeet.is_agreed(&folder));
}

/// Every answer can be read and clicked in the smallest window, in each step.
fn in_view(world: &World, file: &std::path::Path) {
    let tiny = crate::testing::views()[3];
    let page = || asking(file.to_path_buf(), Want::Transcript);
    let mut stage = world.open_as(page(), tiny.0);
    let window = eframe::egui::Rect::from_min_size(Default::default(), tiny.0.size.unwrap());
    let mut look = |first: &str, names: &[&str], open: &str| {
        stage.wait_for(first);
        stage.settle();
        for name in names {
            let rect = stage.h.get_by_label(name).rect();
            assert!(window.shrink(8.0).contains_rect(rect), "{name} {rect:?}");
        }
        stage.shot(&format!(
            "download-{}-tiny",
            first.to_lowercase().replace(' ', "-")
        ));
        if !open.is_empty() {
            stage.click(open);
        }
    };
    let offer = ["Download and transcribe", "Not now", "Choose another model"];
    look("Download needed", &offer, "Choose another model");
    look("Choose a speech model", &["Back"], "Back");
    look("Download needed", &offer, "Download and transcribe");
    let loading = ["Continue in the background", "Stop the download"];
    look("Starting the download", &loading, "Stop the download");
}

#[test]
fn a_download_that_does_not_start_says_so_and_can_be_tried_again() {
    let world = World::new();
    let file = capture(&world, "Harbour meeting");
    world
        .ai
        .cannot_start
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let mut stage = world.open(asking(file, Want::Transcript));
    stage.click("Download and transcribe");
    stage.wait_for("could not be started. Your request is kept.");
    world
        .ai
        .cannot_start
        .store(false, std::sync::atomic::Ordering::SeqCst);
    stage.click("Try again");
    stage.until("no trouble", |s| !s.has("could not be started"));
    assert_eq!(queue(&world).list(State::Waiting).len(), 1);
}

#[test]
fn another_model_takes_the_place_of_the_first() {
    let world = World::new();
    let file = capture(&world, "Harbour meeting");
    let mut stage = world.open(asking(file, Want::Transcript));
    stage.click("Choose another model");
    stage.wait_for("Choose a speech model");
    let model = SpeechModel::WhisperSmall;
    let label = format!(
        "{}  ·  {}",
        model.label(),
        ai::size(Part::WhisperSmall.bytes())
    );
    stage.click(&label);
    stage.wait_for("Download needed");
    let waiting = queue(&world).list(State::Waiting);
    assert_eq!(waiting.len(), 1);
    assert_eq!(waiting[0].work.speech_model, Some(model));
    assert_eq!(world.services.settings.get().ai.speech_model, model);
}
