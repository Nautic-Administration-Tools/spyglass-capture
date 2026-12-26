use super::{windows::*, *};
use crate::{
    page::Wish,
    testing::{hidden, planner, views, wants_shots, World},
};
use egui_kittest::{kittest::Queryable, Harness};
use spyglass_core::library::Edit;

fn words(words: &[&str]) -> impl Iterator<Item = OsString> {
    let words: Vec<_> = words.iter().map(OsString::from).collect();
    words.into_iter()
}

#[test]
fn a_second_start_says_exactly_what_it_wants() {
    let file = "captures/Berth 9 – été.png";
    for line in [
        &["edit", file][..],
        &["settings", WITHOUT_PLUGINS],
        &[WITHOUT_PLUGINS],
        &[],
    ] {
        let request = Request::parse(words(line)).unwrap();
        let passed = Request::from_line(&request.to_line().unwrap());
        assert_eq!(passed, Some(request.clone()));
        assert_eq!(request.without_plugins, line.contains(&WITHOUT_PLUGINS));
    }
    assert_eq!(Request::from_line("nonsense"), None);
    assert!(Request::parse(words(&["edit"])).is_err());
}

#[test]
fn a_running_studio_opens_the_window_and_a_closed_door_accepts_nothing() {
    let world = World::new();
    let paths = &world.services.paths;
    let door = SharedDoor::default();
    let home = Request::parse(words(&[])).unwrap();
    let first = claim(paths, &home, &door).unwrap();
    assert!(first.is_some());
    let edit = Request::parse(words(&["edit", "a.png"])).unwrap();
    assert!(claim(paths, &edit, &SharedDoor::default())
        .unwrap()
        .is_none());
    assert_eq!(enter(&door).waiting, [edit]);
}

fn harness(windows: Windows) -> Harness<'static, Windows> {
    // Without a window system, egui shows the others inside the first one.
    Harness::builder()
        .with_size(egui::vec2(1200.0, 900.0))
        .allow_missing_glyphs()
        .with_context_setup(theme::install)
        .build_ui_state(
            |ui, windows: &mut Windows| {
                let ctx = ui.ctx().clone();
                windows.close_first(&ctx, false);
                windows.show(ui);
            },
            windows,
        )
}

fn until(h: &mut Harness<'_, Windows>, what: &str, done: impl Fn(&Harness<'_, Windows>) -> bool) {
    for _ in 0..1000 {
        h.run_steps(1);
        if done(h) {
            return;
        }
        std::thread::sleep(Duration::from_millis(4));
    }
    panic!("waited in vain for: {what}");
}

#[test]
fn windows_open_once_and_the_last_one_ends_the_studio() {
    let world = World::new();
    let home = page(View::Home);
    let windows = Windows::new(world.services.clone(), Arc::default(), home);
    let mut h = harness(windows);
    let ctx = h.ctx.clone();
    h.state_mut().open(&ctx, View::Settings);
    h.state_mut().open(&ctx, View::Settings);
    h.run_steps(3);
    assert_eq!(h.state().count(), 2);
    assert!(h.query_by_label("Search all settings").is_some());
    // The first window goes, and the other one stays.
    h.state_mut().close_first(&ctx, true);
    until(&mut h, "the first window", |h| !h.state().has_first());
    assert_eq!(h.state().count(), 1);
    h.run_steps(2);
    assert!(h.query_by_label("Search all settings").is_some());
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::W);
    until(&mut h, "Ctrl+W to close it", |h| h.state().is_empty());
    h.state_mut().open(&ctx, View::Settings);
    h.run_steps(2);
    h.state_mut().wish(Wish::Quit);
    until(&mut h, "the last window", |h| h.state().is_empty());
}

fn left_open(world: &World, name: &str) -> Edit {
    let file = world.capture(name, &planner(0));
    let mut edit = world.services.library.open(&file).unwrap();
    edit.document = hidden();
    world.services.library.autosave(&edit).unwrap();
    edit
}

#[test]
fn unfinished_edits_are_offered_once() {
    let world = World::new();
    left_open(&world, "Berths");
    let gone = left_open(&world, "Gone");
    std::fs::remove_file(gone.original()).unwrap();
    let offer = Offer::find(&world.services);
    let unfinished = Arc::new(Unfinished::default());
    unfinished.set(offer.without(&View::Home));
    let windows = Windows::new(world.services.clone(), unfinished, page(View::Home));
    let mut h = harness(windows);
    h.run_steps(3);
    assert!(h.query_by_label("You were editing “Berths”").is_some());
    h.get_by_label("Not now").click();
    h.run_steps(4);
    assert!(h.query_by_label("Not now").is_none());
    world.services.saver.flush();
    let again = Offer::find(&world.services);
    assert!(again.is_empty(), "the next start does not ask");
    // The edits are still there for whoever opens the capture.
    let file = world.folder.path().join("captures").join("Berths.png");
    assert_eq!(
        world.services.library.open(&file).unwrap().document,
        hidden()
    );

    left_open(&world, "Second");
    let offer = Offer::find(&world.services);
    let file = world.folder.path().join("captures").join("Second.png");
    assert!(
        offer.without(&View::Edit(file)).is_empty(),
        "it opens anyway"
    );
}

