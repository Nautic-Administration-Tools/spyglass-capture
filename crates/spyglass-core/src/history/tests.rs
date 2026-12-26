use super::*;

fn open() -> (tempfile::TempDir, History) {
    let dir = tempfile::tempdir().unwrap();
    let history = History::open(&dir.path().join("data").join("history.db")).unwrap();
    (dir, history)
}

fn new(path: impl Into<PathBuf>, time_ms: i64) -> NewEntry {
    NewEntry {
        path: path.into(),
        time_ms,
        width: 64,
        height: 48,
        ..Default::default()
    }
}

fn ids(history: &History, query: &Query) -> Vec<i64> {
    history
        .page(query, 0, 100)
        .unwrap()
        .entries
        .iter()
        .map(|e| e.id)
        .collect()
}

fn words(text: &str) -> Query {
    Query {
        text: text.into(),
        ..Default::default()
    }
}

fn fill(history: &History) {
    let all = history.db.unchecked_transaction().unwrap();
    for i in 0..500 {
        history
            .add(&NewEntry {
                window_title: "title ".repeat(20),
                ..new("x.png", i)
            })
            .unwrap();
    }
    all.commit().unwrap();
}

#[test]
fn entries_survive_reopening() {
    let (dir, history) = open();
    let file = dir.path().join("shot.png");
    fs::write(&file, b"12345").unwrap();
    let id = history
        .add(&NewEntry {
            kind: Kind::Video,
            app: "Ledger".into(),
            window_title: "Invoice".into(),
            ..new(&file, 10)
        })
        .unwrap();
    assert!(history.set_text(id, Some("Total 12")).unwrap());
    assert!(history
        .set_shared(id, Some("https://a.example"), Some("https://d.example"))
        .unwrap());
    assert!(history.set_pinned(id, true).unwrap());
    let path = history.path.clone();
    drop(history);
    let history = History::open(&path).unwrap();
    history.check().unwrap();
    let expected = Entry {
        id,
        path: file,
        time_ms: 10,
        kind: Kind::Video,
        width: 64,
        height: 48,
        bytes: 5,
        app: "Ledger".into(),
        window_title: "Invoice".into(),
        text: Some("Total 12".into()),
        link: Some("https://a.example".into()),
        delete_link: Some("https://d.example".into()),
        pinned: true,
        read: None,
    };
    assert_eq!(history.get(id).unwrap(), Some(expected));
    assert_eq!(history.get(99).unwrap(), None);
    assert!(!history.set_pinned(99, true).unwrap());
}

#[test]
fn pages_are_newest_first_and_do_not_overlap() {
    let (_dir, history) = open();
    // Equal times still need a fixed order.
    let added: Vec<_> = (0..25)
        .map(|i| history.add(&new("x.png", i / 5)).unwrap())
        .collect();
    let mut seen = Vec::new();
    for offset in [0, 10, 20, 30] {
        let page = history.page(&Query::default(), offset, 10).unwrap();
        assert_eq!(page.total, 25);
        seen.extend(page.entries.iter().map(|e| e.id));
    }
    assert_eq!(seen, added.into_iter().rev().collect::<Vec<_>>());
}

#[test]
fn search_covers_title_app_text_and_file_name() {
    let (_dir, history) = open();
    let id = history
        .add(&NewEntry {
            app: "Ledger".into(),
            window_title: "Überweisung 100%".into(),
            ..new("folder-name/Shot_One.png", 1)
        })
        .unwrap();
    let other = history.add(&new("other.png", 2)).unwrap();
    history.set_text(id, Some("Thank YOU, Élodie")).unwrap();
    for query in [
        "ledger",
        "überWEISUNG",
        "élodie",
        "shot_one",
        "you LED",
        "100%",
        "  ",
    ] {
        assert!(ids(&history, &words(query)).contains(&id), "{query}");
    }
    for query in ["folder-name", "ledger zebra", "shot%one", "' OR 1=1 --"] {
        assert!(ids(&history, &words(query)).is_empty(), "{query}");
    }
    history.set_path(other, Path::new("renamed.png")).unwrap();
    assert_eq!(ids(&history, &words("renamed")), [other]);
    history.set_text(id, None).unwrap();
    assert!(ids(&history, &words("élodie")).is_empty());
}

