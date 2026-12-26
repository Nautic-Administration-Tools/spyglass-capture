//! The one worker. It does what waits, keeps at most one engine in memory, and ends when there is
//! nothing left. It opens no picture, document or model itself.
use crate::{
    download,
    live::{Live, Trouble},
    steps::{rules_of, Engines, Room},
};
use anyhow::Result;
use spyglass_core::{
    ai::{
        parts::{missing, needed},
        rules::Rules,
        AiSettings, Asked, Job, Need, Part, Queue, ResultStore, State,
    },
    paths::Paths,
    settings::Settings,
};
use spyglass_platform::work::{memory, power, take_share, Power, Share};
use std::{
    fs, thread,
    time::{Duration, Instant},
};

const MB: u64 = 1 << 20;

pub fn serve(paths: &Paths) -> Result<()> {
    take_share(Share::Balanced);
    let queue = Queue::new(paths.ai());
    loop {
        // Another worker looks again after it let the lock go, so nothing is forgotten.
        let Some(lock) = queue.lock()? else {
            return Ok(());
        };
        let _ = fs::remove_dir_all(paths.ai().join("temp"));
        queue.recover()?;
        let worker = Worker {
            paths,
            queue: &queue,
            results: ResultStore::new(paths.ai()),
        };
        worker.run();
        drop(lock);
        match worker.plan(&worker.settings(), &Engines::default()) {
            Plan::Rest(_) => return Ok(()),
            _ => continue,
        }
    }
}

/// What to do now.
enum Plan {
    Run(Box<Job>),
    Get(Part),
    /// Look again soon.
    Wait(Need),
    /// Nothing, or only what waits for an answer of the user.
    Rest(Option<Need>),
}

struct Worker<'a> {
    paths: &'a Paths,
    queue: &'a Queue,
    results: ResultStore,
}

/// Free memory that an engine needs, in megabytes. Measured with a little to spare.
fn memory_for(part: Part) -> u64 {
    match part {
        Part::Parakeet | Part::WhisperSmall => 1_700,
        Part::WhisperTurbo => 2_700,
        Part::Vision => 5_800,
        _ => 0,
    }
}

/// Whether an engine of `needed_mb` can start, or how much there is. Idle programs hold a lot that
/// Windows takes back when somebody needs it, so for the user half of it is enough. What happens by
/// itself must push nobody out.
fn room_for(needed_mb: u64, by_itself: bool, freed_mb: u64) -> std::result::Result<(), u64> {
    let now = memory();
    let (free, most) = (now.free / MB + freed_mb, now.most / MB + freed_mb);
    let enough = if by_itself { needed_mb } else { needed_mb / 2 };
    if free >= enough && most >= needed_mb {
        Ok(())
    } else {
        Err(free.min(most))
    }
}

pub fn fits_vision(by_itself: bool) -> bool {
    room_for(memory_for(Part::Vision), by_itself, 0).is_ok()
}