/// The message stays while the user opens the capture in another way, and edits it further.
#[test]
fn an_old_offer_never_replaces_newer_edits() {
    let world = World::new();
    let old = left_open(&world, "Berths");
    let file = old.original().to_path_buf();
    let unfinished = Arc::new(Unfinished::default());
    unfinished.set(Offer::find(&world.services));
    let windows = Windows::new(world.services.clone(), unfinished, page(View::Home));
    let mut h = harness(windows);
    h.run_steps(3);
    let ctx = h.ctx.clone();
    h.state_mut().open(&ctx, View::Edit(file.clone()));
    until(&mut h, "the editor", |h| {
        h.query_by_label("Copy the picture").is_some()
    });
    // As the editor does it.
    let mut newer = world.services.library.open(&file).unwrap();
    newer.document.crop = Some(spyglass_core::Rect::new(0, 0, 50, 50));
    world.services.saver.finished(newer.clone());
    world.services.saver.flush();
    if let Some(no) = h.query_by_label("Not now") {
        no.click();
    }
    h.run_steps(4);
    world.services.saver.flush();
    let kept = world.services.library.open(&file).unwrap();
    assert_eq!(kept.document, newer.document);
}

/// Two editors of one capture would replace each other's edits.
#[test]
fn another_spelling_of_a_file_is_the_same_capture() {
    let world = World::new();
    let file = left_open(&world, "Berths").original().to_path_buf();
    let other = file.parent().unwrap().join(".").join("Berths.png");
    let other = PathBuf::from(other.to_string_lossy().replace("Berths", "BERTHS"));
    let offer = Offer::find(&world.services).without(&View::Edit(other.clone()));
    assert!(offer.is_empty() || !cfg!(windows), "this editor has them");
    let first = page(View::Edit(file));
    let mut windows = Windows::new(world.services.clone(), Arc::default(), first);
    let ctx = egui::Context::default();
    windows.open(&ctx, View::Edit(other));
    assert_eq!(windows.count(), if cfg!(windows) { 1 } else { 2 });
    // The editor switches to another capture instead of a second window.
    windows.open(&ctx, View::Edit(world.capture("Second", &planner(1))));
    assert_eq!(windows.count(), if cfg!(windows) { 1 } else { 2 });
}

/// What the History window and the resident ask for, with an editor already there.
#[test]
fn a_capture_from_history_opens_in_the_editor_that_is_there() {
    let world = World::new();
    let first = world.capture("Berths", &planner(0));
    let second = world.capture("Tides", &planner(9));
    let windows = Windows::new(world.services.clone(), Arc::default(), page(View::Editor));
    let mut h = harness(windows);
    h.run_steps(3);
    let ctx = h.ctx.clone();
    h.state_mut().open(&ctx, View::History);
    assert_eq!(h.state().count(), 2, "History is a window of its own");
    for file in [first, second.clone()] {
        h.state_mut().open(&ctx, View::Edit(file.clone()));
        let name = file.file_name().unwrap().to_string_lossy().into_owned();
        until(&mut h, "the capture", |h| {
            h.query_all_by_label_contains(&name).next().is_some()
        });
        assert_eq!(h.state().count(), 2);
    }
    h.state_mut().open(&ctx, View::Edit(second));
    h.state_mut().open(&ctx, View::Editor);
    assert_eq!(h.state().count(), 2);
}

/// The other studio can have another current folder.
#[test]
fn a_file_is_passed_on_with_its_full_path() {
    let request = Request::parse(words(&["edit", "Berths.png"])).unwrap();
    let full = std::env::current_dir().unwrap().join("Berths.png");
    assert_eq!(request.view, View::Edit(full));
}

fn minimized(close: bool) -> egui::ViewportInfo {
    egui::ViewportInfo {
        minimized: Some(true),
        events: close
            .then_some(egui::ViewportEvent::Close)
            .into_iter()
            .collect(),
        ..Default::default()
    }
}

