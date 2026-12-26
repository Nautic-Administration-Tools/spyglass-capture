use super::*;
use crate::testing::{hidden, planner, views, wants_shots, Stage, World, PRIVATE};
use eframe::egui::{Key, Modifiers};
use egui_kittest::kittest::Queryable;
use spyglass_core::{
    history::{History, Query},
    inbox::Inbox,
};

/// Nothing of the private line is left, not even one pixel of its ink.
fn is_hidden(image: &Bitmap) -> bool {
    let area = image.crop(PRIVATE).unwrap();
    let first = area.pixel(0, 0).unwrap();
    area.pixels().as_chunks::<4>().0.iter().all(|p| *p == first)
}

fn ready(stage: &mut Stage) {
    stage.wait_for("Copy the picture");
    stage.settle();
}

/// Enter places a shape in the middle. The keys work as soon as the picture is there.
fn place_box(stage: &mut Stage) {
    stage.until("a box", |s| {
        s.key(Modifiers::NONE, Key::B);
        s.key(Modifiers::NONE, Key::Enter);
        s.has("Duplicate")
    });
}

/// The most important promise of the editor.
#[test]
fn what_is_hidden_never_leaves_with_copy_save_as_or_share() {
    let world = World::new();
    let picture = planner(0);
    assert!(!is_hidden(&picture), "the test needs something to hide");
    let file = world.capture("Berths", &picture);
    let mut edit = world.services.library.open(&file).unwrap();
    edit.document = hidden();
    world.services.library.finish(&edit).unwrap();

    let mut stage = world.open(EditPage::new(file.clone()));
    ready(&mut stage);
    stage.click("Copy the picture");
    stage.until("the copy", |_| {
        world.clipboard.image.lock().unwrap().is_some()
    });
    assert!(is_hidden(
        &world.clipboard.image.lock().unwrap().take().unwrap()
    ));

    let target = world.folder.path().join("sent.png");
    *world.desktop.new_file.lock().unwrap() = Some(target.clone());
    stage.settle();
    stage.click("Save as a new file");
    stage.until("the file", |_| target.exists());
    let saved = codec::decode(&std::fs::read(&target).unwrap()).unwrap();
    assert!(is_hidden(&saved));
    stage.settle();

    stage.click("Share");
    stage.until("the wish", |s| !s.h.state().wishes.is_empty());
    let Wish::Share(finished) = stage.wishes().remove(0) else {
        panic!("another wish");
    };
    assert!(is_hidden(&finished.image));
    let export = finished.export(|_| true).unwrap();
    assert!(is_hidden(&codec::decode(&export.bytes).unwrap()));

    // The same from the history and the panel, which know only the file.
    let finished = Finished::load(&world.services, &file).unwrap();
    assert!(is_hidden(&finished.image));
    let export = finished.export(|_| true).unwrap();
    assert!(is_hidden(&codec::decode(&export.bytes).unwrap()));
    // And the original is still what it was.
    let original = codec::decode(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!(original, picture);
}

#[test]
fn edits_that_cannot_be_read_stop_sharing_instead_of_showing_the_original() {
    let world = World::new();
    let file = world.capture("Berths", &planner(0));
    let mut edit = world.services.library.open(&file).unwrap();
    edit.document = hidden();
    world.services.library.finish(&edit).unwrap();
    std::fs::write(edit.file(), "{").unwrap();
    let problem = Finished::load(&world.services, &file).err().unwrap();
    assert!(problem.message.contains("cannot be read"), "{problem}");
    // Without edits the file goes out as it is.
    let plain = world.capture("Plain", &planner(9));
    let export = Finished::load(&world.services, &plain).unwrap();
    let export = export.export(|_| true).unwrap();
    assert_eq!(&*export.bytes, &std::fs::read(&plain).unwrap()[..]);
    assert_eq!(export.file_name, "Plain.png");
}

#[test]
fn edits_are_saved_while_drawing_and_finished_on_close() {
    let world = World::new();
    let file = world.capture("Berths", &planner(0));
    let mut stage = world.open(EditPage::new(file.clone()));
    ready(&mut stage);
    place_box(&mut stage);
    let library = world.services.library.clone();
    stage.until("autosave", |_| {
        library
            .open(&file)
            .is_ok_and(|e| !e.document.annotations.is_empty() && e.is_unfinished())
    });
    let ctx = stage.h.ctx.clone();
    let services = world.services.clone();
    stage.until("closing", |s| {
        s.h.state_mut().page.may_close(&ctx, &services) == Leave::Yes
    });
    let edit = library.open(&file).unwrap();
    assert!(!edit.is_unfinished());
    assert_eq!(edit.document.annotations.len(), 1);
    assert!(library.unfinished().unwrap().edits.is_empty());
}

#[test]
fn just_looking_writes_nothing() {
    let world = World::new();
    let file = world.capture("Berths", &planner(0));
    let mut stage = world.open(EditPage::new(file));
    ready(&mut stage);
    let ctx = stage.h.ctx.clone();
    let page = &mut stage.h.state_mut().page;
    assert_eq!(page.may_close(&ctx, &world.services), Leave::Yes);
    assert!(!world.services.paths.edits().exists());
}

#[test]
fn an_editor_that_cannot_save_stays_and_says_so() {
    let world = World::with(Default::default(), |paths| {
        // A file where the folder must be.
        std::fs::create_dir_all(paths.data()).unwrap();
        std::fs::write(paths.edits(), "x").unwrap();
    });
    let file = world.capture("Berths", &planner(0));
    let edits = world.services.paths.edits();
    std::fs::remove_file(&edits).unwrap();
    let mut stage = world.open(EditPage::new(file));
    ready(&mut stage);
    std::fs::write(&edits, "x").unwrap();
    place_box(&mut stage);
    let (ctx, services) = (stage.h.ctx.clone(), world.services.clone());
    stage.until("the answer", |s| {
        s.h.state_mut().page.may_close(&ctx, &services) == Leave::No
    });
    stage.wait_for("Your edits are not saved yet");
    stage.shot("editor-not-saved-light");
    std::fs::remove_file(&edits).unwrap();
    stage.click("Try again");
    assert!(matches!(stage.wishes()[..], [Wish::Close]));
    stage.until("closing", |s| {
        s.h.state_mut().page.may_close(&ctx, &services) == Leave::Yes
    });
}

#[test]
fn closing_waits_for_an_action_and_stays_when_it_fails() {
    let world = World::new();
    let file = world.capture("Berths", &planner(0));
    let mut stage = world.open(EditPage::new(file));
    ready(&mut stage);
    let (ctx, services) = (stage.h.ctx.clone(), world.services.clone());
    let blocked = world.folder.path().join("a file");
    std::fs::write(&blocked, "x").unwrap();
    // The dialog answers only after the user tried to close the window.
    let mut answer = world.desktop.new_file.lock().unwrap();
    stage.key(Modifiers::COMMAND, Key::S);
    let page = &mut stage.h.state_mut().page;
    assert_eq!(page.may_close(&ctx, &services), Leave::Wait);
    *answer = Some(blocked.join("Berths.png"));
    drop(answer);
    stage.until("the answer", |s| {
        s.h.state_mut().page.may_close(&ctx, &services) == Leave::No
    });
    stage.wait_for("could not be saved");
    stage.until("closing", |s| {
        s.h.state_mut().page.may_close(&ctx, &services) == Leave::Yes
    });
}

/// `Studio::logic` asks this before the window is drawn, so nobody else took the result.
#[test]
fn sharing_and_closing_at_once_still_shares() {
    let world = World::new();
    let file = world.capture("Berths", &planner(0));
    let mut stage = world.open(EditPage::new(file));
    ready(&mut stage);
    stage.h.get_by_label("Share").click();
    stage.steps(1);
    let (ctx, services) = (stage.h.ctx.clone(), world.services.clone());
    if stage.h.state().wishes.is_empty() {
        while stage.h.state_mut().page.may_close(&ctx, &services) == Leave::Wait {
            std::thread::sleep(Duration::from_millis(20));
            if stage.h.state_mut().page.may_close(&ctx, &services) == Leave::Yes {
                break;
            }
            stage.steps(1);
        }
    }
    assert!(matches!(stage.wishes()[..], [Wish::Share(_)]));
}

/// The message must not say that all is normal when the file is in another folder.
#[test]
fn a_new_capture_in_the_rescue_folder_says_where_it_is() {
    let world = World::new();
    let file = world.folder.path().join("no folder").join("Berths.png");
    std::fs::write(world.folder.path().join("no folder"), "x").unwrap();
    let (new, note) = save_new(&world.services, &file, &planner(0)).unwrap();
    assert!(new.starts_with(world.services.paths.rescued_captures()));
    assert!(note.unwrap().contains("It is safe in"));
}

#[test]
fn save_as_can_have_every_name_and_ending() {
    let world = World::new();
    let file = world.capture("Berths", &planner(0));
    let finished = Finished::load(&world.services, &file).unwrap();
    let edit = world.services.library.open(&file).unwrap();
    let save_as = |services: &Services, finished: &Finished| save_as(services, finished, &edit);
    let bare = world.folder.path().join("no ending");
    *world.desktop.new_file.lock().unwrap() = Some(bare.clone());
    save_as(&world.services, &finished).unwrap();
    assert!(bare.with_file_name("no ending.png").exists());
    let jpeg = world.folder.path().join("small.JPG");
    *world.desktop.new_file.lock().unwrap() = Some(jpeg.clone());
    save_as(&world.services, &finished).unwrap();
    assert!(std::fs::read(&jpeg).unwrap().starts_with(&[0xff, 0xd8]));
}

fn read(world: &World, file: &Path) {
    let store = crate::ai::results(&world.services);
    let id = store.about(file, "the old picture").unwrap().id;
    let change = |r: &mut spyglass_core::ai::Reading| {
        r.found.title = "Berth plan".into();
        r.found.tags = vec!["found".into()];
        let own = vec!["mine".to_owned()];
        r.corrected = Some(spyglass_core::ai::Shown {
            tags: own,
            ..r.found.clone()
        });
    };
    store.change(&id, change).unwrap();
}

#[test]
fn overwriting_puts_the_edits_in_the_file_and_keeps_the_version_before() {
    let world = World::new();
    let picture = planner(0);
    let file = world.capture("Berths", &picture);
    world.leave(&file, 0, "Berths");
    let history = History::open(&world.services.paths.history_file()).unwrap();
    let inbox = Inbox::new(world.services.paths.inbox());
    history.take_in(&inbox).unwrap();
    let id = history.page(&Query::default(), 0, 1).unwrap().entries[0].id;
    history.set_text(id, Some("the private line")).unwrap();
    read(&world, &file);
    // Without a recycle bin, so that the version before can be looked at.
    *world.desktop.no_bin.lock().unwrap() = Some("This drive has no recycle bin.".into());
    let mut edit = world.services.library.open(&file).unwrap();
    edit.document = hidden();
    world.services.library.finish(&edit).unwrap();

    let mut stage = world.open(EditPage::new(file.clone()));
    ready(&mut stage);
    stage.click("Overwrite the capture");
    stage.wait_for("Saved. The version before is beside it");
    assert!(stage.has("It still shows what you hid or cut off."));
    let now = || codec::decode(&std::fs::read(&file).unwrap()).unwrap();
    assert!(is_hidden(&now()));
    let library = &world.services.library;
    assert!(picture::is_untouched(
        &library.open(&file).unwrap().document
    ));
    assert!(library.unfinished().unwrap().edits.is_empty());
    // With the version before come its edits.
    let before = file.with_file_name("Berths (before editing).png");
    let old = codec::decode(&std::fs::read(&before).unwrap()).unwrap();
    assert_eq!(old, picture);
    assert_eq!(library.open(&before).unwrap().document, hidden());
    // Nothing tells what is under the cover, and the tags of the user stay.
    let entry = history.get(id).unwrap().unwrap();
    assert_eq!(entry.text, None);
    assert_eq!(entry.bytes, std::fs::metadata(&file).unwrap().len());
    let result = crate::ai::results(&world.services).of(&file).unwrap();
    assert_eq!(result.shown().tags, ["mine"]);
    assert!(result.shown().title.is_empty() && result.found.tags.is_empty());

    // The same editor goes on with the new picture. Nothing is drawn twice.
    ready(&mut stage);
    stage.click("Overwrite the capture");
    stage.wait_for("Nothing changed, so there is nothing to overwrite.");
    let first = now();
    place_box(&mut stage);
    *world.desktop.no_bin.lock().unwrap() = None;
    stage.click("Overwrite the capture");
    stage.wait_for("Saved. The version before is in the recycle bin.");
    assert!(now() != first);
    assert_eq!(world.desktop.recycled.lock().unwrap().len(), 1);
    // A box hides nothing, so what is known of the picture stays.
    let result = crate::ai::results(&world.services).of(&file).unwrap();
    assert_eq!(result.shown().tags, ["mine"]);
}

#[test]
fn save_as_over_the_capture_itself_overwrites_it() {
    let world = World::new();
    let file = world.capture("Berths", &planner(0));
    let mut stage = world.open(EditPage::new(file.clone()));
    ready(&mut stage);
    place_box(&mut stage);
    *world.desktop.new_file.lock().unwrap() = Some(file.clone());
    stage.key(Modifiers::COMMAND, Key::S);
    stage.wait_for("Saved. The version before is in the recycle bin.");
    let now = codec::decode(&std::fs::read(&file).unwrap()).unwrap();
    assert!(now != planner(0));
}

#[test]
fn closing_right_after_overwriting_waits_and_draws_nothing_twice() {
    let world = World::new();
    let file = world.capture("Berths", &planner(0));
    let mut stage = world.open(EditPage::new(file.clone()));
    ready(&mut stage);
    place_box(&mut stage);
    stage.h.get_by_label("Overwrite the capture").click();
    stage.steps(1);
    let (ctx, services) = (stage.h.ctx.clone(), world.services.clone());
    // Not drawn again: the window is closing.
    let page = &mut stage.h.state_mut().page;
    while page.may_close(&ctx, &services) == Leave::Wait {
        std::thread::sleep(Duration::from_millis(20));
    }
    services.saver.flush();
    let edit = services.library.open(&file).unwrap();
    assert!(picture::is_untouched(&edit.document));
    assert!(services.library.unfinished().unwrap().edits.is_empty());
    assert_eq!(world.desktop.recycled.lock().unwrap().len(), 1);
}

#[test]
fn a_capture_that_cannot_be_overwritten_is_unchanged_and_the_edits_stay() {
    let world = World::new();
    let file = world.capture("Berths", &planner(0));
    let mut stage = world.open(EditPage::new(file.clone()));
    ready(&mut stage);
    place_box(&mut stage);
    let before = std::fs::read(&file).unwrap();
    // As Windows does for a file that another program holds.
    #[cfg(windows)]
    let held = {
        use std::os::windows::fs::OpenOptionsExt;
        let mut options = std::fs::OpenOptions::new();
        options.read(true).share_mode(1).open(&file).unwrap()
    };
    stage.click("Overwrite the capture");
    #[cfg(windows)]
    {
        stage.wait_for("The capture was not overwritten.");
        drop(held);
        assert_eq!(std::fs::read(&file).unwrap(), before);
        stage.wait_for("Duplicate");
        let folder = std::fs::read_dir(file.parent().unwrap()).unwrap();
        assert_eq!(folder.count(), 1);
    }
}

#[test]
fn an_effect_makes_a_new_capture_and_keeps_the_old_one() {
    let world = World::new();
    let file = world.capture("Berths", &planner(0));
    let mut edit = world.services.library.open(&file).unwrap();
    edit.document = hidden();
    world.services.library.finish(&edit).unwrap();
    let before = std::fs::read(&file).unwrap();
    let mut stage = world.open(EditPage::new(file.clone()));
    ready(&mut stage);
    stage.click("Effects");
    stage.click("Greyscale");
    stage.wait_for("Make a new capture");
    stage.settle();
    stage.click("Make a new capture");
    stage.until("the new capture", |s| !s.h.state().wishes.is_empty());
    let Wish::Made { file: new, welcome } = stage.wishes().remove(0) else {
        panic!("another wish");
    };
    let mut opened = world.open(EditPage::made_with(new.clone(), welcome));
    ready(&mut opened);
    let told = "New capture with Greyscale. The one before is unchanged.";
    assert!(opened.has(told) && opened.is_announced(told));
    let image = codec::decode(&std::fs::read(&new).unwrap()).unwrap();
    assert!(is_hidden(&image));
    let [r, g, b, _] = image.pixel(400, 20).unwrap();
    assert!(r == g && g == b);
    assert_eq!(std::fs::read(&file).unwrap(), before);
    let history = History::open(&world.services.paths.history_file()).unwrap();
    let found = history.page(&Query::default(), 0, 10).unwrap();
    assert_eq!(found.entries[0].path, new);
}

/// Delete in a field of the effect must not reach the shapes behind it.
#[test]
fn keys_for_an_effect_do_not_change_the_picture() {
    let world = World::new();
    let file = world.capture("Berths", &planner(0));
    let mut stage = world.open(EditPage::new(file.clone()));
    ready(&mut stage);
    place_box(&mut stage);
    stage.click("Effects");
    stage.click("Border");
    stage.wait_for("Make a new capture");
    stage.settle();
    stage.key(Modifiers::NONE, Key::Delete);
    stage.key(Modifiers::NONE, Key::Escape);
    stage.wait_for("Duplicate");
    assert!(!stage.has("Make a new capture"));
}

#[test]
fn a_missing_capture_is_explained() {
    let world = World::new();
    let gone = world.folder.path().join("gone.png");
    let mut stage = world.open(EditPage::new(gone));
    stage.wait_for("This capture cannot be opened");
    stage.click("Open the history");
    assert!(matches!(
        stage.wishes()[..],
        [Wish::Open(View::History), Wish::Close]
    ));
}

#[test]
fn pictures_of_the_editor() {
    if !wants_shots() {
        return;
    }
    for (view, end) in views() {
        let world = World::new();
        let file = world.capture("Berth planner, week 52", &planner(0));
        let mut edit = world.services.library.open(&file).unwrap();
        edit.document = hidden();
        world.services.library.finish(&edit).unwrap();
        let mut stage = world.open_as(EditPage::new(file), view);
        ready(&mut stage);
        stage.shot(&format!("editor-{end}"));
        if stage.has("Properties") {
            stage.click("Properties");
        }
        stage.click("Effects");
        stage.shot(&format!("editor-effects-menu-{end}"));
        stage.click("Border");
        stage.wait_for("Make a new capture");
        stage.settle();
        stage.shot(&format!("editor-effect-border-{end}"));
        let gone = world.folder.path().join("captures").join("gone.png");
        let mut stage = world.open_as(EditPage::new(gone), view);
        stage.wait_for("cannot be opened");
        stage.shot(&format!("editor-missing-{end}"));
    }
}
