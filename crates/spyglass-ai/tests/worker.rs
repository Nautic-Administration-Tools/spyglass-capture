//! The queue from the job to the files, with the real program and made-up pictures. The models are
//! not needed: Windows reads the text, and a stand-in plays the online service.
#![cfg(windows)]
use spyglass_core::{
    ai::{Format, Need, Part, Queue, ResultStore, State, Want, Work},
    document::{Annotation, Document, Shape, Style},
    history::{History, Query},
    inbox::Inbox,
    Bitmap, Point,
};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};

struct Place {
    _root: tempfile::TempDir,
    data: PathBuf,
    files: PathBuf,
}

impl Place {
    fn new(settings: &str) -> Self {
        let root = tempfile::tempdir().unwrap();
        let (data, files) = (root.path().join("data"), root.path().join("files"));
        fs::create_dir_all(&data).unwrap();
        fs::create_dir_all(&files).unwrap();
        fs::write(data.join("settings.json"), settings).unwrap();
        Self {
            _root: root,
            data,
            files,
        }
    }
    fn queue(&self) -> Queue {
        Queue::new(self.data.join("ai"))
    }
    fn results(&self) -> ResultStore {
        ResultStore::new(self.data.join("ai"))
    }
    fn program(&self, arguments: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_spyglass-ai"));
        command.args(arguments).env("SPYGLASS_DATA_DIR", &self.data);
        command.env("SPYGLASS_CAPTURE_DIR", &self.files);
        command
    }
    /// Until the program ends by itself, which it always has to do.
    fn work(&self) {
        self.work_with(self.program(&["work"]));
    }
    fn work_with(&self, mut command: Command) {
        let mut child = command.spawn().unwrap();
        let start = Instant::now();
        while child.try_wait().unwrap().is_none() {
            if start.elapsed() > Duration::from_secs(120) {
                child.kill().unwrap();
                panic!("The worker did not end");
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    fn picture(&self, name: &str, text: &str) -> PathBuf {
        let path = self.files.join(name);
        let picture = draw(text);
        let (w, h) = (picture.width(), picture.height());
        image::save_buffer(&path, picture.pixels(), w, h, image::ColorType::Rgba8).unwrap();
        path
    }
}

/// Large black letters on white.
fn draw(text: &str) -> Bitmap {
    let paper = Bitmap::from_rgba(1000, 200, vec![255; 1000 * 200 * 4]).unwrap();
    let shape = Shape::Text {
        at: Point { x: 40.0, y: 60.0 },
        text: text.into(),
        size: 48.0,
    };
    let style = Style {
        color: [0, 0, 0, 255],
        width: 1.0,
    };
    let annotations = vec![Annotation {
        id: 1,
        shape,
        style,
    }];
    spyglass_render::render(
        &paper,
        &Document {
            annotations,
            ..Default::default()
        },
    )
}

#[test]
fn text_comes_beside_the_file_in_the_results_and_in_the_history() {
    let place = Place::new("{}");
    let file = place.picture("note.png", "Harbour Supplies delivery");
    let work = Work {
        file: file.clone(),
        want: vec![Want::Text],
        beside: Some(Format::Json),
        in_history: true,
        ..Default::default()
    };
    let id = place.queue().add(work).unwrap();
    place.work();
    let (state, job) = place.queue().find(&id).unwrap();
    assert_eq!(state, State::Done, "{:?}", job.problem);
    let result = place.results().of(&file).unwrap();
    assert!(
        result.shown().plain().contains("Harbour Supplies"),
        "{}",
        result.shown().plain()
    );
    assert_eq!(result.outputs, [place.files.join("note.png.json")]);
    let json: serde_json::Value =
        serde_json::from_slice(&fs::read(&result.outputs[0]).unwrap()).unwrap();
    assert_eq!(json["made_by"], "Spyglass Capture");
    let history = History::open(&place.data.join("history.db")).unwrap();
    history
        .take_in(&Inbox::new(place.data.join("inbox")))
        .unwrap();
    history.take_in_results(&place.results()).unwrap();
    let query = Query {
        text: "supplies".into(),
        ..Default::default()
    };
    assert_eq!(history.page(&query, 0, 9).unwrap().total, 1);
    // Nothing stays behind: no picture of a page and no engine.
    assert!(fs::read_dir(place.data.join("ai/temp")).map_or(true, |mut f| f.next().is_none()));
    let status = place.queue().status();
    assert!(status.running.is_none() && status.loaded.is_none());
}

#[test]
fn a_job_waits_for_the_download_and_the_program_ends() {
    let place = Place::new("{}");
    let file = place.picture("a.png", "Hello");
    let work = Work {
        file,
        want: vec![Want::Describe],
        ..Default::default()
    };
    let id = place.queue().add(work).unwrap();
    place.work();
    assert_eq!(place.queue().find(&id).unwrap().0, State::Waiting);
    let Some(Need::Download { parts, bytes }) = place.queue().status().waiting_for else {
        panic!("{:?}", place.queue().status());
    };
    assert_eq!(parts, Part::OF_VISION);
    assert!(bytes > 2_900_000_000);
}

#[test]
fn damaged_and_missing_files_give_a_sentence_and_the_rest_goes_on() {
    let place = Place::new("{}");
    let damaged = place.files.join("damaged.png");
    fs::write(&damaged, b"\x89PNG nothing").unwrap();
    let good = place.picture("good.png", "Signal flags");
    let add = |file: &Path| {
        let work = Work {
            file: file.into(),
            want: vec![Want::Text],
            ..Default::default()
        };
        place.queue().add(work).unwrap()
    };
    let ids = [
        add(&damaged),
        add(&place.files.join("gone.png")),
        add(&good),
    ];
    place.work();
    let states = ids.map(|id| place.queue().find(&id).unwrap());
    assert_eq!(
        states.each_ref().map(|s| s.0),
        [State::Failed, State::Failed, State::Done]
    );
    for (_, job) in &states[..2] {
        let problem = job.problem.as_deref().unwrap();
        assert!(problem.len() > 10 && !problem.ends_with('.'), "{problem}");
    }
}

#[test]
fn a_paused_queue_rests_and_goes_on_later() {
    let place = Place::new("{}");
    let file = place.picture("a.png", "Hello harbour");
    let work = Work {
        file,
        want: vec![Want::Text],
        ..Default::default()
    };
    let id = place.queue().add(work).unwrap();
    place.queue().pause(true).unwrap();
    place.work();
    assert_eq!(place.queue().find(&id).unwrap().0, State::Waiting);
    place.queue().pause(false).unwrap();
    place.work();
    assert_eq!(place.queue().find(&id).unwrap().0, State::Done);
}

/// A stand-in for the program of OpenAI. Nothing goes to the internet.
#[test]
fn the_online_service_is_used_only_when_the_user_chose_it() {
    let place = Place::new(r#"{"ai": {"online": {"service": "chatgpt"}}}"#);
    let bin = place.files.join("bin");
    fs::create_dir(&bin).unwrap();
    let answer = r#"{"title":"Rope order","category":"Invoice","application":null,"description":"An order for ropes.","tags":["Ropes"]}"#;
    fs::write(bin.join("answer.json"), answer).unwrap();
    let script = "@echo off\r\n:next\r\nif \"%~1\"==\"\" exit /b 0\r\n\
        if \"%~1\"==\"--output-last-message\" copy /y \"%~dp0answer.json\" \"%~2\" >nul\r\n\
        echo %1>>\"%~dp0arguments.txt\"\r\nshift /1\r\ngoto next\r\n";
    fs::write(bin.join("codex.cmd"), script).unwrap();
    let file = place.picture("order.png", "Order for ropes");
    let describe = |online| {
        let want = vec![Want::Describe];
        let id = place
            .queue()
            .add(Work {
                file: file.clone(),
                want,
                online,
                ..Default::default()
            })
            .unwrap();
        let mut command = place.program(&["work"]);
        let system = std::env::var("SystemRoot").unwrap();
        let path = format!("{};{system}\\System32", bin.display());
        command.env("PATH", path);
        place.work_with(command);
        place.queue().find(&id).unwrap()
    };
    // The usual way is this computer, where the model is not downloaded yet.
    assert_eq!(describe(None).0, State::Waiting);
    assert!(!bin.join("arguments.txt").exists());
    let (state, job) = describe(Some(true));
    assert_eq!(state, State::Done, "{:?}", job.problem);
    let result = place.results().of(&file).unwrap();
    assert_eq!(
        (result.found.title.as_str(), result.found.tags[0].as_str()),
        ("Rope order", "ropes")
    );
    assert!(result.made.engines.iter().any(|e| e.contains("(online)")));
    let arguments = fs::read_to_string(bin.join("arguments.txt")).unwrap();
    for needed in [
        "read-only",
        "--ephemeral",
        "--ignore-user-config",
        "shell_tool",
        "--image",
    ] {
        assert!(arguments.contains(needed), "{needed}: {arguments}");
    }
}

#[test]
fn another_file_in_the_same_place_starts_without_the_old_corrections() {
    let place = Place::new("{}");
    let file = place.picture("invoice.png", "Invoice of Harbour Supplies");
    let read = || {
        let work = Work {
            file: file.clone(),
            want: vec![Want::Text],
            ..Default::default()
        };
        place.queue().add(work).unwrap();
        place.work();
        place.results().of(&file).unwrap()
    };
    let first = read();
    let correct = |r: &mut spyglass_core::ai::Reading| {
        let mut mine = r.found.clone();
        mine.pages.clear();
        mine.title = "Corrected".into();
        r.corrected = Some(mine);
    };
    place.results().change(&first.id, correct).unwrap();
    // The same file again keeps what was corrected.
    assert_eq!(read().shown().title, "Corrected");
    place.picture("invoice.png", "Letter from another office");
    let second = read();
    assert_ne!(second.id, first.id);
    assert!(second.corrected.is_none() && second.shown().plain().contains("another office"));
    assert!(place.results().get(&first.id).unwrap().corrected.is_some());
}
