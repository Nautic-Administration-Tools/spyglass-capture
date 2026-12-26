//! Capturing, recording and commands. The tray program does them; this asks it over its line.
use super::{
    context::{done, file_name, Context, Done, Outcome, Reply, SOUND_DELETED},
    look,
};
use serde_json::{json, Value};
use spyglass_core::{
    history::{Kind, Query},
    paths::Paths,
    Rect,
};
use spyglass_ui_model::{
    commands::{self, COMMANDS},
    link,
    studio::{
        ask_assistant, ask_resident, right_of, AssistantAnswer, AssistantQuestion, Question,
        ScreenArea, BACKGROUND, RESIDENT,
    },
};
use std::time::{Duration, Instant};

/// Set in tests: no other program is ever started.
pub(crate) const NO_START: &str = "SPYGLASS_NO_START";
const START_TIME: Duration = Duration::from_secs(8);

/// Puts a question to the tray program, and starts it when it does not run.
fn resident(paths: &Paths, question: AssistantQuestion) -> Result<AssistantAnswer, String> {
    let data = paths.data();
    if !link::is_running(data, RESIDENT) {
        start()?;
        let end = Instant::now() + START_TIME;
        while ask_resident(data, &Question::Status).is_err() {
            if Instant::now() > end {
                return Err("Spyglass Capture did not start. Ask the user to start it.".into());
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    let answer = ask_assistant(data, question).map_err(|_| {
        "Spyglass Capture did not answer in time. Look with recording_status or search_captures \
         before you try again."
    })?;
    match answer.problem.clone() {
        // The state of a recording tells its own problem.
        Some(problem) if answer.video.is_none() && answer.audio.is_none() => Err(problem),
        _ => Ok(answer),
    }
}

fn start() -> Result<(), String> {
    let cannot = "Spyglass Capture is not running. Ask the user to start it.";
    if std::env::var_os(NO_START).is_some() {
        return Err(cannot.into());
    }
    let name = format!("spyglass{}", std::env::consts::EXE_SUFFIX);
    let program = std::env::current_exe().map_err(|_| cannot)?;
    let mut command = std::process::Command::new(program.with_file_name(name));
    command
        .arg(BACKGROUND)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    command.spawn().map(drop).map_err(|_| cannot.into())
}

fn area(arguments: &Value) -> Result<ScreenArea, String> {
    if let Some(region) = arguments["region"].as_object() {
        let get = |name: &str| {
            region
                .get(name)
                .and_then(Value::as_i64)
                .and_then(|n| i32::try_from(n).ok())
                .ok_or("region needs x, y, width and height in pixels.")
        };
        let (x, y) = (get("x")?, get("y")?);
        let (width, height) = (get("width")?, get("height")?);
        if width <= 0 || height <= 0 {
            return Err("width and height must be more than 0.".into());
        }
        return Ok(ScreenArea::Region(Rect::new(
            x,
            y,
            width as u32,
            height as u32,
        )));
    }
    Ok(match arguments["monitor"].as_u64() {
        Some(number) => ScreenArea::Monitor(number as usize),
        None => ScreenArea::All,
    })
}

pub(crate) fn capture_screen(context: &mut Context, arguments: &Value) -> Done {
    let answer = resident(&context.paths, AssistantQuestion::Capture(area(arguments)?))?;
    let file = answer.file.ok_or("Nothing was captured.")?;
    let query = Query {
        text: file_name(&file),
        ..Default::default()
    };
    let history = context.history()?;
    let page = history.page(&query, 0, 50).map_err(|e| e.to_string())?;
    let Some(entry) = page.entries.into_iter().find(|e| e.path == file) else {
        return done(json!({ "width": answer.width, "height": answer.height }));
    };
    // Looking at it is a right of its own.
    if !context.ai().agents.look {
        return done(json!({ "id": entry.id, "width": answer.width, "height": answer.height }));
    }
    match look::capture(context, &json!({ "id": entry.id }))? {
        Outcome::Reply(Reply { data, picture }) => Ok(Outcome::Reply(Reply { data, picture })),
        other => Ok(other),
    }
}

fn recording_view(answer: AssistantAnswer) -> Value {
    let video = answer.video.map(|v| {
        json!({ "state": if v.counting_down { "counting down" }
                         else if v.stopping { "saving" }
                         else if v.paused { "paused" }
                         else if v.started { "recording" }
                         else { "starting" },
                "seconds": v.ms / 1000, "notice": v.notice })
    });
    let audio = answer.audio.map(|a| {
        json!({ "state": if a.stopping { "saving" }
                         else if a.paused { "paused" }
                         else if a.started { "recording" }
                         else { "starting" },
                "seconds": a.ms / 1000,
                "sources": a.sources.iter().map(|s| s.label()).collect::<Vec<_>>(),
                "notice": a.notice })
    });
    json!({ "video": video, "audio": audio, "problem": answer.problem })
}

pub(crate) fn start_recording(context: &mut Context, arguments: &Value) -> Done {
    let question = match arguments["kind"].as_str() {
        Some("video") => AssistantQuestion::RecordVideo(area(arguments)?),
        Some("audio") => AssistantQuestion::RecordAudio,
        _ => return Err("kind is video or audio.".into()),
    };
    done(recording_view(resident(&context.paths, question)?))
}

pub(crate) fn stop_recording(context: &mut Context, arguments: &Value) -> Done {
    let (video, audio) = match arguments["kind"].as_str() {
        None | Some("all") => (true, true),
        Some("video") => (true, false),
        Some("audio") => (false, true),
        _ => return Err("kind is video, audio or all.".into()),
    };
    let answer = resident(&context.paths, AssistantQuestion::Stop { video, audio })?;
    let mut data = recording_view(answer);
    data["next"] = "The finished recording shows in search_captures a moment later.".into();
    done(data)
}

pub(crate) fn recording_status(context: &mut Context, _: &Value) -> Done {
    let answer = resident(&context.paths, AssistantQuestion::Recording)?;
    done(recording_view(answer))
}

pub(crate) fn open_in_studio(context: &mut Context, arguments: &Value) -> Done {
    let entry = context.entry(arguments)?;
    if entry.kind == Kind::Transcript {
        return Err(SOUND_DELETED.into());
    }
    let file = context.file(&entry)?;
    resident(&context.paths, AssistantQuestion::Open(file))?;
    done(json!({ "id": entry.id, "opened": true }))
}

pub(crate) fn list_commands(context: &mut Context, _: &Value) -> Done {
    let rights = context.ai().agents;
    let allowed: Vec<_> = COMMANDS
        .iter()
        .filter(|c| right_of(c.id).allowed(&rights))
        .map(|c| json!({ "name": c.name, "does": c.label }))
        .collect();
    done(json!({ "commands": allowed }))
}

pub(crate) fn run_command(context: &mut Context, arguments: &Value) -> Done {
    let name = arguments["name"].as_str().unwrap_or_default();
    let command = commands::by_name(name)
        .ok_or_else(|| format!("There is no command \"{name}\". See list_commands."))?;
    let rights = context.ai().agents;
    let right = right_of(command.id);
    if !right.allowed(&rights) {
        return Err(right.refusal(&rights));
    }
    resident(&context.paths, AssistantQuestion::Run(command.id))?;
    done(json!({ "ran": command.name }))
}
