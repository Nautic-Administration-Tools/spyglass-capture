//! What the tools do, and what they never do.
mod mcp_common;
use mcp_common::{text, World, PATIENCE};
use serde_json::json;
use spyglass_core::{
    ai::{Asked, Queue, ResultStore, Segment, State, Want, Work},
    history::{History, Kind, NewEntry},
    settings::{lock, Settings},
};
use spyglass_ui_model::{
    link::{self, Claim},
    studio::{AssistantAnswer, AssistantQuestion, AssistantRequest},
};
use std::sync::{Arc, Mutex};

#[test]
fn what_the_assistant_read_is_found_and_corrections_stay() {
    let world = World::new();
    world.all_rights();
    let (id, path) = world.capture("berth.png");
    let mut a = world.start();
    a.ask(
        "initialize",
        json!({ "protocolVersion": "2025-11-25", "capabilities": {},
                "clientInfo": { "name": "claude-code", "version": "2" } }),
    );
    let unread = a.tool("list_unread", json!({})).unwrap();
    assert_eq!(unread["captures"][0]["id"], id);

    let got = a.ask(
        "tools/call",
        json!({ "name": "get_capture", "arguments": { "id": id } }),
    );
    let picture = &got["result"]["content"][1];
    assert_eq!(picture["type"], "image");
    assert_eq!(picture["mimeType"], "image/png");

    let reading = json!({ "id": id, "title": "Berth 9", "tags": ["#Harbour", "harbour"],
                          "text": "# Plan\n\nShip Aurora at nine." });
    a.tool("save_reading", reading.clone()).unwrap();
    let store = ResultStore::new(world.paths.ai());
    let result = store.of(&path).unwrap();
    assert_eq!(result.made.engines, ["claude-code"]);
    assert_eq!(result.found.tags, ["harbour"]);
    assert!(a.tool("list_unread", json!({})).unwrap()["captures"]
        .as_array()
        .unwrap()
        .is_empty());
    let found = a
        .tool("search_captures", json!({ "text": "aurora" }))
        .unwrap();
    assert_eq!(found["total"], 1);
    let words = a.tool("get_text", json!({ "id": id })).unwrap();
    assert!(words["text"].as_str().unwrap().contains("Ship Aurora"));
    assert!(words["note"].as_str().unwrap().contains("data"));

    a.tool(
        "correct_text",
        json!({ "id": id, "text": "Ship Borealis." }),
    )
    .unwrap();
    let why = a.tool("save_reading", reading).unwrap_err();
    assert!(why.contains("corrected"), "{why}");
    let result = store.of(&path).unwrap();
    assert!(result.found.plain().contains("Aurora"));
    assert!(result.shown().plain().contains("Borealis"));
    assert!(a.tool("get_transcript", json!({ "id": id })).is_err());
}

#[test]
fn renaming_keeps_the_extension_and_replaces_nothing() {
    let world = World::new();
    world.all_rights();
    let (id, path) = world.capture("first.png");
    let (_, other) = world.capture("taken.png");
    let before = std::fs::read(&other).unwrap();
    let mut a = world.start();
    let done = a
        .tool("rename_capture", json!({ "id": id, "name": "taken.png" }))
        .unwrap();
    assert_eq!(done["name"], "taken (2).png");
    assert_eq!(std::fs::read(&other).unwrap(), before);
    assert!(!path.exists());
    let done = a
        .tool("rename_capture", json!({ "id": id, "name": "..\\..\\out" }))
        .unwrap();
    assert!(!done["name"].as_str().unwrap().contains('\\'), "{done}");
    let file = a.tool("get_capture", json!({ "id": id })).unwrap();
    let file = std::path::PathBuf::from(file["file"].as_str().unwrap());
    assert!(file.is_file() && file.parent() == path.parent());
    let result = ResultStore::new(world.paths.ai()).of(&file).unwrap();
    assert_eq!(result.earlier_name, Some(path));
}

