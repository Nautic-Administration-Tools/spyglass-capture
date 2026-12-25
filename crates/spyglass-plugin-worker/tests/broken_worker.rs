//! The client against a worker that breaks the rules. This program copies itself under a name
//! such as `fake-oversized`, and each copy behaves as its name says.
mod common;
use common::*;
use spyglass_core::{job::JobContext, registry::Values};
use spyglass_plugin_client::{
    protocol::{write_block, Frame, VERSION},
    Failure, FailureKind, PluginHost, WorkerConfig,
};
use std::{
    io::{self, Write},
    process::exit,
    time::{Duration, Instant},
};

fn main() {
    let program = std::env::current_exe().unwrap();
    let name = program.file_stem().unwrap().to_string_lossy().into_owned();
    if let Some(mode) = name.strip_prefix("fake-") {
        fake(mode);
    }
    let folder = tempfile::tempdir().unwrap();
    let child = folder.path().join("fake-child.exe");
    std::fs::copy(&program, child).unwrap();
    let try_worker = |mode: &str| -> (Failure, Duration, Option<u32>) {
        let copy = folder
            .path()
            .join(format!("fake-{mode}{}", std::env::consts::EXE_SUFFIX));
        std::fs::copy(&program, &copy).unwrap();
        // These two do real work before they fail.
        let slow = ["takes-memory", "starts-programs"].contains(&mode);
        let host = PluginHost::new(WorkerConfig {
            time_limit: Duration::from_millis(if slow { 15_000 } else { 200 }),
            grace: Duration::from_millis(200),
            transfer_limit: Duration::from_secs(3),
            ..WorkerConfig::new(copy)
        });
        let effect = &load(&host, "invert.wat", &["invert"]).effects()[0];
        let job = JobContext::default();
        if mode == "deaf" {
            let job = job.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(500));
                job.cancel();
            });
        }
        let start = Instant::now();
        // Larger than any pipe buffer.
        let failure = effect
            .run(&picture(1000, 1000), &Values::new(), &job)
            .unwrap_err();
        (failure, start.elapsed(), host.worker_id())
    };
    use FailureKind::*;
    for (mode, kind, detail) in [
        ("greets-badly", Unavailable, "invalid frame"),
        ("other-version", Unavailable, "another version"),
        ("exits", Crashed, "ended"),
        ("oversized", Crashed, "too long"),
        ("garbage", Crashed, "invalid frame"),
        ("cut", Crashed, "ended"),
        ("wrong-id", Crashed, "unexpected"),
        ("too-much", Crashed, "more data"),
        ("too-little", Crashed, "ended"),
        ("frame-between-blocks", Crashed, "unexpected"),
        ("hangs", TookTooLong, "by force"),
        // Windows refuses both, so the worker ends instead of answering.
        ("takes-memory", Crashed, "ended"),
        ("starts-programs", Crashed, "ended"),
        // Never reads, so the client is stuck while it writes the image.
        ("deaf", Stopped, "cancelled"),
    ] {
        let (failure, time, worker) = try_worker(mode);
        assert_eq!(failure.kind, kind, "{mode}: {failure:?}");
        assert!(failure.detail.contains(detail), "{mode}: {failure:?}");
        assert!(!failure.detail.contains("fake-"), "{mode}: {failure:?}");
        assert_eq!(worker, None, "{mode}: a broken worker must not stay");
        assert!(time < Duration::from_secs(20), "{mode}: {time:?}");
        println!("broken worker {mode} ... ok");
    }
    #[cfg(windows)]
    a_worker_ends_with_its_parent(folder.path(), &program);
}

/// The worker is one that ignores everything, and the parent gets no chance to clean up.
#[cfg(windows)]
fn a_worker_ends_with_its_parent(folder: &std::path::Path, program: &std::path::Path) {
    use std::process::{Command, Stdio};
    let copy = folder.join("fake-parent.exe");
    std::fs::copy(program, &copy).unwrap();
    let mut parent = Command::new(copy).stdout(Stdio::piped()).spawn().unwrap();
    let mut line = String::new();
    let mut output = io::BufReader::new(parent.stdout.take().unwrap());
    io::BufRead::read_line(&mut output, &mut line).unwrap();
    let worker = line.trim().to_string();
    let exists = || {
        let filter = format!("PID eq {worker}");
        let list = Command::new("tasklist")
            .args(["/FI", &filter, "/NH"])
            .output();
        String::from_utf8_lossy(&list.unwrap().stdout).contains("fake-deaf")
    };
    assert!(exists(), "worker {worker}");
    parent.kill().unwrap();
    parent.wait().unwrap();
    assert!(wait_until(Duration::from_secs(10), || !exists()));
    println!("a worker ends with its parent ... ok");
}

