use super::*;
use crate::ai::samples::*;
use crate::testing::World;
use spyglass_core::ai::{Part, Progress, State, Status, Want};

/// One job of each kind.
fn busy() -> World {
    let world = World::new();
    let queue = queue(&world);
    let add = |name: &str, want| {
        let file = capture(&world, name);
        (queue.add(job(&file, want)).unwrap(), file)
    };
    let (done, _) = add("Crew list", Want::Text);
    let done = queue.claim(&done).unwrap().unwrap();
    queue.finish(done).unwrap();
    let (failed, _) = add("Old scan", Want::Text);
    let failed = queue.claim(&failed).unwrap().unwrap();
    queue.fail(failed, "The file is damaged").unwrap();
    let (running, file) = add("Harbour meeting", Want::Describe);
    queue.claim(&running).unwrap().unwrap();
    add("Tide table", Want::Text);
    let status = Status {
        beat_ms: crate::ai::samples::now(),
        running: Some(Progress {
            job: running,
            file,
            doing: "Describing".into(),
            thousandths: Some(420),
            seconds_left: Some(360),
        }),
        loaded: Some(("Qwen 3.5 4B".into(), 3_200_000_000)),
        ..Default::default()
    };
    queue.set_status(&status).unwrap();
    world
}

#[test]
fn the_page_shows_what_happens_and_pause_and_cancel_work() {
    let world = busy();
    let mut stage = world.open(WorkPage::default());
    stage.wait_for("Harbour meeting.png");
    for text in [
        "Waiting (1)",
        "Did not work",
        "The file is damaged.",
        "Done",
        "In memory",
    ] {
        stage.wait_for(text);
    }
    pictures(&world, "work", WorkPage::default, |s| {
        s.wait_for("Harbour meeting.png")
    });
    stage.click("Pause");
    stage.wait_for("The file that runs is finished first.");
    assert!(queue(&world).is_paused());
    stage.click("Continue");
    stage.until("continued", |_| !queue(&world).is_paused());
    stage.click("Cancel: Tide table.png");
    stage.until("cancelled", |_| {
        queue(&world).list(State::Waiting).is_empty()
    });
    stage.click("Try again: Old scan.png");
    stage.until("again", |_| queue(&world).list(State::Waiting).len() == 1);
}

#[test]
fn an_empty_page_says_so_and_a_needed_download_is_offered() {
    let world = World::new();
    let mut stage = world.open(WorkPage::default());
    stage.wait_for("Nothing to do");
    assert!(stage.has("Nothing is loaded."));
    pictures(&world, "work-empty", WorkPage::default, |s| {
        s.wait_for("Nothing to do")
    });

    let file = capture(&world, "Tide table");
    queue(&world).add(job(&file, Want::Describe)).unwrap();
    let status = Status {
        // Stays fresh while the pictures are made.
        beat_ms: crate::ai::samples::now() + 600_000,
        waiting_for: Some(spyglass_core::ai::Need::Download {
            parts: Part::OF_VISION.to_vec(),
            bytes: 3_000_000_000,
        }),
        download_problem: Some("The download stopped. Check the connection.".into()),
        ..Default::default()
    };
    queue(&world).set_status(&status).unwrap();
    stage.wait_for("Check the connection.");
    pictures(&world, "work-download", WorkPage::default, |s| {
        s.wait_for("Check the connection.")
    });
    stage.click("Download");
    stage.wait_for("Download needed");
}
