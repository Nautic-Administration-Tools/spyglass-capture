use super::*;
use crate::testing::{hidden, planner, views, wants_shots, Stage, World, NOW};
use eframe::egui::{self, vec2, Event, MouseWheelSource, MouseWheelUnit, TouchPhase, Vec2};
use egui_kittest::kittest::Queryable;
use spyglass_core::history::{History, NewEntry, Query};

fn filled() -> (World, PathBuf, PathBuf) {
    let world = World::new();
    let older = world.capture("Harbour chart", &planner(60));
    world.leave(&older, 20, "Harbour chart");
    let newer = world.capture("Tide table", &planner(0));
    world.leave(&newer, 0, "Tide table");
    (world, newer, older)
}

fn add(world: &World, file: &Path, title: &str, minutes_ago: i64, kind: Kind) {
    let history = History::open(&world.services.paths.history_file()).unwrap();
    let entry = NewEntry {
        path: file.into(),
        time_ms: NOW - minutes_ago * 60_000,
        kind,
        width: 800,
        height: 450,
        app: "Planner".into(),
        window_title: title.into(),
    };
    history.add(&entry).unwrap();
}

fn ready(stage: &mut Stage) {
    stage.wait_for("Copy the picture");
    stage.settle();
}

fn draw_box(stage: &mut Stage) {
    stage.until("a box", |s| {
        s.key(Modifiers::NONE, Key::B);
        s.key(Modifiers::NONE, Key::Enter);
        s.has("Duplicate")
    });
}

fn tile(stage: &mut Stage, name: &str) {
    let spoken = format!("Recent capture: {name},");
    stage.wait_for(&spoken);
    stage.settle();
    let node = stage.h.query_all_by_label_contains(&spoken).next().unwrap();
    node.click();
    stage.steps(4);
}

/// Whether the tile of this capture is the marked one.
fn is_current(stage: &Stage, name: &str) -> bool {
    use egui_kittest::kittest::NodeT;
    let spoken = format!("Recent capture: {name},");
    let mut all = stage.h.query_all_by_label_contains(&spoken);
    all.any(|n| n.accesskit_node().toggled() == Some(egui::accesskit::Toggled::True))
}

fn saved(world: &World, file: &Path) -> (usize, bool) {
    let edit = world.services.library.open(file).unwrap();
    (edit.document.annotations.len(), edit.is_unfinished())
}

#[test]
fn a_tile_opens_in_this_window_and_what_was_drawn_is_saved_first() {
    let (world, newer, older) = filled();
    let mut stage = world.open(Workspace::edit(newer.clone()));
    ready(&mut stage);
    stage.until("marked", |s| is_current(s, "Tide table"));
    draw_box(&mut stage);
    tile(&mut stage, "Harbour chart");
    stage.until("the other one", |s| is_current(s, "Harbour chart"));
    assert_eq!(saved(&world, &newer), (1, false));
    assert_eq!(saved(&world, &older).0, 0);
    ready(&mut stage);
    assert!(stage.has("Harbour chart.png"));
    assert!(stage.wishes().iter().all(|w| matches!(w, Wish::Opened(_))));
}

#[test]
fn a_capture_that_cannot_be_saved_stays_and_says_so() {
    let (world, newer, _) = filled();
    let mut stage = world.open(Workspace::edit(newer));
    ready(&mut stage);
    let edits = world.services.paths.edits();
    let _ = std::fs::remove_dir_all(&edits);
    std::fs::write(&edits, "x").unwrap();
    draw_box(&mut stage);
    tile(&mut stage, "Harbour chart");
    stage.wait_for("Your edits are not saved yet");
    assert!(stage.has("Tide table.png") && !is_current(&stage, "Harbour chart"));
    stage.click("Keep editing");
    stage.settle();
    assert!(stage.has("Tide table.png") && !stage.has("not saved yet"));

    tile(&mut stage, "Harbour chart");
    stage.wait_for("Your edits are not saved yet");
    std::fs::remove_file(&edits).unwrap();
    stage.click("Try again");
    stage.until("the other one", |s| is_current(s, "Harbour chart"));
    assert!(!stage.wishes().iter().any(|w| matches!(w, Wish::Close)));
}