/// Starts the deaf worker, prints its number and waits to be killed.
fn parent() -> ! {
    let deaf = std::env::current_exe()
        .unwrap()
        .with_file_name("fake-deaf.exe");
    let host = PluginHost::new(WorkerConfig::new(deaf));
    let effect = load(&host, "invert.wat", &["invert"]).effects().remove(0);
    std::thread::spawn(move || {
        effect.run(&picture(1000, 1000), &Values::new(), &JobContext::default())
    });
    assert!(wait_until(Duration::from_secs(20), || host
        .worker_id()
        .is_some()));
    println!("{}", host.worker_id().unwrap());
    std::thread::sleep(Duration::from_secs(60));
    exit(0)
}

fn fake(mode: &str) -> ! {
    match mode {
        "parent" => parent(),
        "child" => exit(0),
        _ => {}
    }
    let mut input = io::stdin().lock();
    let mut out = io::stdout().lock();
    let mut hello = Frame::read(&mut input).unwrap().unwrap();
    if mode == "greets-badly" {
        out.write_all(b"HTTP/1.1 200 OK\r\n\r\n").unwrap();
        out.flush().unwrap();
        exit(0);
    }
    if let (Frame::Hello { version, .. }, "other-version") = (&mut hello, mode) {
        *version = VERSION + 1;
    }
    hello.write(&mut out).unwrap();
    if mode == "deaf" {
        std::thread::sleep(Duration::from_secs(60));
        exit(0);
    }
    let Ok(Some(Frame::Run(run))) = Frame::read(&mut input) else {
        exit(1);
    };
    let size = run.width as usize * run.height as usize * 4;
    let mut left = run.module as usize + size;
    while left > 0 {
        match Frame::read(&mut input) {
            Ok(Some(Frame::Block(block))) => left -= block.len(),
            _ => exit(1),
        }
    }
    let id = run.id;
    let done = |out: &mut io::StdoutLock| Frame::Done { id }.write(out).unwrap();
    match mode {
        "oversized" => out.write_all(&[0xff, 0xff, 0xff, 0xff, 4]).unwrap(),
        "garbage" => out.write_all(&[0; 64]).unwrap(),
        "cut" => out.write_all(&[4, 0]).unwrap(),
        "wrong-id" => Frame::Done { id: id + 1 }.write(&mut out).unwrap(),
        "too-much" => {
            done(&mut out);
            for _ in 0..5 {
                let _ = write_block(&mut out, &vec![0; 1 << 20]);
            }
        }
        "too-little" => {
            done(&mut out);
            write_block(&mut out, &[0; 100]).unwrap();
        }
        "frame-between-blocks" => {
            done(&mut out);
            write_block(&mut out, &[0; 100]).unwrap();
            done(&mut out);
        }
        "takes-memory" => {
            let mut taken: Vec<Vec<u8>> = Vec::new();
            for _ in 0..40 {
                let mut part = Vec::new();
                if part.try_reserve_exact(64 << 20).is_err() {
                    exit(1);
                }
                taken.push(part);
            }
            done(&mut out);
            for block in vec![0; size].chunks(1 << 20) {
                write_block(&mut out, block).unwrap();
            }
        }
        "starts-programs" => {
            let copy = std::env::current_exe()
                .unwrap()
                .with_file_name("fake-child.exe");
            let started = std::process::Command::new(copy).spawn();
            if started.is_ok_and(|mut c| c.wait().is_ok_and(|s| s.success())) {
                // A success would be noticed as another failure than the expected one.
                Frame::Done { id: id + 1 }.write(&mut out).unwrap();
            }
        }
        "hangs" => std::thread::sleep(Duration::from_secs(60)),
        _ => {}
    }
    let _ = out.flush();
    exit(0)
}
