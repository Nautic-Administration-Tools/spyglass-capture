//! What the disk says about the transcript of one file. Read away from the window.
use crate::{ai, recovery::is_same, services::Services};
use spyglass_core::ai::{
    parts::{missing, needed},
    Job, Need, Progress, Reading, State, Status, Want,
};
use std::path::{Path, PathBuf};

#[derive(Clone, Default, PartialEq)]
pub(super) struct Seen {
    pub result: Option<Reading>,
    /// The file got a name from what was said, so it is somewhere else now.
    pub moved: Option<PathBuf>,
    /// The job that is not done yet, when there is one.
    pub job: Option<(State, Job)>,
    pub running: Option<Progress>,
    pub waiting_for: Option<Need>,
    pub download_problem: Option<String>,
    pub paused: bool,
    /// The user deleted the sound and kept this.
    pub lost_sound: bool,
}

pub(super) struct Waiting {
    pub sentence: String,
    /// Something must be downloaded that the user has not agreed to.
    pub download: bool,
}

/// `known` is the result that this file had before, for when it gets another name. `only`: the file
/// was deleted and the transcript is left, so a missing file did not move.
pub(super) fn look(services: &Services, file: &Path, known: Option<&str>, only: bool) -> Seen {
    let queue = ai::queue(services);
    if !only && !file.exists() {
        let results = ai::results(services);
        let done = queue.list(State::Done).into_iter().rev();
        let moved = done
            .filter(|j| is_same(&j.work.file, file))
            .find_map(|j| results.get(j.done.result.as_deref()?))
            .or_else(|| results.get(known?))
            .map(|r| r.original)
            .filter(|new| new.is_file());
        if moved.is_some() {
            return Seen {
                moved,
                ..Seen::default()
            };
        }
    }
    let job = [State::Running, State::Waiting, State::Failed]
        .into_iter()
        .find_map(|state| {
            let mut jobs = queue.list(state).into_iter().rev();
            let found = jobs
                .find(|j| j.work.want.contains(&Want::Transcript) && is_same(&j.work.file, file));
            found.map(|job| (state, job))
        });
    // Not the whole status: its beat changes all the time, which would draw the window again.
    let status = match job {
        Some(_) => queue.status(),
        None => Status::default(),
    };
    let result = ai::results(services).of(file);
    Seen {
        // It is marked before the file goes, and the file can still turn out to stay.
        lost_sound: result.as_ref().is_some_and(|r| r.kept.is_some()) && !file.exists(),
        result,
        moved: None,
        running: status
            .running
            .filter(|p| job.as_ref().is_some_and(|(_, j)| j.id == p.job)),
        waiting_for: status.waiting_for,
        download_problem: status.download_problem,
        paused: job.is_some() && queue.is_paused(),
        job,
    }
}

/// Why a job that waits does not run yet.
pub(super) fn waiting(services: &Services, seen: &Seen, job: &Job) -> Waiting {
    let folder = services.paths.ai();
    let parts = missing(
        &needed(&job.work, &services.settings.get().ai, false),
        &folder,
    );
    let size = ai::size(parts.iter().map(|p| p.bytes()).sum());
    let download = !parts.is_empty() && !parts.iter().all(|p| p.is_agreed(&folder));
    let sentence = if download {
        format!("Waiting: a speech model of {size} must be downloaded first")
    } else if let Some(problem) = &seen.download_problem {
        problem.clone()
    } else if !parts.is_empty() {
        "Waiting until the speech model is downloaded".into()
    } else if seen.paused {
        "Paused. Choose Continue in Background work.".into()
    } else {
        match &seen.waiting_for {
            Some(need) => ai::waiting_sentence(need),
            None => "Waiting its turn…".into(),
        }
    };
    Waiting { sentence, download }
}