impl Worker<'_> {
    /// Read again for every job, so a change counts at once. An unreadable file means the usual
    /// choices, without anything that sends data away.
    fn settings(&self) -> AiSettings {
        Settings::load(&self.paths.settings_file())
            .map(|s| s.ai)
            .unwrap_or_default()
    }

    fn run(&self) {
        let mut live = Live::new(self.queue);
        let mut engines = Engines::default();
        let mut idle: Option<Instant> = None;
        loop {
            let settings = self.settings();
            let plan = self.plan(&settings, &engines);
            live.status.waiting_for = None;
            if !matches!(plan, Plan::Rest(_)) {
                idle = None;
            }
            match plan {
                Plan::Run(job) => self.one(*job, &settings, &mut engines, &mut live),
                Plan::Get(part) => {
                    engines.unload(&mut live);
                    self.fetch(part, &mut live);
                }
                Plan::Wait(need) => {
                    engines.unload(&mut live);
                    live.status.waiting_for = Some(need);
                    live.write();
                    thread::sleep(Duration::from_secs(4));
                }
                Plan::Rest(need) => {
                    live.status.waiting_for = need;
                    let since = *idle.get_or_insert_with(Instant::now);
                    let keep = Duration::from_secs(60 * u64::from(settings.keep_loaded_minutes));
                    let loaded = engines.has_speech() || engines.has_vision();
                    if loaded && since.elapsed() < keep && !self.queue.is_paused() {
                        live.must_stop();
                        thread::sleep(Duration::from_secs(1));
                        continue;
                    }
                    engines.unload(&mut live);
                    live.write();
                    return;
                }
            }
        }
    }

    fn plan(&self, settings: &AiSettings, engines: &Engines) -> Plan {
        if self.queue.is_paused() {
            return Plan::Rest(None);
        }
        let ai = self.paths.ai();
        let (mut wait, mut consent) = (None, Vec::new());
        let mut jobs: Vec<_> = self.queue.list(State::Waiting);
        let parts_of = |job: &Job| {
            let careful = matches!(rules_of(job), Ok(Some(rules)) if Rules::needs_vision(&rules));
            needed(&job.work, settings, careful)
        };
        // What the loaded engine can do goes first, so it is not loaded again and again.
        jobs.sort_by_key(|job| {
            let parts = parts_of(job);
            let ready = (engines.has_speech() && parts.contains(&Part::SpeechEngine))
                || (engines.has_vision() && parts.contains(&Part::Vision));
            (job.work.asked, !ready)
        });
        let mut get = None;
        for job in jobs {
            let parts = parts_of(&job);
            let absent = missing(&parts, &ai);
            if let Some(first) = absent.first() {
                match absent.iter().all(|p| p.is_agreed(&ai)) {
                    true => get = get.or(Some(*first)),
                    false => consent.extend(absent),
                }
                continue;
            }
            match self.obstacle(&job, &parts, settings, engines) {
                None => return Plan::Run(Box::new(job)),
                obstacle => wait = wait.or(obstacle),
            }
        }
        let agreed = || {
            Part::ALL
                .into_iter()
                .find(|p| p.is_agreed(&ai) && !p.is_ready(&ai))
        };
        if let Some(part) = get.or_else(agreed) {
            return Plan::Get(part);
        }
        if let Some(need) = wait {
            return Plan::Wait(need);
        }
        consent.sort();
        consent.dedup();
        let bytes = consent.iter().map(|p| p.bytes()).sum();
        Plan::Rest((!consent.is_empty()).then_some(Need::Download {
            parts: consent,
            bytes,
        }))
    }

    fn obstacle(
        &self,
        job: &Job,
        parts: &[Part],
        settings: &AiSettings,
        engines: &Engines,
    ) -> Option<Need> {
        if settings.pause_while_recording && self.queue.is_recording() {
            return Some(Need::Recording);
        }
        // Somebody who asks for it by hand wants it now, also on battery.
        let by_itself = job.work.asked == Asked::Automatic;
        if by_itself && settings.pause_on_battery && power() == Power::Battery {
            return Some(Need::Battery);
        }
        let loaded = |part: &Part| match part {
            Part::Vision => engines.has_vision(),
            Part::Parakeet | Part::WhisperSmall | Part::WhisperTurbo => engines.has_speech(),
            _ => true,
        };
        let needed_mb = parts
            .iter()
            .filter(|p| !loaded(p))
            .map(|p| memory_for(*p))
            .max();
        let needed_mb = needed_mb.unwrap_or(0);
        // The engine that is there now makes room first.
        let freed_mb = if engines.has_vision() || engines.has_speech() {
            1_500
        } else {
            0
        };
        let free_mb = room_for(needed_mb, by_itself, freed_mb).err()?;
        Some(Need::Memory { needed_mb, free_mb })
    }

    fn one(&self, job: Job, settings: &AiSettings, engines: &mut Engines, live: &mut Live) {
        let Ok(Some(mut job)) = self.queue.claim(&job.id) else {
            // Cancelled in the meantime, or a disk that is full for a moment.
            thread::sleep(Duration::from_millis(200));
            return;
        };
        live.begin(&job);
        let room = Room {
            paths: self.paths,
            settings,
            queue: self.queue,
            results: &self.results,
        };
        let done = room.run(&mut job, engines, live);
        let noted = match done {
            Ok(()) => self.queue.finish(job),
            Err(Trouble::Cancelled) => {
                engines.unload(live);
                self.queue.drop_cancelled(&job.id);
                Ok(())
            }
            Err(Trouble::Failed(problem)) => {
                engines.unload(live);
                self.queue.fail(job, &problem)
            }
        };
        if noted.is_err() {
            // `recover` finds it the next time.
            thread::sleep(Duration::from_secs(1));
        }
        live.end();
    }

    fn fetch(&self, part: Part, live: &mut Live) {
        let ai = self.paths.ai();
        live.status.download_problem = None;
        live.download(Some((part, 0, part.bytes())));
        let done = download::get(part, &ai, live);
        // Agreed to once. After a problem the user decides whether to try again.
        part.withdraw(&ai);
        if let Err(Trouble::Failed(problem)) = done {
            live.status.download_problem = Some(problem);
            for other in Part::ALL {
                other.withdraw(&ai);
            }
        }
        live.download(None);
        live.write();
    }
}
