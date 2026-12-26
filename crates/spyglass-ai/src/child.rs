//! A program that works for the coordinator. It gets one JSON value per line and answers in lines.
//! It ends when this value is dropped or when the coordinator ends in any way.
use crate::live::{Live, Step, Trouble};
use serde::{de::DeserializeOwned, Serialize};
use spyglass_platform::work::{memory_of, Share, Together};
use std::{
    io::{BufRead, BufReader, Write},
    process::{Child as Process, ChildStdin, Command, Stdio},
    sync::mpsc::{self, RecvTimeoutError},
    time::{Duration, Instant},
};

/// Loading a model from a slow disk takes long, but nothing takes this long without a word.
const SILENCE: Duration = Duration::from_secs(600);

pub struct Child {
    process: Process,
    input: Option<ChildStdin>,
    lines: mpsc::Receiver<String>,
    _group: Together,
}

impl Child {
    /// This program again, with another command.
    pub fn start(command: &str, share: Share) -> Step<Self> {
        let program = std::env::current_exe()?;
        let mut command = {
            let mut start = Command::new(program);
            start.arg(command);
            start
        };
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let group = Together::new()?;
        let mut process = group.start(&mut command, share)?;
        let output = process.stdout.take();
        let (tell, lines) = mpsc::channel();
        std::thread::spawn(move || {
            let lines = output.into_iter().flat_map(|o| BufReader::new(o).lines());
            for line in lines.map_while(Result::ok) {
                if tell.send(line).is_err() {
                    break;
                }
            }
        });
        Ok(Self {
            input: process.stdin.take(),
            process,
            lines,
            _group: group,
        })
    }

    pub fn send(&mut self, value: &impl Serialize) -> Step<()> {
        let mut line = serde_json::to_vec(value).map_err(|e| Trouble::say(e.to_string()))?;
        line.push(b'\n');
        let input = self
            .input
            .as_mut()
            .ok_or(Trouble::say("The engine has ended"))?;
        input.write_all(&line).and_then(|()| input.flush())?;
        Ok(())
    }

    /// The next answer. `None` when the program ended.
    pub fn next<T: DeserializeOwned>(&mut self, live: &mut Live) -> Step<Option<T>> {
        let start = Instant::now();
        loop {
            live.check()?;
            match self.lines.recv_timeout(Duration::from_millis(200)) {
                Ok(line) => match serde_json::from_str(&line) {
                    Ok(value) => return Ok(Some(value)),
                    // A library wrote something of its own.
                    Err(_) => continue,
                },
                Err(RecvTimeoutError::Disconnected) => return Ok(None),
                Err(RecvTimeoutError::Timeout) if start.elapsed() > SILENCE => {
                    return Err(Trouble::say("The engine did not answer any more"))
                }
                Err(RecvTimeoutError::Timeout) => {}
            }
        }
    }

    pub fn memory(&self) -> u64 {
        memory_of(&self.process)
    }
}

impl Drop for Child {
    fn drop(&mut self) {
        drop(self.input.take());
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}