#[test]
fn filters_work_together() {
    let (_dir, history) = open();
    let a: Vec<_> = (0..4)
        .map(|i| history.add(&new("x.png", i * 10)).unwrap())
        .collect();
    let v = history
        .add(&NewEntry {
            kind: Kind::Video,
            ..new("v.mp4", 10)
        })
        .unwrap();
    history.set_pinned(a[1], true).unwrap();
    let mut query = Query {
        from_ms: Some(10),
        before_ms: Some(30),
        ..Default::default()
    };
    assert_eq!(ids(&history, &query), [a[2], v, a[1]]);
    query.kinds = vec![Kind::Image];
    assert_eq!(ids(&history, &query), [a[2], a[1]]);
    query.pinned_only = true;
    query.text = "x".into();
    assert_eq!(ids(&history, &query), [a[1]]);
}

#[test]
fn grouped_by_type_the_pages_and_the_outline_have_the_same_order() {
    let (_dir, history) = open();
    let kinds = [
        Kind::Audio,
        Kind::Image,
        Kind::Video,
        Kind::Image,
        Kind::Animation,
        Kind::Audio,
    ];
    for (i, kind) in kinds.into_iter().enumerate() {
        history
            .add(&NewEntry {
                kind,
                ..new("x", i as i64)
            })
            .unwrap();
    }
    let mut query = Query {
        by_type: true,
        ..Default::default()
    };
    use Kind::{Animation, Audio, Image, Video};
    let wanted = [
        (Image, 3),
        (Image, 1),
        (Video, 2),
        (Animation, 4),
        (Audio, 5),
        (Audio, 0),
    ];
    assert_eq!(history.outline(&query).unwrap(), wanted);
    // Small pages, as a window reads them.
    let mut read = Vec::new();
    for offset in 0..3 {
        let page = history.page(&query, offset * 2, 2).unwrap();
        assert_eq!(page.total, 6);
        read.extend(page.entries.iter().map(|e| (e.kind, e.time_ms)));
    }
    assert_eq!(read, wanted);
    query.kinds = vec![Video, Animation];
    assert_eq!(history.outline(&query).unwrap(), wanted[2..4]);
}

#[test]
fn deleting_keeps_the_file_unless_asked() {
    let (dir, history) = open();
    let file = dir.path().join("shot.png");
    fs::write(&file, b"x").unwrap();
    let id = history.add(&new(&file, 1)).unwrap();
    assert!(history.delete(id, CaptureFile::default()).unwrap());
    assert!(file.exists());
    assert!(!history.delete(id, CaptureFile::Delete).unwrap());
    assert!(file.exists(), "an unknown entry must not delete anything");
    let id = history.add(&new(&file, 1)).unwrap();
    assert!(history.delete(id, CaptureFile::Delete).unwrap());
    assert!(!file.exists());
}

#[test]
fn missing_and_undeletable_files_do_not_break_the_history() {
    let (dir, history) = open();
    let gone = history.add(&new(dir.path().join("gone.png"), 1)).unwrap();
    let entry = history.get(gone).unwrap().unwrap();
    assert!(entry.file_is_missing() && entry.bytes == 0);
    assert!(history.delete(gone, CaptureFile::Delete).unwrap());

    // A folder cannot be deleted as a file.
    let folder = dir.path().join("folder.png");
    fs::create_dir(&folder).unwrap();
    let id = history.add(&new(&folder, 1)).unwrap();
    let error = history.delete(id, CaptureFile::Delete).unwrap_err();
    assert!(matches!(error, HistoryError::FileNotDeleted { .. }));
    assert!(history.get(id).unwrap().is_some());
}

