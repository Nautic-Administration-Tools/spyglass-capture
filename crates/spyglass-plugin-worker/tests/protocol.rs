//! The worker against a parent that breaks the rules or disappears.
mod common;
use common::*;
use spyglass_plugin_client::protocol::{write_block, Frame, Run, VERSION};
use std::{
    io::{Read, Write},
    process::{Child, Command, Stdio},
    time::Duration,
};

/// Ends the process when a test fails.
struct Guard(Child);
impl Drop for Guard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl Guard {
    fn start() -> Self {
        let child = Command::new(WORKER)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn();
        Self(child.unwrap())
    }
    fn send(&mut self, bytes: &[u8]) {
        // The worker may be gone already, which is what some tests want.
        let _ = self.0.stdin.as_mut().unwrap().write_all(bytes);
    }
    fn receive(&mut self) -> Frame {
        Frame::read(self.0.stdout.as_mut().unwrap())
            .unwrap()
            .unwrap()
    }
    fn exit_code(&mut self) -> Option<i32> {
        let mut code = None;
        let ended = wait_until(Duration::from_secs(10), || {
            code = self.0.try_wait().unwrap();
            code.is_some()
        });
        assert!(ended, "the worker is still running");
        code.unwrap().code()
    }
}

fn bytes(frame: Frame) -> Vec<u8> {
    let mut out = Vec::new();
    frame.write(&mut out).unwrap();
    out
}
fn hello(version: u16) -> Vec<u8> {
    bytes(Frame::Hello {
        version,
        idle: Duration::from_secs(30),
    })
}
fn run(module: &[u8], effect: &str) -> Vec<u8> {
    bytes(Frame::Run(Run {
        id: 5,
        module: module.len() as u32,
        effect: effect.into(),
        width: 2,
        height: 2,
        parallel: false,
        time_limit: Duration::from_secs(60),
        memory_limit: 1 << 20,
        settings: vec![],
    }))
}
fn block(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    write_block(&mut out, data).unwrap();
    out
}

#[test]
fn malformed_input_ends_the_worker_without_an_answer() {
    let module = wasm("invert.wat");
    let too_much = [run(&module, "invert"), block(&vec![0; module.len() + 1])].concat();
    let wrong_place = [run(&module, "invert"), hello(VERSION)].concat();
    let mut huge = run(&module, "invert");
    // Width and height directly follow the name.
    let width = huge.len() - 4 - 4 - 4 - 1 - 4 - 4;
    huge[width..width + 8].fill(0xff);
    for (name, input) in [
        ("oversized", vec![0xff, 0xff, 0xff, 0x7f, 4]),
        ("just too long", vec![1, 0, 0x10, 0, 4]),
        ("unknown kind", vec![0, 0, 0, 0, 200]),
        ("text", b"GET / HTTP/1.1\r\n\r\n".to_vec()),
        ("block without a request", block(&[1])),
        ("answer from the client", bytes(Frame::Done { id: 1 })),
        ("more data than announced", too_much),
        ("request inside a request", wrong_place),
        ("huge image", huge),
    ] {
        let mut worker = Guard::start();
        worker.send(&input);
        assert_eq!(worker.exit_code(), Some(2), "{name}");
        let mut answer = Vec::new();
        let output = worker.0.stdout.as_mut().unwrap();
        output.read_to_end(&mut answer).unwrap();
        assert!(answer.is_empty(), "{name}");
    }
}

#[test]
fn another_version_is_answered_and_refused() {
    let mut worker = Guard::start();
    worker.send(&hello(VERSION + 1));
    assert!(matches!(
        worker.receive(),
        Frame::Hello {
            version: VERSION,
            ..
        }
    ));
    assert_eq!(worker.exit_code(), Some(2));
}

#[test]
fn the_worker_ends_with_its_parent() {
    let mut idle = Guard::start();
    idle.send(&hello(VERSION));
    idle.receive();
    drop(idle.0.stdin.take());
    assert_eq!(idle.exit_code(), Some(0));

    let mut busy = Guard::start();
    let module = wasm("hostile.wat");
    busy.send(&run(&module, "loop"));
    busy.send(&block(&module));
    busy.send(&block(&[0; 16]));
    assert_eq!(busy.receive(), Frame::Progress { id: 5, percent: 40 });
    drop(busy.0.stdin.take());
    assert_eq!(busy.exit_code(), Some(0));
}

#[test]
fn cancel_works_before_the_image_is_complete() {
    let mut worker = Guard::start();
    let module = wasm("invert.wat");
    worker.send(&run(&module, "invert"));
    worker.send(&block(&module));
    worker.send(&block(&[0; 4]));
    worker.send(&bytes(Frame::Cancel { id: 5 }));
    assert!(matches!(worker.receive(), Frame::Failed { id: 5, .. }));
    // The conversation is in step again.
    worker.send(&hello(VERSION));
    assert!(matches!(worker.receive(), Frame::Hello { .. }));
}