#[test]
fn without_a_capture_the_canvas_is_empty_and_the_history_is_below() {
    let world = World::new();
    let mut stage = world.open(Workspace::empty());
    stage.wait_for("You can also drop a picture here.");
    stage.settle();
    assert!(stage.has("Take a new capture") && stage.has("Open file"));
    // Until the history is read, it may still have captures.
    stage.until("no captures", |s| {
        !s.has("Or choose one below.") && !s.has("Recent captures")
    });

    let (world, ..) = filled();
    let mut stage = world.open(Workspace::empty());
    stage.wait_for("Recent capture: Tide table");
    assert!(stage.has("Or choose one below."));
    tile(&mut stage, "Tide table");
    ready(&mut stage);
    assert!(stage.has("Tide table.png"));
}

#[test]
fn a_dropped_or_chosen_file_is_opened_as_a_capture_and_stays_as_it_was() {
    #[derive(Debug)]
    struct Dropped(PathBuf);
    impl egui::DroppedFile for Dropped {
        fn path(&self) -> &Path {
            &self.0
        }
        fn bytes(&self) -> Result<Vec<u8>, String> {
            std::fs::read(&self.0).map_err(|e| e.to_string())
        }
    }
    let world = World::new();
    let outside = world.folder.path().join("Quay plan.bmp");
    let mut bytes = std::io::Cursor::new(Vec::new());
    let picture = planner(3);
    let (w, h) = (picture.width(), picture.height());
    image::RgbaImage::from_raw(w, h, picture.pixels().to_vec())
        .unwrap()
        .write_to(&mut bytes, image::ImageFormat::Bmp)
        .unwrap();
    let bytes = bytes.into_inner();
    std::fs::write(&outside, &bytes).unwrap();

    let mut stage = world.open(Workspace::empty());
    stage.settle();
    let dropped = Arc::new(Dropped(outside.clone()));
    stage.h.input_mut().dropped_files.push(dropped);
    ready(&mut stage);
    let copy = world.folder.path().join("captures").join("Quay plan.png");
    assert!(stage.has("Quay plan.png") && copy.exists());
    draw_box(&mut stage);
    stage.settle();
    assert_eq!(std::fs::read(&outside).unwrap(), bytes);

    let chosen = world.folder.path().join("Berths.png");
    let png = spyglass_render::encode(&planner(9), spyglass_render::Format::PngFast).unwrap();
    std::fs::write(&chosen, &png).unwrap();
    *world.desktop.file.lock().unwrap() = Some(chosen.clone());
    stage.key(Modifiers::COMMAND, Key::O);
    stage.until("the chosen one", |s| s.has("Berths.png"));
    assert_eq!(std::fs::read(&chosen).unwrap(), png);
    assert_eq!(saved(&world, &copy), (1, false), "saved before the switch");
    let history = History::open(&world.services.paths.history_file()).unwrap();
    assert_eq!(history.page(&Query::default(), 0, 9).unwrap().total, 2);
}

#[test]
fn a_copied_picture_can_be_pasted_as_a_new_capture() {
    let world = World::new();
    let mut stage = world.open(Workspace::empty());
    stage.settle();
    *world.clipboard.image.lock().unwrap() = Some(planner(5));
    stage.h.event(Event::Paste("x".into()));
    ready(&mut stage);
    assert!(stage.has("Pasted picture.png"));
}

/// A video and a sound recording, both older than the two pictures.
fn recordings(world: &World) -> (PathBuf, PathBuf) {
    let folder = world.folder.path().join("captures");
    let (video, audio) = (folder.join("Tour.mp4"), folder.join("Call.m4a"));
    std::fs::write(&video, "no real video").unwrap();
    std::fs::write(&audio, "no real sound").unwrap();
    add(world, &video, "Harbour tour", 30, Kind::Video);
    add(world, &audio, "Weekly call", 40, Kind::Audio);
    (video, audio)
}

fn recording(stage: &mut Stage, what: &str, name: &str) {
    let spoken = format!("Recent {what}: {name},");
    stage.wait_for(&spoken);
    stage.settle();
    let node = stage.h.query_all_by_label_contains(&spoken).next().unwrap();
    node.click();
    stage.until("shown", |s| s.has("Show in folder"));
}

