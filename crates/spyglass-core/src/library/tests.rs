use super::*;
use crate::{
    document::{Annotation, Shape, Style},
    files::trouble::{self, Trouble},
    Rect,
};
use std::time::Duration;

struct Setup {
    dir: tempfile::TempDir,
    library: Library,
}

fn setup() -> Setup {
    let dir = tempfile::tempdir().unwrap();
    let library = Library::new(dir.path().join("edits"), dir.path().join("rescue"));
    Setup { dir, library }
}

impl Setup {
    fn capture(&self, bytes: &[u8]) -> PathBuf {
        self.library
            .save_original(&self.dir.path().join("shots"), "shot", "png", bytes)
            .unwrap()
            .path
    }
}

fn draw(edit: &mut Edit, id: u64) {
    edit.document.annotations.push(Annotation {
        id,
        shape: Shape::Box {
            area: Rect::new(1, 2, 3, 4),
            filled: false,
        },
        style: Style::default(),
    });
}

#[test]
fn originals_are_saved_and_never_replaced() {
    let s = setup();
    let (a, b) = (s.capture(b"one"), s.capture(b"two"));
    assert_ne!(a, b);
    assert_eq!(
        (fs::read(&a).unwrap(), fs::read(&b).unwrap()),
        (b"one".into(), b"two".into())
    );
    let edited = s.library.save_edited(&a, "jpg", b"three").unwrap();
    assert_eq!(edited.path, a.with_file_name("shot edited.jpg"));
    assert_eq!(fs::read(&a).unwrap(), b"one");
}

#[test]
fn a_failing_folder_sends_the_capture_to_the_rescue_folder() {
    let s = setup();
    let blocked = s.dir.path().join("file");
    fs::write(&blocked, b"x").unwrap();
    let saved = s
        .library
        .save_original(&blocked, "shot", "png", b"pixels")
        .unwrap();
    assert_eq!(saved.path, s.dir.path().join("rescue").join("shot.png"));
    assert_eq!(fs::read(&saved.path).unwrap(), b"pixels");
    assert!(saved.problem.unwrap().message.contains("safe"));

    let library = Library::new(s.dir.path().join("edits"), &blocked);
    assert!(library
        .save_original(&blocked, "shot", "png", b"pixels")
        .is_err());
}

#[test]
fn edits_survive_a_forced_stop() {
    let s = setup();
    let (a, b) = (s.capture(b"one"), s.capture(b"two"));
    let mut first = s.library.open(&a).unwrap();
    draw(&mut first, 1);
    s.library.autosave(&first).unwrap();
    let mut second = s.library.open(&b).unwrap();
    draw(&mut second, 2);
    s.library.finish(&second).unwrap();

    // A new `Library` stands for the next start.
    let next = Library::new(s.dir.path().join("edits"), s.dir.path().join("rescue"));
    let found = next.unfinished().unwrap();
    assert_eq!(found.edits.len(), 1);
    assert_eq!(found.edits[0].original(), a);
    assert_eq!(found.edits[0].document, first.document);
    assert!(found.edits[0].is_unfinished() && found.unreadable.is_empty());
    assert_eq!(next.open(&b).unwrap().document, second.document);
    next.finish(&found.edits[0]).unwrap();
    assert!(next.unfinished().unwrap().edits.is_empty());
    assert_eq!(fs::read(&a).unwrap(), b"one");
}

#[test]
fn equal_images_have_separate_edits() {
    let s = setup();
    let (a, b) = (s.capture(b"same"), s.capture(b"same"));
    // Both are open before either is saved.
    let mut first = s.library.open(&a).unwrap();
    let mut second = s.library.open(&b).unwrap();
    draw(&mut first, 1);
    s.library.autosave(&first).unwrap();
    assert!(second.document.annotations.is_empty());
    draw(&mut second, 2);
    s.library.autosave(&second).unwrap();
    assert_eq!(s.library.open(&a).unwrap().document, first.document);
    assert_eq!(s.library.open(&b).unwrap().document, second.document);
}

#[test]
fn edits_follow_a_moved_original() {
    let s = setup();
    let a = s.capture(b"one");
    let mut edit = s.library.open(&a).unwrap();
    draw(&mut edit, 1);
    s.library.finish(&edit).unwrap();
    let moved = s.dir.path().join("renamed.png");
    fs::rename(&a, &moved).unwrap();
    assert_eq!(s.library.original_state(&edit), OriginalState::Missing);
    let found = s.library.open(&moved).unwrap();
    assert_eq!(
        (found.original(), &found.document),
        (&*moved, &edit.document)
    );
    assert_eq!(s.library.original_state(&found), OriginalState::Present);

    // A new capture that takes the old name and looks the same does not touch the moved edits.
    s.library.finish(&found).unwrap();
    fs::write(&a, b"one").unwrap();
    let new = s.library.open(&a).unwrap();
    assert!(new.document.annotations.is_empty() && new.file() != found.file());

    fs::write(&moved, b"other").unwrap();
    assert_eq!(s.library.original_state(&found), OriginalState::Changed);
}

