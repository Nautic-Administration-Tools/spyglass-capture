//! Lists the sound sources and measures their level, through `spyglass-recorder`. Tests and demos
//! bring their own.
use anyhow::{bail, Context as _, Result};
use eframe::egui::{Context, ViewportId};
use spyglass_core::{
    audio::AudioSource,
    recording::{line, Report, Request},
};
use std::{
    io::{BufRead, BufReader, Write},
    path::PathBuf,
    process::{Child, ChildStdin, Command, Stdio},
    sync::mpsc::{self, Receiver},
    time::{Duration, Instant},
};

/// Shown when the recorder program is not there or does not start.
pub const MISSING: &str = "The sound recorder (spyglass-recorder) is missing, so unzip Spyglass \
                           again to choose and record sound.";
/// Time for the recorder to leave after its input closed.
const LEAVE: Duration = Duration::from_secs(3);

/// Called from another thread. `true` when there is something new to draw.
pub type Wake = Box<dyn Fn(bool) + Send>;

pub trait SoundProbe: Send + Sync {
    /// Starts listening. It records nothing.
    fn start(&self, wake: Wake) -> Result<Box<dyn Listening>>;
}

/// Dropping it ends the listening.
pub trait Listening: Send {
    /// Which sources to measure. The levels come in this order.
    fn listen(&mut self, sources: &[AudioSource]) -> Result<()>;
    fn next(&mut self) -> Option<Heard>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Heard {
    Report(Report),
    /// The recorder stopped by itself.
    Ended,
}

/// Wakes this window for news. A minimized window hears nothing itself, so the first window looks
/// after it once a second.
pub fn waker(ctx: &Context) -> Wake {
    let (ctx, window) = (ctx.clone(), ctx.viewport_id());
    let looked = std::sync::Mutex::new(Instant::now());
    Box::new(move |changed| {
        if changed {
            ctx.request_repaint_of(window);
        }
        let Ok(mut looked) = looked.lock() else {
            return;
        };
        if window != ViewportId::ROOT && looked.elapsed() >= Duration::from_secs(1) {
            *looked = Instant::now();
            ctx.request_repaint_of(ViewportId::ROOT);
        }
    })
}

/// For services that have no recorder.
pub struct NoSounds;

impl SoundProbe for NoSounds {
    fn start(&self, _: Wake) -> Result<Box<dyn Listening>> {
        bail!("There is no sound recorder here")
    }
}

/// The recorder program beside the studio.
pub struct RecorderProbe {
    pub program: PathBuf,
}

impl RecorderProbe {
    pub fn beside_this_program() -> Self {
        let name = format!("spyglass-recorder{}", std::env::consts::EXE_SUFFIX);
        let program = std::env::current_exe().map(|exe| exe.with_file_name(&name));
        Self {
            program: program.unwrap_or_else(|_| name.into()),
        }
    }
}

struct Process {
    child: Option<Child>,
    input: Option<ChildStdin>,
    heard: Receiver<Heard>,
}

impl SoundProbe for RecorderProbe {
    fn start(&self, wake: Wake) -> Result<Box<dyn Listening>> {
        let mut command = Command::new(&self.program);
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const NO_CONSOLE_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(NO_CONSOLE_WINDOW);
        }
        let mut child = command.spawn().context("The recorder could not start")?;
        let input = child.stdin.take();
        let output = child
            .stdout
            .take()
            .context("The recorder gives no answer")?;
        let (send, heard) = mpsc::channel();
        std::thread::spawn(move || read(BufReader::new(output), &send, &wake));
        Ok(Box::new(Process {
            child: Some(child),
            input,
            heard,
        }))
    }
}

/// A report that repeats the last one of its kind changes nothing in the window.
fn read(output: impl BufRead, send: &mpsc::Sender<Heard>, wake: &Wake) {
    let mut levels = Vec::new();
    for text in output.lines() {
        let Ok(text) = text else { break };
        let Ok(report) = serde_json::from_str::<Report>(&text) else {
            continue;
        };
        let changed = match &report {
            Report::Levels { levels: new } => std::mem::replace(&mut levels, new.clone()) != *new,
            Report::Time { .. } => false,
            _ => true,
        };
        if changed && send.send(Heard::Report(report)).is_err() {
            return;
        }
        wake(changed);
    }
    let _ = send.send(Heard::Ended);
    wake(true);
}

impl Listening for Process {
    fn listen(&mut self, sources: &[AudioSource]) -> Result<()> {
        let request = Request::Listen {
            sources: sources.to_vec(),
        };
        let input = self.input.as_mut().context("The recorder is closed")?;
        input.write_all(line(&request).as_bytes())?;
        input.flush()?;
        Ok(())
    }

    fn next(&mut self) -> Option<Heard> {
        self.heard.try_recv().ok()
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        // The end of its input ends the recorder.
        self.input = None;
        let Some(mut child) = self.child.take() else {
            return;
        };
        std::thread::spawn(move || {
            let end = Instant::now() + LEAVE;
            while matches!(child.try_wait(), Ok(None)) && Instant::now() < end {
                std::thread::sleep(Duration::from_millis(50));
            }
            if matches!(child.try_wait(), Ok(None)) {
                let _ = child.kill();
                let _ = child.wait();
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[test]
    fn only_news_reaches_the_window_and_the_end_is_told() {
        let level = line(&Report::Levels { levels: vec![3] });
        let text = format!("{level}{level}not a report\n");
        let (send, receive) = mpsc::channel();
        let woken: Arc<Mutex<Vec<bool>>> = Arc::default();
        let seen = woken.clone();
        let wake: Wake = Box::new(move |changed| seen.lock().unwrap().push(changed));
        read(text.as_bytes(), &send, &wake);
        let all: Vec<_> = receive.try_iter().collect();
        assert_eq!(all.len(), 2);
        assert_eq!(all[1], Heard::Ended);
        assert_eq!(*woken.lock().unwrap(), [true, false, true]);
    }

    #[test]
    fn a_missing_recorder_is_an_error() {
        let folder = tempfile::tempdir().unwrap();
        let probe = RecorderProbe {
            program: folder.path().join("spyglass-recorder"),
        };
        assert!(probe.start(Box::new(|_| {})).is_err());
    }
}