#[test]
fn a_video_or_recording_takes_the_place_of_the_picture_and_edits_are_saved_first() {
    let (world, newer, _) = filled();
    let (video, _) = recordings(&world);
    let mut stage = world.open(Workspace::edit(newer.clone()));
    ready(&mut stage);
    draw_box(&mut stage);
    recording(&mut stage, "video", "Harbour tour");
    assert_eq!(saved(&world, &newer), (1, false));
    assert!(!stage.has("Copy the picture") && !stage.has("Tide table.png"));
    assert!(stage.has("Play") && stage.has("Copy file") && stage.has("Video  ·"));
    assert!(stage.has("History") && stage.has("Open file") && stage.has("New capture"));
    assert!(
        world.desktop.opened.lock().unwrap().is_empty(),
        "only Play opens it"
    );
    assert_eq!(
        stage.h.state().page.title(),
        "Harbour tour - Spyglass Capture"
    );
    stage.click("Play");
    stage.until("the player", |_| {
        !world.desktop.opened.lock().unwrap().is_empty()
    });
    assert_eq!(*world.desktop.opened.lock().unwrap(), [video]);

    // Straight on to the next one, by the keyboard. The shown one is where Tab arrives.
    tile_focus(&mut stage, "Harbour tour");
    stage.key(Modifiers::NONE, Key::ArrowRight);
    stage.key(Modifiers::NONE, Key::Enter);
    stage.until("the recording", |s| s.has("Audio recording  \u{b7}"));
    assert_eq!(
        stage.h.state().page.title(),
        "Weekly call - Spyglass Capture"
    );
}

#[test]
fn a_recording_gives_way_to_a_picture_again() {
    let (world, newer, _) = filled();
    let (_, audio) = recordings(&world);
    let mut stage = world.open(Workspace::edit(newer));
    ready(&mut stage);
    recording(&mut stage, "audio recording", "Weekly call");
    stage.click("Copy file");
    stage.wait_for("The file is copied.");
    let copied = world.clipboard.text.lock().unwrap().clone();
    assert_eq!(copied, Some(audio.display().to_string()));
    tile(&mut stage, "Harbour chart");
    ready(&mut stage);
    assert!(stage.has("Harbour chart.png") && !stage.has("Show in folder"));
}

#[test]
fn the_filter_of_the_strip_finds_rare_kinds_and_keeps_what_is_open() {
    let (world, newer, _) = filled();
    // More than one part of newer pictures lies before the recording.
    let audio = world.folder.path().join("captures").join("Call.m4a");
    std::fs::write(&audio, "no real sound").unwrap();
    for i in 0..150 {
        add(&world, &newer, &format!("Number {i}"), i + 30, Kind::Image);
    }
    add(&world, &audio, "Weekly call", 10_000, Kind::Audio);
    let mut stage = world.open(Workspace::edit(newer));
    ready(&mut stage);
    stage.click("Show: Audio");
    stage.wait_for("Recent audio recording: Weekly call");
    assert!(!stage.has("Recent capture: ") && stage.has("Tide table.png"));
    stage.click("Show: Videos");
    stage.wait_for("No videos yet. Choose All to see the rest.");
    assert!(stage.has("Tide table.png") && stage.has("Recent captures"));
    stage.click("Show: All");
    stage.until("marked again", |s| is_current(s, "Tide table"));
}