#[test]
fn a_corrupt_database_is_reported_and_left_intact() {
    let (_dir, history) = open();
    fill(&history);
    let path = history.path.clone();
    drop(history);
    let whole = fs::read(&path).unwrap();
    let mut no_header = whole.clone();
    no_header[..16].fill(b'#');
    let cases = [
        whole[..whole.len() / 2].to_vec(),
        whole[..50].to_vec(),
        no_header,
        b"not a database".to_vec(),
        Vec::new(),
    ];
    for bytes in cases {
        fs::write(&path, &bytes).unwrap();
        let error = History::open(&path).unwrap_err();
        assert!(
            matches!(error, HistoryError::Damaged { .. }),
            "{} bytes: {error:?}",
            bytes.len()
        );
        assert!(error.to_string().contains(&path.display().to_string()));
        assert_eq!(fs::read(&path).unwrap(), bytes);
        let backup = set_aside(&path).unwrap();
        assert_eq!(fs::read(backup).unwrap(), bytes);
        History::open(&path).unwrap();
    }
}

#[test]
fn damage_inside_the_database_is_found_by_the_check() {
    let (_dir, history) = open();
    fill(&history);
    let path = history.path.clone();
    drop(history);
    let mut bytes = fs::read(&path).unwrap();
    let middle = bytes.len() / 4096 / 2 * 4096;
    bytes[middle..middle + 4096].fill(0xAA);
    fs::write(&path, &bytes).unwrap();
    let history = History::open(&path).unwrap();
    assert!(matches!(history.check(), Err(HistoryError::Damaged { .. })));
    drop(history);
    assert_eq!(fs::read(&path).unwrap(), bytes);
}

#[test]
fn a_foreign_database_is_not_changed() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("history.db");
    Connection::open(&path)
        .unwrap()
        .execute_batch("CREATE TABLE theirs (x)")
        .unwrap();
    let before = fs::read(&path).unwrap();
    assert!(matches!(
        History::open(&path),
        Err(HistoryError::Damaged { .. })
    ));
    assert_eq!(fs::read(&path).unwrap(), before);
}

