//! What the queue holds, read in one go and put in words.
use crate::ai;
use spyglass_core::ai::{store::now_ms, Job, Need, Part, Progress, Queue, State, Want, Work};

/// The worker writes every few seconds. After this it is gone.
const ALIVE_MS: i64 = 10_000;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Snapshot {
    pub running: Vec<(Job, Option<Progress>)>,
    pub waiting: Vec<Job>,
    /// Newest first.
    pub failed: Vec<Job>,
    pub done: Vec<Job>,
    pub waiting_for: Option<Need>,
    pub paused: bool,
    pub loaded: Option<(String, u64)>,
    pub download: Option<(Part, u64, u64)>,
    pub download_problem: Option<String>,
}

pub fn read(queue: &Queue) -> Snapshot {
    let status = queue.status();
    let alive = now_ms() - status.beat_ms < ALIVE_MS;
    let newest = |state| {
        let mut jobs = queue.list(state);
        jobs.reverse();
        jobs
    };
    let running = queue.list(State::Running).into_iter().map(|job| {
        let progress = status.running.clone().filter(|p| alive && p.job == job.id);
        (job, progress)
    });
    Snapshot {
        running: running.collect(),
        waiting: queue.list(State::Waiting),
        failed: newest(State::Failed),
        done: newest(State::Done),
        waiting_for: status.waiting_for.filter(|_| alive),
        paused: queue.is_paused(),
        loaded: status.loaded.filter(|_| alive),
        download: status.download.filter(|_| alive),
        download_problem: status.download_problem,
    }
}

impl Snapshot {
    /// Something runs or waits.
    pub fn is_busy(&self) -> bool {
        !self.running.is_empty() || !self.waiting.is_empty()
    }

    /// Why a job that waits does not run yet.
    pub fn why_waiting(&self) -> String {
        match &self.waiting_for {
            _ if self.paused => "Paused".into(),
            Some(need) => ai::waiting_sentence(need),
            None => "Waiting for its turn".into(),
        }
    }
}

/// "Transcribing", "Reading the text"
pub fn doing(work: &Work) -> &'static str {
    let wants = |want| work.want.contains(&want);
    match () {
        _ if wants(Want::Transcript) => "Transcribing",
        _ if work.rules.is_some() => "Converting by the folder rules",
        _ if wants(Want::Describe) && wants(Want::Text) => "Reading and describing",
        _ if wants(Want::Describe) => "Describing",
        _ => "Reading the text",
    }
}

/// What a job did, for the list of what is done.
pub fn finished(work: &Work) -> &'static str {
    let wants = |want| work.want.contains(&want);
    match () {
        _ if wants(Want::Transcript) => "Transcribed",
        _ if work.rules.is_some() => "Converted by the folder rules",
        _ if wants(Want::Describe) && wants(Want::Text) => "Read and described",
        _ if wants(Want::Describe) => "Described",
        _ => "Text read",
    }
}

/// How far a job is, in a sentence and in percent.
pub fn progress_text(job: &Job, progress: Option<&Progress>) -> (String, u8) {
    let Some(progress) = progress else {
        return (format!("{}...", doing(&job.work)), 0);
    };
    let mut text = match progress.doing.as_str() {
        "" => doing(&job.work).to_owned(),
        doing => doing.to_owned(),
    };
    if let Some(seconds) = progress.seconds_left {
        text = format!("{text}, {}", ai::left_text(seconds));
    }
    let percent = progress
        .thousandths
        .map_or(0, |t| (t / 10).clamp(1, 100) as u8);
    (text, percent)
}