/// What egui does when it draws nothing: only the logic runs.
fn unseen(
    ctx: &egui::Context,
    windows: &[(ViewportId, egui::ViewportInfo)],
    logic: impl FnOnce(&egui::Context),
) -> bool {
    let input = egui::RawInput {
        viewports: windows.iter().cloned().collect(),
        ..Default::default()
    };
    let output = ctx.run_logic(&input, logic);
    let root = output.viewport_commands.get(&ViewportId::ROOT);
    root.is_some_and(|all| all.contains(&ViewportCommand::Minimized(false)))
}

/// The user clicks in the tray menu while another program covers the studio.
#[test]
fn a_window_that_is_asked_for_comes_above_the_others() {
    let level = |level| ViewportCommand::WindowLevel(level);
    let wanted = [
        level(egui::WindowLevel::AlwaysOnTop),
        level(egui::WindowLevel::Normal),
        ViewportCommand::Focus,
    ];
    let world = World::new();
    let settings = page(View::Settings);
    let mut h = harness(Windows::new(
        world.services.clone(),
        Arc::default(),
        settings,
    ));
    let raised = |h: &Harness<'_, Windows>| {
        let output = h.output().viewport_output.get(&ViewportId::ROOT);
        output.is_some_and(|o| o.commands.windows(3).any(|c| *c == wanted))
    };
    // It is visible after its first frame. Later frames leave the order of the windows alone.
    let mut seen = 0;
    for _ in 0..6 {
        h.step();
        seen += usize::from(raised(&h));
    }
    assert!(seen <= 1 && !raised(&h));
    let ctx = h.ctx.clone();
    h.state_mut().open(&ctx, View::Settings);
    h.step();
    assert!(raised(&h));
}

/// The user presses Edit after a capture while the only window of the studio is minimized. Without
/// a drawn first window there is no new window.
#[test]
fn a_new_window_opens_while_the_first_one_is_minimized() {
    let world = World::new();
    let mut windows = Windows::new(world.services.clone(), Arc::default(), page(View::Home));
    let ctx = egui::Context::default();
    let first = (ViewportId::ROOT, minimized(false));
    let restored = unseen(&ctx, std::slice::from_ref(&first), |ctx| {
        windows.open_for_outside(ctx, View::Settings);
    });
    assert!(restored && windows.count() == 2);
    // With another window in view everything is drawn, so the first one stays away.
    let shown = egui::ViewportInfo {
        minimized: Some(false),
        occluded: Some(false),
        ..Default::default()
    };
    let other = (ViewportId::from_hash_of("shown"), shown);
    let restored = unseen(&ctx, &[first, other], |ctx| {
        windows.open_for_outside(ctx, View::History);
    });
    assert!(!restored && windows.count() == 3);
}

#[test]
fn a_minimized_window_can_be_closed() {
    let world = World::new();
    let mut windows = Windows::new(world.services.clone(), Arc::default(), page(View::Home));
    let ctx = egui::Context::default();
    windows.open(&ctx, View::Settings);
    let id = windows.last();
    let mut pass = |close| {
        let infos = [(ViewportId::ROOT, minimized(false)), (id, minimized(close))];
        unseen(&ctx, &infos, |ctx| windows.close_unseen(ctx));
        windows.forget_gone();
        windows.count()
    };
    assert_eq!(pass(false), 2);
    assert_eq!(pass(true), 1);
}

/// While the first window waits for the disk, the user opens the same capture again.
#[test]
fn an_editor_that_is_opened_again_while_it_closes_can_be_used() {
    let world = World::new();
    let edit = left_open(&world, "Berths");
    let view = View::Edit(edit.original().to_path_buf());
    let windows = Windows::new(world.services.clone(), Arc::default(), page(view.clone()));
    let mut h = harness(windows);
    until(&mut h, "the editor", |h| {
        h.query_by_label("Copy the picture").is_some()
    });
    let ctx = h.ctx.clone();
    h.state_mut().close_first(&ctx, true);
    assert!(h.state().has_first(), "it saves first");
    h.state_mut().open(&ctx, view);
    h.run_steps(5);
    let copy = h.get_by_label("Copy the picture");
    use egui_kittest::kittest::NodeT;
    assert!(!copy.accesskit_node().is_disabled());
}

