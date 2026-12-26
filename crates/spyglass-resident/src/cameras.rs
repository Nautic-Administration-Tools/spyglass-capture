//! Asks `spyglass-recorder` which webcams are there, on a thread of its own, so the window before
//! a video opens at once. No camera is opened.
use spyglass_core::{
    log,
    recording::{line, Report, Request},
    video::Camera,
};
use spyglass_ui_model::backend::Wake;
use std::{
    io::{BufRead, BufReader, Write},
    path::PathBuf,
    process::{Command, Stdio},
    sync::mpsc::{self, Receiver},
    time::Duration,
};

/// A recorder that says nothing this long is ended, and no webcam is offered.
const PATIENCE: Duration = Duration::from_secs(10);

/// The answer comes once, also when it is an empty list.
pub fn list(program: PathBuf, wake: Wake) -> Receiver<Vec<Camera>> {
    let (answer, answered) = mpsc::channel();
    std::thread::spawn(move || {
        let found = ask(program).unwrap_or_else(|e| {
            log::failed("Looking for webcams", &e);
            Vec::new()
        });
        if answer.send(found).is_ok() {
            wake();
        }
    });
    answered
}

fn ask(program: PathBuf) -> std::io::Result<Vec<Camera>> {
    let mut child = Command::new(program)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    // The input stays open until the answer: its end means stop.
    let mut input = child.stdin.take();
    if let Some(input) = &mut input {
        let _ = input.write_all(line(&Request::Cameras).as_bytes());
        let _ = input.flush();
    }
    let output = child.stdout.take();
    let (tell, heard) = mpsc::channel();
    std::thread::spawn(move || {
        for text in output.into_iter().flat_map(|o| BufReader::new(o).lines()) {
            let Ok(text) = text else { break };
            if let Ok(Report::Cameras { found }) = serde_json::from_str(&text) {
                let _ = tell.send(found);
                return;
            }
        }
    });
    let found = heard.recv_timeout(PATIENCE).map_err(std::io::Error::other);
    drop(input);
    // It ends by itself after the answer. This frees one that hangs.
    let _ = child.kill();
    let _ = child.wait();
    found
}
