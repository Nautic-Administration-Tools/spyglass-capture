//! Reading, describing and transcribing as jobs of the queue.
use super::{
    answer,
    context::{
        done, file_name, number, refused, Context, Done, Outcome, Reply, DATA_NOTE, SOUND_DELETED,
    },
    files, Shared,
};
use crate::kind;
use serde_json::{json, Value};
use spyglass_core::{
    ai::{
        parts::{missing, needed},
        Asked, Format, Job, Queue, State, Want, Work,
    },
    history::Kind,
    paths::Paths,
};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

const PAGE: usize = 20;
const LOOK: Duration = Duration::from_millis(200);
const LONGEST_WAIT: u64 = 120;

/// Answers when the job has ended or the time is over, from a thread of its own, so that other calls
/// go on.
pub(crate) struct Wait {
    paths: Paths,
    job: String,
    seconds: u64,
}

impl Wait {
    pub fn start(self, shared: Arc<Shared>, id: Value, newest: bool) {
        std::thread::spawn(move || {
            let end = Instant::now() + Duration::from_secs(self.seconds);
            let queue = Queue::new(self.paths.ai());
            let over =
                |s: Option<(State, Job)>| !matches!(s, Some((State::Waiting | State::Running, _)));
            while !over(queue.find(&self.job)) && Instant::now() < end {
                if shared.dropped(&id) {
                    return;
                }
                std::thread::sleep(LOOK);
            }
            if shared.dropped(&id) {
                return;
            }
            // Read again: the user may have turned it off while this waited.
            let look = Context::new(self.paths).may_look();
            let mut result = match view_of(&queue, &self.job, look) {
                Some(data) => Reply {
                    data,
                    picture: None,
                }
                .result(),
                None => refused("The job was cancelled."),
            };
            if newest {
                result["resultType"] = "complete".into();
            }
            shared.send(&answer(id, result));
        });
    }
}

fn state_name(state: State) -> &'static str {
    match state {
        State::Waiting => "waiting",
        State::Running => "running",
        State::Done => "done",
        State::Failed => "failed",
    }
}

/// The name of a file tells what the user works on, and a problem can name it, so an assistant that
/// may not look gets neither.
fn view(state: State, job: &Job, look: bool) -> Value {
    let want: Vec<_> = job.work.want.iter().map(|w| want_name(*w)).collect();
    let mut data = json!({ "job": job.id, "state": state_name(state), "want": want });
    if look {
        data["file"] = file_name(&job.work.file).into();
    }
    if look || job.work.asked == Asked::Agent {
        data["problem"] = json!(job.problem);
    }
    data
}

fn view_of(queue: &Queue, id: &str, look: bool) -> Option<Value> {
    let (state, job) = queue.find(id)?;
    let mut data = view(state, &job, look);
    let status = queue.status();
    if let Some(progress) = status.running.filter(|p| p.job == job.id) {
        data["doing"] = progress.doing.into();
        data["thousandths"] = json!(progress.thousandths);
        data["seconds_left"] = json!(progress.seconds_left);
    }
    if state == State::Waiting {
        data["waiting_for"] = json!(status.waiting_for);
        if queue.is_paused() {
            data["paused"] = true.into();
        }
    }
    data["note"] = DATA_NOTE.into();
    Some(data)
}

fn want_name(want: Want) -> &'static str {
    match want {
        Want::Text => "text",
        Want::Describe => "describe",
        Want::Transcript => "transcribe",
    }
}

fn start_work() {
    if std::env::var_os(super::act::NO_START).is_none() {
        // Without the program the jobs wait until Spyglass runs them.
        let _ = spyglass_platform::work::start_ai_work();
    }
}

fn wait_or_show(context: &Context, job: String, arguments: &Value) -> Done {
    let seconds = arguments["wait_seconds"].as_u64().unwrap_or(0);
    if seconds > 0 {
        return Ok(Outcome::Wait(Wait {
            paths: context.paths.clone(),
            job,
            seconds: seconds.min(LONGEST_WAIT),
        }));
    }
    let queue = Queue::new(context.paths.ai());
    done(view_of(&queue, &job, context.may_look()).ok_or("There is no such job.")?)
}