#[test]
fn search_in_the_editor_finds_names_tags_and_text_and_enter_opens_the_first() {
    use crate::ai::samples::*;
    let (world, newer, _) = filled();
    read(&world, &newer, |r| {
        r.found.tags = vec!["flood".into()];
        r.corrected = None;
    });
    let mut stage = world.open(Workspace::edit(newer));
    ready(&mut stage);
    let shown = |s: &Stage, name: &str| s.has(&format!("Recent capture: {name},"));
    stage.until("both", |s| {
        shown(s, "Tide table") && shown(s, "Harbour chart")
    });
    // Ctrl+F also brings back the strip.
    stage.click("Hide recent captures");
    stage.key(Modifiers::COMMAND, Key::F);
    stage.steps(3);
    stage.type_in("Search captures", "flood");
    stage.until("the tag", |s| {
        shown(s, "Tide table") && !shown(s, "Harbour chart")
    });
    stage.key(Modifiers::NONE, Key::Escape);
    stage.until("all again", |s| shown(s, "Harbour chart"));
    stage.type_in("Search captures", "zebra");
    stage.wait_for("Nothing found. Try fewer or shorter words.");
    assert!(stage.has("Copy the picture"), "the open capture stays");
    stage.key(Modifiers::NONE, Key::Escape);
    stage.type_in("Search captures", "harbour ch");
    stage.until("one", |s| {
        shown(s, "Harbour chart") && !shown(s, "Tide table")
    });
    stage.key(Modifiers::NONE, Key::Enter);
    stage.until("it is open", |s| is_current(s, "Harbour chart"));
    // Letters in the field are no tools of the editor.
    ready(&mut stage);
    assert!(stage.has("Nothing selected"));
}

#[test]
fn an_older_capture_is_in_view_and_the_strip_goes_on_to_the_end() {
    let world = World::new();
    let file = world.capture("shared", &planner(0));
    let old = world.capture("Old one", &planner(1));
    for i in 0..400 {
        add(&world, &file, &format!("Number {i}"), i + 1, Kind::Image);
    }
    add(&world, &old, "The old one", 300, Kind::Image);
    let mut stage = world.open(Workspace::edit(old));
    ready(&mut stage);
    stage.until("in view", |s| is_current(s, "The old one"));
    let tiles = stage
        .h
        .query_all_by_label_contains("Recent capture")
        .count();
    assert!(tiles < 20, "{tiles} drawn");

    // End goes to the last one, which is past the first part that was loaded.
    tile_focus(&mut stage, "The old one");
    stage.key(Modifiers::NONE, Key::End);
    stage.wait_for("Recent capture: Number 399,");
    stage.key(Modifiers::NONE, Key::Home);
    stage.wait_for("Recent capture: Number 0,");
}

fn tile_focus(stage: &mut Stage, name: &str) {
    let spoken = format!("{name}, ");
    stage.wait_for(&spoken);
    stage
        .h
        .query_all_by_label_contains(&spoken)
        .next()
        .unwrap()
        .focus();
    stage.steps(4);
}

#[test]
fn the_wheel_scrolls_the_strip_sideways() {
    let world = World::new();
    let file = world.capture("shared", &planner(0));
    for i in 0..300 {
        add(&world, &file, &format!("Number {i}"), i, Kind::Image);
    }
    let mut stage = world.open(Workspace::empty());
    stage.wait_for("Recent capture: Number 0,");
    stage.settle();
    let over = stage.h.query_all_by_label_contains("Number 0,").next();
    let over = over.unwrap().rect().center();
    stage.h.event(Event::PointerMoved(over));
    stage.steps(2);
    stage.h.event(Event::MouseWheel {
        unit: MouseWheelUnit::Point,
        source: MouseWheelSource::Wheel,
        delta: Vec2::new(0.0, -20_000.0),
        phase: TouchPhase::Move,
        modifiers: Modifiers::NONE,
    });
    stage.until("further on", |s| {
        !s.has("Recent capture: Number 0,") && s.has("Recent capture: Number 1")
    });
    stage.wait_for("Recent capture: Number 17");

    // A new capture comes in at the start. What is in view stays in view.
    stage.settle();
    let seen = |s: &Stage| -> Vec<String> {
        use egui_kittest::kittest::NodeT;
        let all = s.h.query_all_by_label_contains("Recent capture");
        all.filter_map(|n| n.accesskit_node().label()).collect()
    };
    let before = seen(&stage);
    let new = world.capture("Harbour new", &planner(9));
    world.leave(&new, 0, "Harbour new");
    let inbox = spyglass_core::inbox::Inbox::new(world.services.paths.inbox());
    stage.until("taken in", |_| inbox.waiting().is_empty());
    stage.settle();
    assert_eq!(seen(&stage), before);
}