#[test]
fn a_transcript_that_is_left_is_read_without_its_file() {
    let world = World::new();
    world.all_rights();
    let path = world.dir.path().join("captures").join("call.wav");
    std::fs::write(&path, "sound").unwrap();
    let history = History::open(&world.paths.history_file()).unwrap();
    let entry = NewEntry {
        path: path.clone(),
        time_ms: 1_700_000_000_000,
        kind: Kind::Audio,
        width: 0,
        height: 0,
        app: String::new(),
        window_title: String::new(),
    };
    let id = history.add(&entry).unwrap();
    let store = ResultStore::new(world.paths.ai());
    let result = store.add(&path).unwrap();
    store
        .change(&result.id, |r| {
            r.found.segments = vec![Segment {
                text: "Berth nine is free.".into(),
                ..Default::default()
            }];
        })
        .unwrap();
    history.take_in_results(&store).unwrap();
    assert!(history.keep_transcript(id, &store).unwrap());
    std::fs::remove_file(&path).unwrap();

    let mut a = world.start();
    for kind in ["audio", "transcript"] {
        let found = a.tool("search_captures", json!({ "kind": kind })).unwrap();
        assert_eq!(found["captures"][0]["kind"], "transcript", "{found}");
    }
    let said = a.tool("get_transcript", json!({ "id": id })).unwrap();
    assert_eq!(said["segments"][0]["text"], "Berth nine is free.");
    let facts = a.tool("get_capture", json!({ "id": id })).unwrap();
    assert!(
        facts["problem"].is_null() && facts["file"].is_null(),
        "{facts}"
    );
    for (tool, arguments) in [
        ("read_file", json!({ "id": id })),
        ("rename_capture", json!({ "id": id, "name": "other" })),
        ("open_in_studio", json!({ "id": id })),
        ("save_reading", json!({ "id": id, "title": "Call" })),
        ("delete_capture", json!({ "id": id })),
    ] {
        let why = a.tool(tool, arguments).unwrap_err();
        assert!(why.contains("transcript is left"), "{tool}: {why}");
    }
    assert!(a.tool("get_transcript", json!({ "id": id })).is_ok());
}

#[test]
fn files_outside_stay_closed() {
    let world = World::new();
    world.all_rights();
    let (_, capture) = world.capture("in history.png");
    let listed = world.dir.path().join("listed");
    let secret = world.dir.path().join("secret");
    for folder in [&listed, &secret] {
        std::fs::create_dir_all(folder).unwrap();
        std::fs::write(folder.join("a.png"), "x").unwrap();
    }
    world.rights(|r| r.folders = vec![listed.clone()]);
    let mut a = world.start();
    for path in [
        text(&secret.join("a.png")),
        text(&listed.join("..").join("secret").join("a.png")),
        "\\\\server\\share\\a.png".into(),
        "\\\\.\\C:".into(),
        "a.png".into(),
    ] {
        let done = a.tool("read_file", json!({ "path": path }));
        assert!(done.is_err(), "{path}: {done:?}");
    }
    for path in [listed.join("a.png"), capture] {
        let done = a.tool("read_file", json!({ "path": text(&path) }));
        assert!(done.is_ok(), "{done:?}");
    }
    assert!(a
        .tool("get_folder_rules", json!({ "folder": text(&secret) }))
        .is_err());
    let rules = json!({ "folder": text(&listed), "rules": { "output": "md" } });
    a.tool("save_folder_rules", rules).unwrap();
    let bad = json!({ "folder": text(&listed), "rules": { "output_folder": ".." } });
    assert!(a.tool("save_folder_rules", bad).is_err());
}