pub(crate) fn read_file(context: &mut Context, arguments: &Value) -> Done {
    let ai = context.ai();
    let (file, outside) = match arguments["path"].as_str() {
        Some(path) => {
            let path = files::readable(path.as_ref(), &ai, context.history()?)?;
            let known = context.history()?.knows(&path).unwrap_or(false);
            (path, !known)
        }
        None => {
            let entry = context.entry(arguments)?;
            if entry.kind == Kind::Transcript {
                return Err(SOUND_DELETED.into());
            }
            let path = entry.path;
            (files::readable(&path, &ai, context.history()?)?, false)
        }
    };
    let kind = kind::of(&file).ok_or("Spyglass cannot read this kind of file.")?;
    let mut want = Vec::new();
    for name in arguments["want"].as_array().into_iter().flatten() {
        want.push(match name.as_str() {
            Some("text") => Want::Text,
            Some("describe") => Want::Describe,
            Some("transcribe") => Want::Transcript,
            _ => return Err("want is text, describe or transcribe.".into()),
        });
    }
    if want.is_empty() {
        want = kind.all();
    }
    if want
        .iter()
        .any(|w| (*w == Want::Transcript) != kind.is_heard())
    {
        return Err("Sound and video are transcribed; pictures and PDF are read.".into());
    }
    let beside = match arguments["beside"].as_str() {
        None => None,
        Some("md") => Some(Format::Md),
        Some("json") => Some(Format::Json),
        Some("xml") => Some(Format::Xml),
        Some(_) => return Err("beside is md, json or xml.".into()),
    };
    let work = Work {
        file,
        want,
        asked: Asked::Agent,
        beside,
        in_history: outside,
        // An assistant never sends files to an online service.
        online: Some(false),
        ..Default::default()
    };
    let ask_first = missing(&needed(&work, &ai, false), &context.paths.ai())
        .iter()
        .any(|p| !p.is_agreed(&context.paths.ai()));
    let job = Queue::new(context.paths.ai())
        .add(work)
        .map_err(|e| format!("The job cannot be added: {e}."))?;
    start_work();
    if ask_first {
        return done(json!({
            "job": job,
            "state": "waiting",
            "problem": "A model has to be downloaded first, and only the user can agree to that. \
                        Ask them to open Spyglass Capture.",
        }));
    }
    wait_or_show(context, job, arguments)
}

fn job_id(arguments: &Value) -> Result<&str, String> {
    arguments["job"]
        .as_str()
        .ok_or_else(|| "Give the job id.".into())
}

pub(crate) fn list(context: &mut Context, arguments: &Value) -> Done {
    let queue = Queue::new(context.paths.ai());
    let look = context.may_look();
    let wanted = arguments["state"].as_str();
    let states = [State::Running, State::Waiting, State::Failed, State::Done];
    let mut jobs = Vec::new();
    for state in states {
        if wanted.is_some_and(|w| w != state_name(state)) {
            continue;
        }
        let mut list = queue.list(state);
        // What ended last comes first.
        if matches!(state, State::Failed | State::Done) {
            list.reverse();
        }
        jobs.extend(list.iter().map(|job| view(state, job, look)));
    }
    let from = number(&arguments["cursor"])?;
    let total = jobs.len();
    let part: Vec<_> = jobs.into_iter().skip(from).take(PAGE).collect();
    let end = from + part.len();
    done(json!({
        "jobs": part,
        "total": total,
        "next_cursor": (end < total).then(|| end.to_string()),
        "paused": queue.is_paused(),
    }))
}

pub(crate) fn get(context: &mut Context, arguments: &Value) -> Done {
    wait_or_show(context, job_id(arguments)?.to_owned(), arguments)
}

pub(crate) fn cancel(context: &mut Context, arguments: &Value) -> Done {
    let queue = Queue::new(context.paths.ai());
    let id = job_id(arguments)?;
    let (_, job) = queue.find(id).ok_or("There is no such job.")?;
    let rights = context.ai().agents;
    if job.work.asked != Asked::Agent && !rights.change {
        return Err(format!(
            "The user started this job. {}",
            spyglass_ui_model::studio::Right::Change.refusal(&rights)
        ));
    }
    let cancelled = queue.cancel(id).map_err(|e| e.to_string())?;
    done(json!({ "job": id, "cancelled": cancelled }))
}

pub(crate) fn retry(context: &mut Context, arguments: &Value) -> Done {
    let id = job_id(arguments)?;
    let queue = Queue::new(context.paths.ai());
    let not_failed = "Only a job that failed can be tried again.";
    let Some((State::Failed, job)) = queue.find(id) else {
        return Err(not_failed.into());
    };
    // It would run with what the user chose then, such as an online service or a place to write to.
    if job.work.asked != Asked::Agent {
        let why = "An assistant did not ask for this job. The user can try it again in \
                   Background work.";
        return Err(why.into());
    }
    // The folder or the file can have changed since the job was added.
    let ai = context.ai();
    files::readable(&job.work.file, &ai, context.history()?)?;
    queue.again(id).map_err(|_| not_failed)?;
    start_work();
    wait_or_show(context, id.to_owned(), arguments)
}