#[test]
fn right_click_on_a_tile_copies_shows_and_deletes() {
    let (world, newer, older) = filled();
    let mut stage = world.open(Workspace::edit(newer));
    ready(&mut stage);
    // Tab reaches one tile, and the arrows go on from there.
    tile_focus(&mut stage, "Tide table");
    stage.key(Modifiers::NONE, Key::ArrowRight);
    stage.key(Modifiers::SHIFT, Key::F10);
    stage.key(Modifiers::NONE, Key::Enter);
    stage.wait_for("Copied.");
    assert_eq!(
        world.clipboard.image.lock().unwrap().take(),
        Some(planner(60))
    );
    // The chosen one is where Tab comes back to.
    let menu = |stage: &mut Stage| {
        tile_focus(stage, "Harbour chart");
        stage.key(Modifiers::SHIFT, Key::F10);
    };
    menu(&mut stage);
    stage.click("Show file");
    stage.until("shown", |_| !world.shown().is_empty());
    menu(&mut stage);
    stage.click("Delete");
    stage.click("Move to the recycle bin");
    stage.until("gone", |s| !s.has("Recent capture: Harbour chart"));
    assert_eq!(*world.desktop.recycled.lock().unwrap(), [older]);
    assert!(stage.has("Tide table.png"));
}

#[test]
fn history_is_a_window_of_its_own() {
    let (world, newer, _) = filled();
    let mut stage = world.open(Workspace::edit(newer));
    ready(&mut stage);
    stage.click("Settings");
    stage.click("History");
    let wishes = stage.wishes();
    assert!(wishes
        .iter()
        .any(|w| matches!(w, Wish::Open(View::History))));
}

#[test]
fn pictures_of_the_editor_window() {
    if !wants_shots() {
        return;
    }
    let all = views();
    let small = crate::testing::View {
        size: Some(vec2(900.0, 600.0)),
        ..Default::default()
    };
    for (view, end) in [all[0], all[1], (small, "900x600"), all[2], all[3]] {
        let world = World::new();
        let mut stage = world.open_as(Workspace::empty(), view);
        stage.wait_for("drop a picture");
        stage.settle();
        stage.shot(&format!("new-empty-{end}"));
        let titles = [
            "Tide table",
            "Harbour chart",
            "Crew list",
            "Weather",
            "Map of the quay",
            "Lights",
            "Radio plan",
            "Visitors",
            "Costs",
            "Berths",
            "Ferries",
            "Moorings",
        ];
        let mut first = None;
        for (i, title) in titles.iter().enumerate() {
            let file = world.capture(title, &planner(i as u8 * 20));
            world.leave(&file, i as i64 * 7, title);
            first.get_or_insert(file);
        }
        let video = world.folder.path().join("captures").join("Tour.mp4");
        std::fs::write(&video, "x").unwrap();
        add(&world, &video, "Harbour tour", 30, Kind::Video);
        let mut stage = world.open_as(Workspace::empty(), view);
        stage.wait_for("Or choose one below");
        // A very low window has no strip.
        stage.settle();
        if stage.has("Recent video: Harbour tour") {
            recording(&mut stage, "video", "Harbour tour");
            stage.settle();
            stage.shot(&format!("new-editor-video-{end}"));
        }
        if stage.has("Search captures") {
            stage.type_in("Search captures", "harbour");
            stage.settle();
            stage.settle();
            stage.shot(&format!("new-search-{end}"));
            stage.key(Modifiers::NONE, Key::Escape);
        }
        if stage.has("Show: Audio") {
            stage.click("Show: Audio");
            stage.settle();
            stage.shot(&format!("new-filter-nothing-{end}"));
        }
        let file = first.unwrap();
        let mut stage = world.open_as(Workspace::empty(), view);
        stage.wait_for("Or choose one below");
        stage.settle();
        stage.shot(&format!("new-choose-{end}"));
        let mut edit = world.services.library.open(&file).unwrap();
        edit.document = hidden();
        world.services.library.finish(&edit).unwrap();
        let mut stage = world.open_as(Workspace::edit(file), view);
        ready(&mut stage);
        stage.key(Modifiers::NONE, Key::B);
        stage.key(Modifiers::NONE, Key::Enter);
        stage.settle();
        stage.settle();
        stage.shot(&format!("new-editor-{end}"));
        if stage.has("Properties") {
            stage.click("Properties");
            stage.settle();
            stage.shot(&format!("new-editor-properties-{end}"));
        }
        if stage.has("Recent capture: Harbour chart") {
            let tile = stage.h.query_all_by_label_contains("Harbour chart").next();
            tile.unwrap().click_secondary();
            stage.settle();
            stage.shot(&format!("new-strip-menu-{end}"));
        }
        let mut stage = world.open_as(crate::history::HistoryPage::default(), view);
        stage.wait_for("Tide table");
        stage.settle();
        stage.shot(&format!("new-history-window-{end}"));
    }
}

