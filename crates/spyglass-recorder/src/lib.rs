//! The recorder behind its standard input and output. The resident starts it with one `Start`,
//! `StartAudio` or `Listen` line. The end of the input means "stop and save", so nothing is lost
//! when the resident is gone.
pub mod audio;
pub mod film;
pub mod fit;
pub mod listing;
pub mod mixer;
pub mod recording;
mod run;
pub mod sources;
pub mod timeline;

use anyhow::Result;
use spyglass_core::{
    recording::{line, Job, Report, Request},
    video::{Camera, Webcam},
};
use spyglass_platform::recording::{Clock, Encoder, Film, Pictures, SoundSystem};
use std::{
    io::{BufRead, Write},
    path::Path,
    rc::Rc,
    sync::mpsc::{self, Receiver},
};

/// Everything of the system that a recording needs. Tests give made-up ones.
pub trait Devices {
    fn clock(&mut self) -> Rc<dyn Clock>;
    /// Also prepares this thread for recording, so it is asked before anything else.
    fn sounds(&mut self) -> Result<Rc<dyn SoundSystem>>;
    /// The webcams that are plugged in. Opens none.
    fn cameras(&mut self) -> Result<Vec<Camera>> {
        Ok(Vec::new())
    }
    /// Turns the webcam on, for all pictures and films that are opened after it. A webcam that
    /// does not work is no reason to record nothing: `webcam_trouble` tells it.
    fn open_webcam(&mut self, _webcam: &Webcam) {}
    /// One sentence without its full stop.
    fn webcam_trouble(&self) -> Option<String> {
        None
    }
    fn pictures(&mut self, job: &Job) -> Result<Box<dyn Pictures>>;
    /// Pictures and video file in one, for the way that stays on the graphics card. `None` where
    /// there is no such way. When it fails, `pictures` and `video_file` do the job.
    fn fast_film(&mut self, _job: &Job, _sound: bool) -> Option<Result<Box<dyn Film>>> {
        None
    }
    /// `sound` says whether there is sound, `hardware` whether the graphics card may help.
    fn video_file(
        &mut self,
        job: &Job,
        size: (u32, u32),
        sound: bool,
        hardware: bool,
    ) -> Result<Box<dyn Encoder>>;
    fn audio_file(&mut self, path: &Path) -> Result<Box<dyn Encoder>>;
}

/// Reads requests on a thread of its own, so a slow encoder never blocks the resident.
fn listen(input: impl BufRead + Send + 'static) -> Receiver<Request> {
    let (send, receive) = mpsc::channel();
    std::thread::spawn(move || {
        for text in input.lines() {
            let Ok(text) = text else { break };
            match serde_json::from_str(&text) {
                Ok(request) => {
                    if send.send(request).is_err() {
                        break;
                    }
                }
                Err(e) => eprintln!("Not understood: {e}"),
            }
        }
    });
    receive
}

/// Runs from the first line to the last report, which is returned. `None` after `Listen`, which
/// has none.
pub fn serve(
    input: impl BufRead + Send + 'static,
    mut output: impl Write,
    devices: &mut dyn Devices,
) -> Option<Report> {
    let requests = listen(input);
    // Nobody may be listening any more. That is no reason to stop.
    let mut tell = move |report: &Report| {
        let _ = output.write_all(line(report).as_bytes());
        let _ = output.flush();
    };
    let mut first = requests.recv().ok();
    let report = loop {
        match first {
            Some(Request::Listen { sources }) => {
                match run::choose(sources, &requests, &mut tell, devices) {
                    Ok(Some(next)) => first = Some(next),
                    Ok(None) => return None,
                    Err(e) => break failed(&e),
                }
            }
            Some(Request::Cameras) => {
                // The first call also prepares this thread.
                match devices.sounds().and_then(|_| devices.cameras()) {
                    Ok(found) => break Report::Cameras { found },
                    Err(e) => break failed(&e),
                }
            }
            Some(Request::Start(job)) => {
                break run::video(&job, &requests, &mut tell, devices).unwrap_or_else(|e| {
                    run::discard_if_empty(&job.temporary);
                    failed(&e)
                })
            }
            Some(Request::StartAudio(job)) => {
                break run::audio(&job, &requests, &mut tell, devices).unwrap_or_else(|e| {
                    run::discard_if_empty(&job.temporary);
                    failed(&e)
                })
            }
            _ => {
                break Report::Failed {
                    message: "The recorder was started without a recording".into(),
                }
            }
        }
    };
    tell(&report);
    Some(report)
}

fn failed(e: &anyhow::Error) -> Report {
    Report::Failed {
        message: format!("{e:#}"),
    }
}