#[test]
fn an_unreadable_edit_file_is_reported_and_left_intact() {
    let s = setup();
    let (a, b) = (s.capture(b"one"), s.capture(b"two"));
    let (first, second) = (s.library.open(&a).unwrap(), s.library.open(&b).unwrap());
    s.library.autosave(&first).unwrap();
    s.library.autosave(&second).unwrap();
    let whole = fs::read(first.file()).unwrap();
    let half = &whole[..whole.len() / 2];
    fs::write(first.file(), half).unwrap();
    let found = s.library.unfinished().unwrap();
    assert_eq!(found.unreadable, [first.file()]);
    assert_eq!(found.edits.len(), 1);
    let error = s.library.open(&a).unwrap_err();
    assert!(error.message.contains(&first.file().display().to_string()));
    assert_eq!(fs::read(first.file()).unwrap(), half);
}

#[test]
fn discarding_edits_keeps_the_original() {
    let s = setup();
    let a = s.capture(b"one");
    let edit = s.library.open(&a).unwrap();
    s.library.discard(&edit).unwrap();
    s.library.autosave(&edit).unwrap();
    s.library.discard(&edit).unwrap();
    assert!(a.exists() && !edit.file().exists());
}

#[test]
fn the_autosaver_saves_while_the_user_keeps_drawing() {
    let s = setup();
    let mut edit = s.library.open(&s.capture(b"one")).unwrap();
    let saver = Autosaver::with_interval(s.library.clone(), Duration::from_millis(30));
    let limit = std::time::Instant::now() + Duration::from_secs(20);
    let mut id = 0;
    while !edit.file().exists() {
        assert!(
            std::time::Instant::now() < limit,
            "nothing was saved during steady changes"
        );
        id += 1;
        edit.document.next_id = id;
        saver.changed(edit.clone());
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(s.library.unfinished().unwrap().edits.len() == 1);
    edit.document.next_id = 9_999;
    saver.changed(edit.clone());
    drop(saver);
    assert_eq!(
        s.library.unfinished().unwrap().edits[0].document,
        edit.document
    );
}

#[test]
fn finishing_wins_over_a_waiting_autosave() {
    let s = setup();
    let edit = s.library.open(&s.capture(b"one")).unwrap();
    let saver = Autosaver::with_interval(s.library.clone(), Duration::from_secs(600));
    assert!(saver.is_idle());
    saver.changed(edit.clone());
    assert!(!saver.is_idle());
    saver.finished(edit.clone());
    saver.flush();
    assert!(saver.is_idle());
    assert!(edit.file().exists());
    assert!(s.library.unfinished().unwrap().edits.is_empty());
    assert!(saver.take_problem(&edit).is_none());
}

#[test]
fn a_failed_autosave_is_reported_and_tried_again() {
    let s = setup();
    let edit = s.library.open(&s.capture(b"one")).unwrap();
    let folder = s.dir.path().join("edits");
    fs::write(&folder, b"in the way").unwrap();
    let saver = Autosaver::with_interval(s.library.clone(), Duration::from_secs(600));
    saver.changed(edit.clone());
    saver.flush();
    assert!(saver
        .take_problem(&edit)
        .unwrap()
        .message
        .contains("original capture is safe"));
    assert!(saver.take_problem(&edit).is_none());
    assert!(!saver.is_idle());
    fs::remove_file(&folder).unwrap();
    saver.flush();
    assert!(saver.is_idle());
    assert!(edit.file().exists());
}

#[test]
fn another_spelling_of_the_path_finds_the_same_edits() {
    let s = setup();
    let a = s.capture(b"one");
    let mut edit = s.library.open(&a).unwrap();
    draw(&mut edit, 1);
    s.library.finish(&edit).unwrap();
    let detour = s
        .dir
        .path()
        .join("shots")
        .join("..")
        .join("shots")
        .join("shot.png");
    assert_eq!(s.library.open(&detour).unwrap().document, edit.document);
    #[cfg(windows)]
    assert_eq!(
        s.library
            .open(&a.with_file_name("SHOT.PNG"))
            .unwrap()
            .document,
        edit.document
    );
}

#[test]
fn a_full_disk_is_named_and_leaves_no_half_file() {
    let s = setup();
    let shots = s.dir.path().join("shots");
    trouble::set(&shots, Some(Trouble::Full));
    let saved = s
        .library
        .save_original(&shots, "shot", "png", b"pixels")
        .unwrap();
    assert!(saved.path.starts_with(s.dir.path().join("rescue")));
    let message = saved.problem.unwrap().message;
    assert!(message.contains("The disk is full"), "{message}");
    assert_eq!(fs::read_dir(&shots).unwrap().count(), 0);

    // Both folders are usually on the same disk.
    trouble::set(&s.dir.path().join("rescue"), Some(Trouble::Full));
    let problem = s
        .library
        .save_original(&shots, "shot", "png", b"pixels")
        .unwrap_err();
    assert!(
        problem.message.starts_with("The disk is full"),
        "{}",
        problem.message
    );
    trouble::set(&shots, None);
    assert!(s.capture(b"pixels").starts_with(&shots));
}

#[test]
fn a_drive_that_does_not_answer_costs_seconds_and_no_capture() {
    let s = setup();
    let shots = s.dir.path().join("network drive");
    trouble::set(&shots, Some(Trouble::Slow(Duration::from_secs(3))));
    let library = s.library.clone().with_patience(Duration::from_millis(100));
    let start = std::time::Instant::now();
    let saved = library
        .save_original(&shots, "shot", "png", b"pixels")
        .unwrap();
    assert!(start.elapsed() < Duration::from_secs(2));
    assert_eq!(fs::read(&saved.path).unwrap(), b"pixels");
    assert!(saved
        .problem
        .unwrap()
        .message
        .contains("The drive does not answer"));
    // The drive wakes up later. One capture must not become two.
    std::thread::sleep(Duration::from_millis(3500));
    // A busy PC can need longer to write the late file and remove it again.
    let end = std::time::Instant::now() + Duration::from_secs(20);
    while fs::read_dir(&shots).unwrap().count() > 0 {
        assert!(std::time::Instant::now() < end, "the late file stayed");
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn a_name_that_a_disk_refuses_does_not_lose_the_capture() {
    let s = setup();
    let long = "n".repeat(300);
    let saved = s
        .library
        .save_original(&s.dir.path().join("shots"), &long, "png", b"pixels")
        .unwrap();
    assert_eq!(fs::read(&saved.path).unwrap(), b"pixels");
}

#[test]
fn a_deep_folder_beyond_the_old_windows_limit_works() {
    let s = setup();
    let deep = (0..8).fold(s.dir.path().to_owned(), |f, i| {
        f.join(format!("{i}{}", "deep".repeat(12)))
    });
    let saved = s
        .library
        .save_original(&deep, "shot", "png", b"pixels")
        .unwrap();
    assert!(saved.problem.is_none() && saved.path.as_os_str().len() > 400);
    let mut edit = s.library.open(&saved.path).unwrap();
    draw(&mut edit, 1);
    s.library.finish(&edit).unwrap();
    assert_eq!(s.library.open(&saved.path).unwrap().document, edit.document);
}

#[test]
fn a_missing_drive_is_named() {
    let s = setup();
    let gone = ('D'..='Z').map(|c| PathBuf::from(format!("{c}:\\captures")));
    let gone = gone.filter(|p| cfg!(windows) && !p.parent().unwrap().exists());
    for folder in gone.take(1) {
        let saved = s
            .library
            .save_original(&folder, "shot", "png", b"pixels")
            .unwrap();
        let message = saved.problem.unwrap().message;
        assert!(message.contains("is not there"), "{message}");
        assert_eq!(fs::read(saved.path).unwrap(), b"pixels");
    }
}

#[test]
fn the_trouble_of_one_edit_is_not_told_to_another() {
    let s = setup();
    let bad = s.library.open(&s.capture(b"one")).unwrap();
    let good = s.library.open(&s.capture(b"two")).unwrap();
    // A folder in its place makes only this one fail.
    fs::create_dir_all(bad.file()).unwrap();
    let saver = Autosaver::with_interval(s.library.clone(), Duration::from_secs(600));
    saver.changed(bad.clone());
    saver.changed(good.clone());
    saver.flush();
    assert!(saver.take_problem(&good).is_none());
    assert!(saver.is_saved(&good));
    assert!(!saver.is_saved(&bad) && !saver.is_idle());
    assert!(saver.take_problem(&bad).is_some());
    fs::remove_dir(bad.file()).unwrap();
    saver.flush();
    assert!(saver.is_saved(&bad) && saver.is_idle());
}
