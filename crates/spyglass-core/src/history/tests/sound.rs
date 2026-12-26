use super::*;
use crate::ai::{ResultStore, Segment};

struct Desk {
    dir: tempfile::TempDir,
    history: History,
    store: ResultStore,
}

impl Desk {
    fn new() -> Self {
        let (dir, history) = open();
        let store = ResultStore::new(dir.path().join("ai"));
        Self {
            dir,
            history,
            store,
        }
    }

    fn file(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn recording(&self, name: &str, said: &str) -> i64 {
        fs::write(self.file(name), b"sound").unwrap();
        let entry = NewEntry {
            kind: Kind::Audio,
            app: "Meetings".into(),
            window_title: "Weekly call".into(),
            ..new(self.file(name), 5)
        };
        let id = self.history.add(&entry).unwrap();
        let result = self.store.add(&self.file(name)).unwrap();
        let line = Segment {
            text: said.into(),
            ..Default::default()
        };
        let lines = if said.is_empty() { vec![] } else { vec![line] };
        let write = |r: &mut crate::ai::Reading| r.found.segments = lines;
        self.store.change(&result.id, write).unwrap();
        self.history.take_in_results(&self.store).unwrap();
        id
    }

    fn drop_sound(&self, id: i64) {
        assert!(self.history.keep_transcript(id, &self.store).unwrap());
        fs::remove_file(&self.history.get(id).unwrap().unwrap().path).unwrap();
    }
}

fn of(kinds: &[Kind], text: &str) -> Query {
    Query {
        kinds: kinds.to_vec(),
        ..words(text)
    }
}

#[test]
fn a_transcript_stays_when_its_sound_goes() {
    let desk = Desk::new();
    let id = desk.recording("a.m4a", "The harbour opens");
    let silent = desk.recording("b.m4a", "");
    let favourite = desk.recording("c.m4a", "Keep me");
    desk.history.set_pinned(favourite, true).unwrap();

    let found = desk.history.with_transcript(&desk.store).unwrap();
    assert_eq!((found.len(), found[0].id, found[0].bytes), (1, id, 5));
    assert!(!desk.history.keep_transcript(silent, &desk.store).unwrap());

    desk.drop_sound(id);
    let left = desk.history.get(id).unwrap().unwrap();
    assert_eq!((left.kind, left.bytes), (Kind::Transcript, 0));
    let history = &desk.history;
    assert_eq!(ids(history, &of(&[Kind::Transcript], "harbour")), [id]);
    let both = [Kind::Audio, Kind::Transcript];
    assert_eq!(ids(history, &of(&both, "")).len(), 3);
    assert_eq!(ids(history, &of(&[Kind::Audio], "harbour")), [] as [i64; 0]);
    assert!(history.with_transcript(&desk.store).unwrap().is_empty());

    // The tidy run does not take it for a file that somebody deleted.
    history.tidy_entries(0, 100, &desk.store).unwrap();
    history.tidy_results(&desk.store).unwrap();
    assert!(history.get(id).unwrap().is_some());
    assert!(desk.store.of(&desk.file("a.m4a")).is_some());

    // Deleting it takes the words too.
    let removed = history.remove(&[id], CaptureFile::Keep, &desk.store);
    assert_eq!(removed.unwrap(), 1);
    assert!(desk.store.of(&desk.file("a.m4a")).is_none());
}

#[test]
fn sound_that_comes_back_makes_it_a_recording_again() {
    let desk = Desk::new();
    let id = desk.recording("a.m4a", "Hello");
    desk.drop_sound(id);
    assert!(!desk.history.find_sound(id, &desk.store).unwrap());
    fs::write(desk.file("a.m4a"), b"sound").unwrap();
    assert!(desk.history.find_sound(id, &desk.store).unwrap());
    let back = desk.history.get(id).unwrap().unwrap();
    assert_eq!((back.kind, back.bytes), (Kind::Audio, 5));
    assert!(desk.store.of(&back.path).unwrap().kept.is_none());
}

#[test]
fn a_new_history_lists_the_transcripts_that_are_left() {
    let desk = Desk::new();
    let id = desk.recording("a.m4a", "Hello");
    desk.recording("b.m4a", "Not listed");
    desk.drop_sound(id);
    let fresh = History::open(&desk.file("new.db")).unwrap();
    fresh.index_all(&desk.store).unwrap();
    fresh.index_all(&desk.store).unwrap();
    let all = fresh.page(&Query::default(), 0, 9).unwrap().entries;
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].kind, Kind::Transcript);
    assert_eq!((all[0].time_ms, all[0].app.as_str()), (5, "Meetings"));
    assert!(all[0].read.is_some());
}