#[test]
fn text_and_tags_stand_beside_the_picture_and_a_line_shows_the_work() {
    use crate::ai::samples::*;
    let (world, newer, older) = filled();
    read(&world, &newer, |_| {});
    queue(&world)
        .add(job(&older, spyglass_core::ai::Want::Describe))
        .unwrap();
    let file = newer.clone();
    let page = move || Workspace::edit(file.clone());
    let mut stage = world.open(page());
    ready(&mut stage);
    stage.wait_for("Open background work");
    stage.click("Text and tags");
    stage.wait_for("Looks right");
    pictures(&world, "editor-text", &page, |s| {
        ready(s);
        s.click("Text and tags");
        s.wait_for("Looks right");
    });
    stage.click("Open background work");
    assert!(stage
        .wishes()
        .iter()
        .any(|w| matches!(w, Wish::Open(View::Work))));
    stage.click("Hide text and tags");
    stage.until("closed", |s| !s.has("Looks right"));
}

#[test]
fn text_and_tags_take_the_place_of_the_properties_until_something_is_drawn() {
    use crate::ai::samples::*;
    let (world, newer, _) = filled();
    read(&world, &newer, |_| {});
    let mut stage = world.open(Workspace::edit(newer.clone()));
    ready(&mut stage);
    assert!(stage.has("Nothing selected"));
    stage.click("Text and tags");
    stage.wait_for("Looks right");
    stage.settle();
    assert!(!stage.has("Nothing selected"));
    // The two are tabs of one side bar.
    stage.click("Properties");
    stage.wait_for("Nothing selected");
    assert!(!stage.has("Looks right"));
    stage.click("Text and tags");
    stage.wait_for("Looks right");
    stage.settle();
    // Every button of the tool row is left of the panel.
    let left = stage.h.get_by_label("Hide text and tags").rect().left() - 200.0;
    for name in ["History", "More shapes", "Undo", "Redo"] {
        use egui_kittest::kittest::NodeT;
        let mut all = stage.h.query_all_by_label(name);
        let button = all.find(|n| n.accesskit_node().role() == egui::accesskit::Role::Button);
        let rect = button.unwrap().rect();
        assert!(rect.right() < left, "{name} {rect:?} {left}");
    }
    stage.type_in("Title", " of Friday");
    stage.click("Arrow");
    stage.until("the properties", |s| !s.has("Looks right"));
    assert!(stage.has("Settings: arrow"));
    let title = |world: &World| store(world).of(&newer).unwrap().shown().title.clone();
    assert!(title(&world).ends_with("of Friday"));

    // A shape brings them back as well.
    draw_box(&mut stage);
    stage.key(Modifiers::NONE, Key::V);
    stage.click("Text and tags");
    stage.wait_for("Looks right");
    stage.settle();
    draw_box(&mut stage);
    stage.until("the shape", |s| !s.has("Looks right"));

    // In a small window the panel stands in the place of the picture, and what was drawn is safe.
    let view = views()[3].0;
    let mut stage = world.open_as(Workspace::edit(newer.clone()), view);
    ready(&mut stage);
    let before = saved(&world, &newer).0;
    stage.key(Modifiers::NONE, Key::B);
    stage.key(Modifiers::NONE, Key::Enter);
    stage.click("Text and tags");
    stage.wait_for("Looks right");
    assert!(!stage.has("Copy the picture"));
    stage.until("saved", |_| saved(&world, &newer).0 == before + 1);
    stage.click("Hide text and tags");
    ready(&mut stage);
}