#[test]
fn edits_that_cannot_be_read_are_told_once() {
    let world = World::new();
    left_open(&world, "Berths");
    let bad = world.services.paths.edits().join("bad.json");
    std::fs::write(&bad, "{").unwrap();
    let unfinished = Arc::new(Unfinished::default());
    unfinished.set(Offer::find(&world.services));
    let windows = Windows::new(world.services.clone(), unfinished, page(View::Home));
    let mut h = harness(windows);
    h.run_steps(3);
    let title = "The edits of one capture cannot be read";
    assert!(h.query_by_label(title).is_some());
    assert!(h.query_by_label("You were editing “Berths”").is_some());
    h.get_by_label("Close").click();
    h.run_steps(4);
    assert!(h.query_by_label(title).is_none());
    assert!(h.query_by_label("Not now").is_some(), "the offer stays");
    h.get_by_label("Not now").click();
    h.run_steps(4);
    world.services.saver.flush();
    assert!(Offer::find(&world.services).is_empty(), "once is enough");
    assert_eq!(std::fs::read_to_string(&bad).unwrap(), "{");
}

#[test]
fn a_folder_with_edits_that_cannot_be_opened_is_told() {
    let world = World::with(Default::default(), |paths| {
        std::fs::create_dir_all(paths.data()).unwrap();
        std::fs::write(paths.edits(), "x").unwrap();
    });
    assert!(!Offer::find(&world.services).is_empty());
}

#[test]
fn the_end_waits_for_the_disk_but_not_forever() {
    let world = World::new();
    left_open(&world, "Berths");
    let edit = world.services.library.unfinished().unwrap().edits.remove(0);
    assert!(is_saved(&world.services.saver, Duration::ZERO));
    std::fs::remove_dir_all(world.services.paths.edits()).unwrap();
    std::fs::write(world.services.paths.edits(), "x").unwrap();
    world.services.saver.finished(edit);
    assert!(!is_saved(&world.services.saver, Duration::from_millis(100)));
    std::fs::remove_file(world.services.paths.edits()).unwrap();
    assert!(is_saved(&world.services.saver, Duration::from_secs(10)));
}

#[test]
fn a_failed_start_says_what_is_safe_and_what_to_do() {
    let text = start_failure(&anyhow::anyhow!(
        "The window could not be opened: no OpenGL"
    ));
    for part in ["no OpenGL.", "captures and edits are safe", "Try again"] {
        assert!(text.contains(part), "{text}");
    }
}

#[test]
fn unfinished_edits_open_in_the_editor() {
    let world = World::new();
    left_open(&world, "Berths");
    let unfinished = Arc::new(Unfinished::default());
    unfinished.set(Offer::find(&world.services));
    let windows = Windows::new(world.services.clone(), unfinished, page(View::Home));
    let mut h = harness(windows);
    h.run_steps(3);
    h.get_by_label("Continue editing").click();
    until(&mut h, "the editor", |h| {
        h.query_by_label("Copy the picture").is_some()
    });
    assert_eq!(h.state().count(), 2);
}

#[test]
fn pictures_of_the_offer() {
    if !wants_shots() {
        return;
    }
    for (view, end) in views() {
        let world = World::new();
        left_open(&world, "Berth planner, week 52");
        let unfinished = Unfinished::default();
        unfinished.set(Offer::find(&world.services));
        struct Both(Unfinished, Box<dyn crate::page::Page>);
        impl crate::page::Page for Both {
            fn title(&self) -> String {
                String::new()
            }
            fn size(&self) -> egui::Vec2 {
                self.1.size()
            }
            fn shows(&self, _: &View) -> bool {
                false
            }
            fn show(&mut self, ui: &mut Ui, services: &Arc<Services>) -> Vec<Wish> {
                self.0.show(ui, services);
                self.1.show(ui, services)
            }
        }
        let mut stage = world.open_as(Both(unfinished, page(View::Home)), view);
        stage.settle();
        stage.shot(&format!("home-unfinished-{end}"));
    }
}

#[test]
fn a_running_audio_recording_is_seen_on_home() {
    use crate::testing::views;
    let audio = spyglass_core::audio::AudioNow {
        started: true,
        ms: 83_000,
        ..Default::default()
    };
    let mut status = crate::demo::status();
    status.available.record_audio = true;
    status.available.audio_now = true;
    status.audio = Some(audio);
    let world = World::with(status, |_| {});
    std::fs::create_dir_all(world.services.paths.data()).unwrap();
    std::fs::write(world.services.paths.history_file(), "").unwrap();
    for (view, name) in views().into_iter().take(2) {
        let mut stage = world.open_as(page(View::Home), view);
        stage.wait_for("Recording audio");
        assert!(stage.has("1:23 so far"));
        stage.settle();
        stage.shot(&format!("home-recording-{name}"));
    }
    let mut stage = world.open(page(View::Home));
    stage.click("Show the recording");
    assert!(matches!(stage.wishes()[..], [Wish::Open(View::Audio)]));
}
