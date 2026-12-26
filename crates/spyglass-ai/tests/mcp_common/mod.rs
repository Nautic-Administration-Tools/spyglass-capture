//! A conversation with the built program over its pipes, with a data folder of its own. It never
//! starts another program.
#![allow(dead_code)]
use serde_json::{json, Value};
use spyglass_core::{
    history::{History, Kind, NewEntry},
    paths::Paths,
    paths::Places,
    settings::Settings,
    Bitmap,
};
use std::{
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Command, Stdio},
    sync::mpsc,
    time::Duration,
};

pub const PATIENCE: Duration = Duration::from_secs(30);

pub struct World {
    pub dir: tempfile::TempDir,
    pub paths: Paths,
}

impl World {
    pub fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::choose(&Places {
            forced_data: Some(dir.path().join("data")),
            forced_captures: Some(dir.path().join("captures")),
            ..Places::default()
        })
        .unwrap();
        std::fs::create_dir_all(paths.data()).unwrap();
        std::fs::create_dir_all(dir.path().join("captures")).unwrap();
        Self { dir, paths }
    }

    pub fn rights(&self, change: impl FnOnce(&mut spyglass_core::ai::AgentRights)) {
        let mut settings = Settings::load(&self.paths.settings_file()).unwrap();
        change(&mut settings.ai.agents);
        settings.save(&self.paths.settings_file()).unwrap();
    }

    pub fn all_rights(&self) {
        self.rights(|r| {
            (r.on, r.look, r.work, r.capture, r.change) = (true, true, true, true, true)
        });
    }

    /// A small picture in the capture folder and in the history.
    pub fn capture(&self, name: &str) -> (i64, PathBuf) {
        let path = self.dir.path().join("captures").join(name);
        let mut image = Bitmap::new(60, 40);
        image.pixels_mut().fill(255);
        let bytes = spyglass_render::codec::encode(&image, spyglass_render::codec::Format::PngFast);
        std::fs::write(&path, bytes.unwrap()).unwrap();
        let history = History::open(&self.paths.history_file()).unwrap();
        let entry = NewEntry {
            path: path.clone(),
            time_ms: 1_700_000_000_000,
            kind: Kind::Image,
            width: 60,
            height: 40,
            app: "notes".into(),
            window_title: "Berth plan".into(),
        };
        (history.add(&entry).unwrap(), path)
    }

    pub fn start(&self) -> Assistant {
        let mut child = Command::new(env!("CARGO_BIN_EXE_spyglass-ai"))
            .arg("mcp")
            .env("SPYGLASS_DATA_DIR", self.paths.data())
            .env("SPYGLASS_CAPTURE_DIR", self.dir.path().join("captures"))
            .env("SPYGLASS_NO_START", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let input = child.stdin.take();
        let output = BufReader::new(child.stdout.take().unwrap());
        let (lines, heard) = mpsc::channel();
        std::thread::spawn(move || {
            for line in output.lines().map_while(Result::ok) {
                // Anything that is not a message breaks the protocol.
                let message = serde_json::from_str::<Value>(&line).expect("only JSON on stdout");
                if lines.send(message).is_err() {
                    break;
                }
            }
        });
        Assistant {
            child,
            input,
            heard,
            id: 0,
        }
    }
}

pub struct Assistant {
    pub child: Child,
    pub input: Option<ChildStdin>,
    heard: mpsc::Receiver<Value>,
    id: i64,
}

impl Assistant {
    pub fn send(&mut self, line: &[u8]) {
        let input = self.input.as_mut().unwrap();
        input.write_all(line).unwrap();
        input.write_all(b"\n").unwrap();
        input.flush().unwrap();
    }

    pub fn hear(&mut self) -> Value {
        self.heard.recv_timeout(PATIENCE).expect("an answer")
    }

    pub fn ask(&mut self, method: &str, params: Value) -> Value {
        self.id += 1;
        let message = json!({ "jsonrpc": "2.0", "id": self.id, "method": method,
                              "params": params });
        self.send(message.to_string().as_bytes());
        let answer = self.hear();
        assert_eq!(answer["id"], self.id, "{answer}");
        answer
    }

    /// The structured answer of a tool, or the sentence of its refusal.
    pub fn tool(&mut self, name: &str, arguments: Value) -> Result<Value, String> {
        let answer = self.ask(
            "tools/call",
            json!({ "name": name, "arguments": arguments }),
        );
        let result = &answer["result"];
        assert!(result.is_object(), "{answer}");
        if result["isError"] == true {
            return Err(result["content"][0]["text"].as_str().unwrap().to_owned());
        }
        Ok(result["structuredContent"].clone())
    }

    pub fn tool_names(&mut self) -> Vec<String> {
        let answer = self.ask("tools/list", json!({}));
        let tools = answer["result"]["tools"].as_array().unwrap();
        tools
            .iter()
            .map(|t| t["name"].as_str().unwrap().to_owned())
            .collect()
    }

    /// Closes its input, and it must end by itself.
    pub fn leave(mut self) {
        self.input = None;
        let end = std::time::Instant::now() + PATIENCE;
        while self.child.try_wait().unwrap().is_none() {
            assert!(std::time::Instant::now() < end, "did not end");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

impl Drop for Assistant {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}