#[test]
fn upgrades_keep_entries_and_undo_a_failed_step() {
    let (_dir, history) = open();
    let id = history.add(&new("x.png", 1)).unwrap();
    let path = history.path.clone();
    drop(history);
    let before = fs::read(&path).unwrap();

    let steps = |new: &[&'static str]| [schema::MIGRATIONS, new].concat();
    let good = "ALTER TABLE captures ADD COLUMN note TEXT NOT NULL DEFAULT 'none'";
    let error = History::open_with(&path, &steps(&[good, "ALTER TABLE nothing ADD x"]));
    assert!(matches!(error, Err(HistoryError::Failed { .. })));
    assert_eq!(fs::read(&path).unwrap(), before);

    let history = History::open_with(&path, &steps(&[good])).unwrap();
    assert!(history.get(id).unwrap().is_some());
    let note: String = history
        .db
        .query_row("SELECT note FROM captures", [], |r| r.get(0))
        .unwrap();
    assert_eq!(note, "none");
    drop(history);

    // For the released program this file now comes from a newer version.
    let before = fs::read(&path).unwrap();
    assert!(matches!(
        History::open(&path),
        Err(HistoryError::Newer { version, .. }) if version == schema::MIGRATIONS.len() as i64 + 1
    ));
    assert_eq!(fs::read(&path).unwrap(), before);
}

#[test]
fn the_counter_continues_after_reopening() {
    let (_dir, history) = open();
    assert_eq!(
        (
            history.next_counter().unwrap(),
            history.next_counter().unwrap()
        ),
        (1, 2)
    );
    let path = history.path.clone();
    drop(history);
    assert_eq!(History::open(&path).unwrap().next_counter().unwrap(), 3);
}

/// The studio reads the inbox from two threads, while the resident leaves new notes.
#[test]
fn notes_read_from_two_sides_at_once_give_one_entry_each() {
    let dir = tempfile::tempdir().unwrap();
    let (file, folder) = (dir.path().join("history.db"), dir.path().join("inbox"));
    History::open(&file).unwrap();
    const ALL: i64 = 40;
    let inbox = || crate::inbox::Inbox::new(&folder);
    std::thread::scope(|s| {
        s.spawn(|| {
            for i in 0..ALL {
                inbox().leave(&new(format!("{i}.png"), i)).unwrap();
            }
        });
        for _ in 0..3 {
            s.spawn(|| {
                let history = History::open(&file).unwrap();
                let end = std::time::Instant::now() + Duration::from_secs(30);
                while history.page(&Query::default(), 0, 1).unwrap().total < ALL as u64 {
                    assert!(std::time::Instant::now() < end);
                    history.take_in(&inbox()).unwrap();
                }
                history.take_in(&inbox()).unwrap();
            });
        }
    });
    let history = History::open(&file).unwrap();
    assert_eq!(
        history.page(&Query::default(), 0, 100).unwrap().total,
        ALL as u64
    );
    assert!(inbox().waiting().is_empty());
}

#[test]
fn what_was_read_is_searched_filtered_and_follows_a_new_name() {
    use crate::ai::ResultStore;
    let (dir, history) = open();
    let store = ResultStore::new(dir.path().join("ai"));
    let path = |name: &str| dir.path().join(name);
    history.add(&new(path("Recording 1.m4a"), 1)).unwrap();
    let picture = NewEntry {
        app: "Planner".into(),
        ..new(path("b.png"), 2)
    };
    history.add(&picture).unwrap();
    let id = store.add(&path("Recording 1.m4a")).unwrap().id;
    let change = |r: &mut crate::ai::Reading| {
        r.found.tags = vec!["harbour".into(), "crew".into()];
        r.found.category = "Meeting".into();
        r.found.description = "Planning of BERTH 4".into();
        r.checks = vec!["Look".into()];
    };
    store.change(&id, change).unwrap();
    assert_eq!(history.take_in_results(&store).unwrap(), 1);
    assert_eq!(history.take_in_results(&store).unwrap(), 0);
    let tagged = Query {
        tag: Some("crew".into()),
        ..Default::default()
    };
    let other = Query {
        tag: Some("cre".into()),
        ..Default::default()
    };
    let checks = Query {
        to_check: true,
        ..Default::default()
    };
    let kind = Query {
        category: Some("Meeting".into()),
        ..Default::default()
    };
    for query in [&words("berth recording"), &tagged, &checks, &kind] {
        assert_eq!(ids(&history, query), [1]);
        assert_eq!(history.outline(query).unwrap().len(), 1);
    }
    assert!(ids(&history, &other).is_empty());
    let read = history.get(1).unwrap().unwrap().read.unwrap();
    assert_eq!(
        (read.tags.len(), read.check, read.id.as_str()),
        (2, true, id.as_str())
    );
    assert!(history.get(2).unwrap().unwrap().read.is_none());
    // The file gets another name, also when that is the first thing the history hears.
    store
        .change(&id, |r| {
            r.earlier_name = Some(std::mem::replace(&mut r.original, path("Berth plan.m4a")));
            r.reviewed = true;
        })
        .unwrap();
    history.take_in_results(&store).unwrap();
    let entry = history.get(1).unwrap().unwrap();
    assert_eq!(entry.path, path("Berth plan.m4a"));
    assert!(!entry.read.unwrap().check);
    assert!(ids(&history, &words("recording")).is_empty());
    assert_eq!(ids(&history, &words("plan.m4a")), [1]);
    assert_eq!(history.tags().unwrap().len(), 2);
    assert_eq!(history.app_of(&path("nowhere.png")).unwrap(), "");
    assert_eq!(history.app_of(&path("b.png")).unwrap(), "Planner");
    // A later recording with the old name is another one, whatever happens to the first.
    history.add(&new(path("Recording 1.m4a"), 3)).unwrap();
    store.change(&id, |r| r.found.tags.clear()).unwrap();
    history.take_in_results(&store).unwrap();
    let later = history.get(3).unwrap().unwrap();
    assert_eq!(later.path, path("Recording 1.m4a"));
    store.delete(&id).unwrap();
    history.take_in_results(&store).unwrap();
    assert!(history.get(1).unwrap().unwrap().read.is_none() && history.tags().unwrap().is_empty());
    history.index_all(&store).unwrap();
}

#[test]
fn removing_takes_what_was_read_with_it() {
    let (dir, history) = open();
    let store = crate::ai::ResultStore::new(dir.path().join("ai"));
    let file = |name: &str| dir.path().join(name);
    let mut ids = Vec::new();
    for (i, name) in ["a.png", "b.png", "gone.png", "kept.png"]
        .iter()
        .enumerate()
    {
        if *name != "gone.png" {
            fs::write(file(name), b"x").unwrap();
        }
        ids.push(history.add(&new(file(name), i as i64)).unwrap());
        let result = store.add(&file(name)).unwrap();
        store
            .change(&result.id, |r| r.found.tags = vec![(*name).into()])
            .unwrap();
    }
    history.take_in_results(&store).unwrap();
    // A second entry of one file keeps what was read.
    let twice = history.add(&new(file("b.png"), 9)).unwrap();
    let removed = history.remove(&[ids[0], ids[1]], CaptureFile::Keep, &store);
    assert_eq!(removed.unwrap(), 2);
    assert!(store.of(&file("a.png")).is_none() && store.of(&file("b.png")).is_some());
    assert_eq!(history.tags().unwrap().len(), 3);

    assert_eq!(history.older_than(3).unwrap().len(), 1);
    history.set_pinned(ids[2], true).unwrap();
    assert!(history.older_than(3).unwrap().is_empty());

    // A favourite stays when its file is gone, any other capture goes.
    fs::remove_file(file("kept.png")).unwrap();
    let mut after = 0;
    while let Some(last) = history.tidy_entries(after, 1, &store).unwrap() {
        after = last;
    }
    assert_eq!(after, twice);
    assert!(history.get(ids[3]).unwrap().is_none() && history.get(ids[2]).unwrap().is_some());
    assert!(store.of(&file("kept.png")).is_none() && store.of(&file("gone.png")).is_some());

    // What was read of a deleted file that the history does not have goes too.
    let lost = store.add(&file("lost.png")).unwrap();
    history.tidy_results(&store).unwrap();
    assert!(store.get(&lost.id).is_none() && store.of(&file("gone.png")).is_some());
}

#[cfg(windows)]
#[test]
fn a_disk_that_is_away_says_nothing_about_its_files() {
    let away = (b'A'..=b'Z')
        .rev()
        .map(|c| format!("{}:\\", c as char))
        .find(|root| !std::path::Path::new(root).exists())
        .unwrap();
    assert!(!is_gone(std::path::Path::new(&format!(
        "{away}shots\\a.png"
    ))));
}

mod sound;

#[test]
fn two_windows_can_take_in_the_same_results_at_once() {
    let (dir, history) = open();
    let store = crate::ai::ResultStore::new(dir.path().join("ai"));
    let results: Vec<_> = (0..40)
        .map(|i| store.add(&dir.path().join(format!("{i}.png"))).unwrap())
        .collect();
    let start = std::sync::Barrier::new(4);
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                let history = History::open(&history.path).unwrap();
                start.wait();
                for result in &results {
                    history.index(result).unwrap();
                }
            });
        }
    });
}