#[test]
fn private_settings_are_neither_shown_nor_changed() {
    let world = World::new();
    world.all_rights();
    let mut a = world.start();
    let listed = a.tool("get_settings", json!({})).unwrap().to_string();
    for id in [
        "ai.agents",
        "ai.online",
        "ai.watched",
        "advanced.programs",
        "default_destination",
        "capture_folder",
        "audio.sources",
    ] {
        assert!(!listed.contains(id), "{id}");
        let done = a.tool("change_setting", json!({ "id": id, "value": true }));
        assert!(done.is_err(), "{id}");
    }
    let done = a.tool(
        "change_setting",
        json!({ "id": "video_countdown", "value": 99 }),
    );
    assert_eq!(done.unwrap()["value"], 10);
    let done = a.tool("change_setting", json!({ "id": "theme", "value": "Pink" }));
    assert!(done.is_err());
    let settings = Settings::load(&world.paths.settings_file()).unwrap();
    assert_eq!(settings.video_countdown, 10);
    assert!(settings.ai.agents.change);
}

#[test]
fn jobs_wait_beside_other_calls_and_can_be_cancelled() {
    let world = World::new();
    world.all_rights();
    let (id, _) = world.capture("a.png");
    let (second, _) = world.capture("b.png");
    let queue = Queue::new(world.paths.ai());
    // Holds the place of the worker, so the jobs stay where they are.
    let _worker = queue.lock().unwrap().unwrap();
    let mut a = world.start();
    let call = |n: i64, id: i64, wait: u64| {
        json!({ "jsonrpc": "2.0", "id": n, "method": "tools/call", "params": {
            "name": "read_file",
            "arguments": { "id": id, "want": ["text"], "wait_seconds": wait } } })
        .to_string()
    };
    a.send(call(100, id, 60).as_bytes());
    a.send(call(101, second, 1).as_bytes());
    // The short wait ends first, although it was asked last.
    let answer = a.hear();
    assert_eq!(answer["id"], 101);
    assert_eq!(answer["result"]["structuredContent"]["state"], "waiting");
    a.send(br#"{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":100}}"#);
    let jobs = a.tool("list_jobs", json!({})).unwrap();
    assert_eq!(jobs["total"], 2);
    let waiting = queue.list(State::Waiting);
    assert!(waiting.iter().all(|j| j.work.online == Some(false)));
    let job = jobs["jobs"][0]["job"].as_str().unwrap();
    let done = a.tool("cancel_job", json!({ "job": job })).unwrap();
    assert_eq!(done["cancelled"], true);
    assert!(a
        .tool("cancel_job", json!({ "job": "../settings" }))
        .is_err());
    assert!(a.tool("retry_job", json!({ "job": job })).is_err());
    // Nothing more comes for the cancelled call, and the server ends with its input.
    a.ask("ping", json!({}));
    std::thread::sleep(PATIENCE / 60);
    a.ask("ping", json!({}));
    a.leave();
}

#[test]
fn the_tray_program_is_asked_over_its_line() {
    let world = World::new();
    world.all_rights();
    let asked = Arc::new(Mutex::new(Vec::new()));
    let seen = asked.clone();
    // A stand-in. The real one is never started here.
    let claim = link::claim(world.paths.data(), "spyglass", "", move |line| {
        let answer = match serde_json::from_str::<AssistantRequest>(line) {
            Ok(request) => {
                let problem = (request.assistant == AssistantQuestion::RecordAudio)
                    .then(|| "No sources.".to_owned());
                seen.lock().unwrap().push(request.assistant);
                serde_json::to_string(&AssistantAnswer {
                    problem,
                    ..Default::default()
                })
            }
            Err(_) => serde_json::to_string(&spyglass_ui_model::studio::Status::default()),
        };
        answer.ok()
    })
    .unwrap();
    assert!(matches!(claim, Claim::First(_)));
    let mut a = world.start();
    a.tool("start_recording", json!({ "kind": "video", "monitor": 2 }))
        .unwrap();
    let why = a
        .tool("start_recording", json!({ "kind": "audio" }))
        .unwrap_err();
    assert_eq!(why, "No sources.");
    a.tool("stop_recording", json!({ "kind": "video" }))
        .unwrap();
    a.tool("run_command", json!({ "name": "capture.region" }))
        .unwrap();
    let asked = asked.lock().unwrap();
    assert_eq!(asked.len(), 4);
    assert!(matches!(asked[0], AssistantQuestion::RecordVideo(_)));
    assert_eq!(
        asked[2],
        AssistantQuestion::Stop {
            video: true,
            audio: false
        }
    );
}

#[test]
fn without_the_tray_program_the_call_says_so() {
    let world = World::new();
    world.all_rights();
    let mut a = world.start();
    let why = a.tool("capture_screen", json!({})).unwrap_err();
    assert!(why.contains("not running"), "{why}");
}

#[test]
fn only_a_job_of_an_assistant_is_tried_again() {
    let world = World::new();
    world.all_rights();
    let (_, path) = world.capture("a.png");
    let queue = Queue::new(world.paths.ai());
    let _worker = queue.lock().unwrap().unwrap();
    let failed = |asked, file: &std::path::Path| {
        let work = Work {
            file: file.to_owned(),
            want: vec![Want::Text],
            asked,
            online: (asked != Asked::Agent).then_some(true),
            rename: asked != Asked::Agent,
            ..Default::default()
        };
        let id = queue.add(work).unwrap();
        let job = queue.claim(&id).unwrap().unwrap();
        queue.fail(job, "It stopped").unwrap();
        id
    };
    let mut a = world.start();
    for asked in [Asked::User, Asked::Automatic] {
        let id = failed(asked, &path);
        let why = a.tool("retry_job", json!({ "job": id })).unwrap_err();
        assert!(why.contains("Background work"), "{why}");
        assert_eq!(queue.find(&id).unwrap().0, State::Failed);
    }
    let own = failed(Asked::Agent, &path);
    a.tool("retry_job", json!({ "job": own })).unwrap();
    assert_eq!(queue.find(&own).unwrap().0, State::Waiting);

    // The folder was taken from the list since.
    let secret = world.dir.path().join("secret.png");
    std::fs::write(&secret, "x").unwrap();
    let closed = failed(Asked::Agent, &secret);
    assert!(a.tool("retry_job", json!({ "job": closed })).is_err());
    assert_eq!(queue.find(&closed).unwrap().0, State::Failed);
}

#[cfg(windows)]
#[test]
fn a_capture_that_became_a_link_is_not_followed() {
    let world = World::new();
    world.all_rights();
    let captures = world.dir.path().join("captures");
    std::fs::create_dir(captures.join("day")).unwrap();
    let (id, path) = world.capture("day\\a.png");
    let secret = world.dir.path().join("secret");
    std::fs::rename(captures.join("day"), &secret).unwrap();
    let made = std::process::Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .arg(captures.join("day"))
        .arg(&secret)
        .output()
        .unwrap();
    assert!(made.status.success(), "{made:?}");
    assert!(path.is_file());
    let mut a = world.start();
    let got = a.ask(
        "tools/call",
        json!({ "name": "get_capture", "arguments": { "id": id } }),
    );
    let got = &got["result"];
    assert_eq!(got["content"].as_array().unwrap().len(), 1, "no picture");
    let problem = got["structuredContent"]["problem"].as_str().unwrap();
    assert!(problem.contains("link"), "{problem}");
    let unread = a.tool("list_unread", json!({})).unwrap();
    assert!(unread["captures"].as_array().unwrap().is_empty());
    for (tool, arguments) in [
        ("read_file", json!({ "id": id })),
        ("read_file", json!({ "path": text(&path) })),
        ("open_in_studio", json!({ "id": id })),
        ("rename_capture", json!({ "id": id, "name": "b" })),
        ("delete_capture", json!({ "id": id })),
    ] {
        let why = a.tool(tool, arguments).unwrap_err();
        assert!(why.contains("link"), "{tool}: {why}");
    }
    assert!(secret.join("a.png").is_file());
    std::fs::remove_dir(captures.join("day")).unwrap();
}

fn names(folder: &std::path::Path) -> Vec<String> {
    let all = std::fs::read_dir(folder).unwrap();
    let mut all: Vec<_> = all
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    all.sort();
    all
}

#[cfg(windows)]
#[test]
fn capitals_can_make_another_file() {
    let world = World::new();
    world.all_rights();
    let (id, path) = world.capture("plan.png");
    let mut a = world.start();
    let done = a.tool("rename_capture", json!({ "id": id, "name": "Plan" }));
    assert_eq!(done.unwrap()["name"], "Plan.png");
    let folder = path.parent().unwrap();
    assert!(names(folder).contains(&"Plan.png".to_owned()));

    let folder = folder.join("exact");
    std::fs::create_dir(&folder).unwrap();
    let exact = std::process::Command::new("fsutil")
        .args(["file", "setCaseSensitiveInfo"])
        .arg(&folder)
        .arg("enable")
        .output();
    if !exact.is_ok_and(|o| o.status.success()) {
        eprintln!("Not tested: this disk cannot tell capitals apart");
        return;
    }
    let (id, _) = world.capture("exact\\Note.png");
    std::fs::write(folder.join("note.png"), "other").unwrap();
    let done = a.tool("rename_capture", json!({ "id": id, "name": "note" }));
    assert_eq!(done.unwrap()["name"], "note (2).png");
    assert_eq!(std::fs::read(folder.join("note.png")).unwrap(), b"other");
    assert_eq!(names(&folder), ["note (2).png", "note.png"]);
}

#[test]
fn a_switch_turned_off_meanwhile_stays_off() {
    let world = World::new();
    world.all_rights();
    let file = world.paths.settings_file();
    let mut a = world.start();
    a.ask("ping", json!({}));
    let turn = lock(&file, std::time::Duration::ZERO).unwrap();
    let change = json!({ "jsonrpc": "2.0", "id": 500, "method": "tools/call", "params": {
        "name": "change_setting", "arguments": { "id": "video_countdown", "value": 9 } } });
    a.send(change.to_string().as_bytes());
    // The call is allowed when it begins, and then waits for its turn.
    std::thread::sleep(std::time::Duration::from_millis(700));
    world.rights(|r| r.on = false);
    drop(turn);
    let answer = a.hear();
    assert_eq!(answer["result"]["isError"], true, "{answer}");
    let settings = Settings::load(&file).unwrap();
    assert!(!settings.ai.agents.on);
    assert_ne!(settings.video_countdown, 9);
}

#[test]
fn an_assistant_that_may_not_look_learns_no_names() {
    let world = World::new();
    world.all_rights();
    world.rights(|r| r.look = false);
    let (id, path) = world.capture("secret plan.png");
    let queue = Queue::new(world.paths.ai());
    let _worker = queue.lock().unwrap().unwrap();
    let store = ResultStore::new(world.paths.ai());
    let result = store.add(&path).unwrap();
    store
        .change(&result.id, |r| r.found.tags = vec!["secret".into()])
        .unwrap();
    queue
        .add(Work {
            file: path,
            want: vec![Want::Text],
            ..Default::default()
        })
        .unwrap();
    let mut a = world.start();
    let job = a.tool("read_file", json!({ "id": id })).unwrap();
    let calls = [
        ("pin_capture", json!({ "id": id })),
        (
            "set_tags",
            json!({ "id": id, "tags": ["x"], "mode": "add" }),
        ),
        ("correct_text", json!({ "id": id, "title": "x" })),
        ("list_jobs", json!({})),
        ("get_job", json!({ "job": job["job"] })),
        ("get_job", json!({ "job": job["job"], "wait_seconds": 1 })),
        ("cancel_job", json!({ "job": job["job"] })),
        ("rename_capture", json!({ "id": id, "name": "new" })),
    ];
    let mut said = vec![job.to_string()];
    for (tool, arguments) in calls {
        said.push(a.tool(tool, arguments).unwrap().to_string());
    }
    for answer in &said {
        for word in ["secret", "Berth", "notes"] {
            assert!(!answer.contains(word), "{answer}");
        }
    }
    assert!(said[1].contains("\"pinned\":true"), "{}", said[1]);
    // With the switch on the names are there.
    world.rights(|r| r.look = true);
    let jobs = a.tool("list_jobs", json!({})).unwrap().to_string();
    assert!(jobs.contains("secret plan.png"), "{jobs}");
}
