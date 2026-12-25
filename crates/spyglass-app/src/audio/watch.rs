//! Asks the resident what runs, on a thread of its own, and wakes the window only for news.
use super::probe::{waker, Wake};
use crate::{home::Resident, services::AskResident};
use eframe::egui::Context;
use spyglass_ui_model::studio::Question;
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver},
        Arc,
    },
    time::Duration,
};

/// While a recording runs.
const OFTEN: Duration = Duration::from_millis(250);
/// Somebody may start one with a key.
const SELDOM: Duration = Duration::from_millis(1000);

/// Dropping it ends the questions.
pub struct Watch {
    stop: Arc<AtomicBool>,
    heard: Receiver<Resident>,
}

/// Only what a window shows: the time counts in seconds.
pub fn shown(resident: Resident) -> Resident {
    match resident {
        Resident::Running(mut status) => {
            if let Some(audio) = &mut status.audio {
                audio.ms = audio.ms / 1000 * 1000;
            }
            Resident::Running(status)
        }
        other => other,
    }
}

impl Watch {
    pub fn start(ctx: &Context, resident: AskResident) -> Self {
        let (send, heard) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let ended = stop.clone();
        let wake: Wake = waker(ctx);
        std::thread::spawn(move || {
            let mut last = None;
            while !ended.load(Ordering::Relaxed) {
                let answer = resident(&Question::Status);
                let answer = shown(answer.map_or(Resident::Absent, Resident::Running));
                let running =
                    matches!(&answer, Resident::Running(status) if status.audio.is_some());
                let changed = last.as_ref() != Some(&answer);
                if changed {
                    last = Some(answer.clone());
                    if send.send(answer).is_err() {
                        return;
                    }
                }
                wake(changed);
                std::thread::park_timeout(if running { OFTEN } else { SELDOM });
            }
        });
        Self { stop, heard }
    }

    pub fn news(&self) -> Option<Resident> {
        self.heard.try_iter().last()
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}
