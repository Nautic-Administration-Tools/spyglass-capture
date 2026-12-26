use super::*;
use crate::ai::samples::*;
use crate::testing::World;
use spyglass_core::ai::{rules::Rules, State};

#[test]
fn rules_are_saved_tried_and_the_folder_is_watched_after_asking() {
    let world = World::new();
    let folder = world.folder.path().join("Delivery notes");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("note.png"), b"made up").unwrap();
    let inside = folder.clone();
    let page = move || RulesPage::new(Some(inside.clone()));
    let mut stage = world.open(page());
    stage.wait_for("2. What should come out");
    pictures(&world, "rules", &page, |s| {
        s.wait_for("2. What should come out")
    });
    stage.click("Add a value to find");
    stage.type_in("Name of field 1", "number");
    stage.type_in("Instructions", "Delivery notes of a fictional chandler.");
    stage.click("Save the rules");
    stage.wait_for("The rules are saved.");
    let rules = Rules::load(&folder).unwrap();
    assert_eq!(rules.fields[0].name, "number");
    stage.shot("rules-saved");

    *world.desktop.file.lock().unwrap() = Some(folder.join("note.png"));
    stage.click("Try it on a file");
    stage.until("a job", |_| {
        let waiting = queue(&world).list(State::Waiting);
        waiting
            .iter()
            .any(|j| j.work.rules.as_deref() == Some(folder.as_path()))
    });

    // The bar below changes height while the trial is saved, so a first click can miss.
    stage.until("the question", |s| {
        s.settle();
        if !s.has("Only new files") {
            s.click("Convert new files in this folder by themselves");
            s.settle();
        }
        s.has("Only new files")
    });
    stage.shot("rules-question");
    stage.click("Only new files");
    stage.until("scanned", |_| !world.ai.scanned.lock().unwrap().is_empty());
    let scanned = world.ai.scanned.lock().unwrap().clone();
    assert_eq!(scanned, [(folder.clone(), Scan::Skip)]);
    assert_eq!(
        world.services.settings.get().ai.watched,
        std::slice::from_ref(&folder)
    );
}

#[test]
fn without_a_folder_one_is_asked_for() {
    let world = World::new();
    let mut stage = world.open(RulesPage::new(None));
    stage.wait_for("Choose a folder");
    pictures(
        &world,
        "rules-empty",
        || RulesPage::new(None),
        |s| s.wait_for("Choose a folder"),
    );
}

/// A folder with rules and a file, and the question about that file in front.
fn asked(world: &World) -> (PathBuf, crate::testing::Stage) {
    let folder = world.folder.path().join("Delivery notes");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("note.png"), b"made up").unwrap();
    Rules::default().save(&folder).unwrap();
    let mut stage = world.open(RulesPage::new(Some(folder.clone())));
    stage.wait_for("2. What should come out");
    stage.click("Convert new files in this folder by themselves");
    stage.wait_for("Only new files");
    (folder, stage)
}

#[test]
fn a_folder_is_watched_only_after_the_files_that_are_there_are_noted() {
    use spyglass_ui_model::studio::Question;
    let world = World::new();
    let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
    let (note, services, asked_of) = (seen.clone(), world.services.clone(), world.asked.clone());
    *world.ai.on_scan.lock().unwrap() = Some(Box::new(move |scan| {
        let told = asked_of.lock().unwrap().clone();
        let told = told.iter().any(|q| matches!(q, Question::ReloadSettings));
        let watched = !services.settings.get().ai.watched.is_empty();
        note.lock().unwrap().push((scan, watched, told));
        Ok(())
    }));
    let (folder, mut stage) = asked(&world);
    stage.click("Only new files");
    stage.wait_for("New files in this folder are converted by themselves.");
    assert_eq!(*seen.lock().unwrap(), [(Scan::Skip, false, false)]);
    assert_eq!(world.services.settings.get().ai.watched, [folder]);
}

#[test]
fn a_folder_is_not_watched_when_its_files_could_not_be_noted() {
    let world = World::new();
    *world.ai.on_scan.lock().unwrap() =
        Some(Box::new(|_| Err(std::io::ErrorKind::NotFound.into())));
    let (_, mut stage) = asked(&world);
    stage.click("Only new files");
    stage.wait_for("The folder is not watched:");
    assert!(world.services.settings.get().ai.watched.is_empty());
}

#[test]
fn typed_rules_are_saved_on_leaving_and_a_failure_is_told_first() {
    let world = World::new();
    let folder = world.folder.path().join("Delivery notes");
    std::fs::create_dir_all(&folder).unwrap();
    let close = |stage: &mut crate::testing::Stage| {
        for _ in 0..500 {
            let ctx = stage.h.ctx.clone();
            let page = &mut stage.h.state_mut().page;
            match page.may_close(&ctx, &world.services) {
                Leave::Wait => std::thread::sleep(std::time::Duration::from_millis(4)),
                other => return matches!(other, Leave::Yes),
            }
        }
        panic!("it never ends");
    };
    // The folder had no rules yet.
    let mut stage = world.open(RulesPage::new(Some(folder.clone())));
    stage.wait_for("2. What should come out");
    stage.type_in("Instructions", "Notes of a chandler.");
    assert!(close(&mut stage));
    let saved = || Rules::load(&folder).unwrap().instructions;
    assert_eq!(saved(), "Notes of a chandler.");

    let mut stage = world.open(RulesPage::new(Some(folder.clone())));
    stage.wait_for("2. What should come out");
    stage.type_in("Instructions", " And more.");
    std::fs::remove_dir_all(&folder).unwrap();
    std::fs::write(&folder, "not a folder").unwrap();
    assert!(!close(&mut stage), "it stays and says why");
    stage.steps(3);
    assert!(stage.has("Not saved yet."));
    std::fs::remove_file(&folder).unwrap();
    std::fs::create_dir_all(&folder).unwrap();
    stage.click("Save the rules");
    stage.wait_for("The rules are saved.");
    assert!(saved().contains("And more."));
    assert!(close(&mut stage));
}
