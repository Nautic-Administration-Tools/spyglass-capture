use super::*;
use crate::ai::job::{Asked, State, Want, Work};
use std::{path::PathBuf, thread};

fn work(file: &str, asked: Asked) -> Work {
    Work {
        file: file.into(),
        want: vec![Want::Text],
        asked,
        ..Default::default()
    }
}

#[test]
fn a_job_goes_through_the_queue_and_leaves_a_receipt() {
    let folder = tempfile::tempdir().unwrap();
    let queue = Queue::new(folder.path().join("ai"));
    assert!(queue.list(State::Waiting).is_empty());
    let late = queue.add(work("a.png", Asked::Automatic)).unwrap();
    let first = queue.add(work("b.png", Asked::User)).unwrap();
    assert_eq!(
        queue.add(work("b.png", Asked::User)).unwrap(),
        first,
        "asked twice"
    );
    let waiting: Vec<_> = queue
        .list(State::Waiting)
        .into_iter()
        .map(|j| j.id)
        .collect();
    assert_eq!(waiting, [first.clone(), late.clone()]);
    let mut job = queue.claim(&first).unwrap().unwrap();
    assert!(queue.claim(&first).unwrap().is_none(), "claimed twice");
    job.done.result = Some("x".into());
    queue.keep(&job).unwrap();
    queue.finish(job).unwrap();
    let (state, job) = queue.find(&first).unwrap();
    assert_eq!(
        (state, job.done.result.as_deref()),
        (State::Done, Some("x"))
    );
    assert!(queue.cancel(&late).unwrap() && !queue.cancel(&late).unwrap());
    assert!(queue.find("../../settings").is_none() && !queue.cancel("..\\x").unwrap());
}

#[test]
fn a_crash_repeats_a_job_once_and_keeps_its_finished_steps() {
    let folder = tempfile::tempdir().unwrap();
    let queue = Queue::new(folder.path());
    let id = queue.add(work("a.png", Asked::User)).unwrap();
    let mut job = queue.claim(&id).unwrap().unwrap();
    job.done.files = true;
    queue.keep(&job).unwrap();
    queue.recover().unwrap();
    let job = queue.claim(&id).unwrap().unwrap();
    assert!(job.done.files);
    queue.recover().unwrap();
    let (state, job) = queue.find(&id).unwrap();
    assert_eq!(state, State::Failed);
    assert!(job.problem.is_some());
    queue.again(&id).unwrap();
    assert_eq!(queue.find(&id).unwrap().0, State::Waiting);
}

#[test]
fn only_one_worker_gets_the_lock_and_a_running_job_can_be_cancelled() {
    let folder = tempfile::tempdir().unwrap();
    let queue = Queue::new(folder.path());
    let lock = queue.lock().unwrap();
    assert!(lock.is_some() && queue.lock().unwrap().is_none());
    drop(lock);
    assert!(queue.lock().unwrap().is_some());
    let id = queue.add(work("a.png", Asked::User)).unwrap();
    queue.claim(&id).unwrap();
    assert!(!queue.is_cancelled(&id) && queue.cancel(&id).unwrap() && queue.is_cancelled(&id));
    queue.drop_cancelled(&id);
    assert!(queue.find(&id).is_none() && !queue.is_cancelled(&id));
    queue.pause(true).unwrap();
    assert!(queue.is_paused());
    queue.pause(false).unwrap();
    assert!(!queue.is_paused());
}

#[test]
fn changes_from_many_sides_are_all_kept() {
    let folder = tempfile::tempdir().unwrap();
    let store = ResultStore::new(folder.path());
    let id = store.add(&PathBuf::from("C:/x/A.png")).unwrap().id;
    thread::scope(|all| {
        for i in 0..8 {
            let (store, id) = (store.clone(), id.clone());
            all.spawn(move || {
                store
                    .change(&id, |r| r.found.tags.push(i.to_string()))
                    .unwrap();
            });
        }
    });
    let result = store.of(&PathBuf::from("c:\\X\\a.PNG")).unwrap();
    assert_eq!((result.found.tags.len(), result.revision), (8, 8));
    assert_eq!(store.news(), std::slice::from_ref(&id));
    store.seen(&id);
    assert!(store.news().is_empty());
    // It follows a file that got another name.
    store
        .change(&id, |r| r.original = "C:/x/B.png".into())
        .unwrap();
    assert!(store.of(&PathBuf::from("C:/x/A.png")).is_none());
    assert!(store.of(&PathBuf::from("C:/x/B.png")).is_some());
    store.delete(&id).unwrap();
    assert!(store.get(&id).is_none() && store.news() == [id.clone()]);
    assert!(store.change(&id, |_| ()).is_err() && store.get("../x").is_none());
}

#[test]
fn a_file_has_one_result_until_another_file_takes_its_place() {
    let folder = tempfile::tempdir().unwrap();
    let store = ResultStore::new(folder.path().join("ai"));
    let file = folder.path().join("invoice.pdf");
    let first = store.about(&file, "aa").unwrap().id;
    store.change(&first, |r| r.sha256 = "aa".into()).unwrap();
    // Two that find nothing at the same time get the same one.
    assert_eq!(store.about(&file, "aa").unwrap().id, first);
    assert_eq!(store.add(&file).unwrap().id, first);
    let second = store.about(&file, "bb").unwrap().id;
    assert_ne!(second, first);
    assert_eq!(store.of(&file).unwrap().id, second);
    // A late correction of the old one does not bring it back.
    let old = store.change(&first, |r| r.reviewed = true).unwrap();
    assert!(store.is_past(&old));
    assert_eq!(store.of(&file).unwrap().id, second);
    // The old one is kept, and deleting it does not touch the new one.
    assert!(store.get(&first).is_some());
    store.delete(&first).unwrap();
    assert_eq!(store.of(&file).unwrap().id, second);
}
