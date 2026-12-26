//! llama.cpp with the vision model, as a server that only this program can reach. The pictures and
//! answers stay on this computer.
use crate::{
    ask::{Question, Reader},
    live::{Live, Step, Trouble},
};
use base64::{prelude::BASE64_STANDARD, Engine};
use serde_json::{json, Value};
use spyglass_core::ai::Part;
use spyglass_platform::work::{memory_of, Share, Together};
use std::{
    fs,
    io::{self, Read, Write},
    net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

/// Some drivers prepare programs for the graphics card for a long time, but not longer than this.
const START: Duration = Duration::from_secs(120);
/// For one answer on a slow processor.
const ANSWER: Duration = Duration::from_secs(1200);
/// Remembers that the graphics card failed with this engine, so that it is not tried every time.
const NO_CARD: &str = "graphics-card-failed";

pub struct Vision {
    server: Child,
    _group: Together,
    port: u16,
    key: String,
}

impl Vision {
    /// Uses the graphics card when that works, and otherwise the processor.
    pub fn start(
        ai: &Path,
        card: bool,
        share: Share,
        threads: usize,
        live: &mut Live,
    ) -> Step<Self> {
        live.tell("Loading the vision model", 0, 0);
        let note = Part::VisionEngine.folder(ai).join(NO_CARD);
        if card && !note.exists() {
            match Self::start_on(ai, true, share, threads, live) {
                Ok(this) => return Ok(this),
                Err(Trouble::Cancelled) => return Err(Trouble::Cancelled),
                Err(Trouble::Failed(_)) => {
                    let _ = fs::write(&note, b"");
                }
            }
        }
        Self::start_on(ai, false, share, threads, live)
    }

    fn start_on(
        ai: &Path,
        card: bool,
        share: Share,
        threads: usize,
        live: &mut Live,
    ) -> Step<Self> {
        let (engine, model) = (Part::VisionEngine.folder(ai), Part::Vision.folder(ai));
        // Free now, and taken again at once. When somebody is faster, the key does not fit.
        let port = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?
            .local_addr()?
            .port();
        let key = secret()?;
        let mut command = Command::new(engine.join("llama-server.exe"));
        command
            .current_dir(&engine)
            .arg("-m")
            .arg(model.join("model.gguf"))
            .arg("--mmproj")
            .arg(model.join("mmproj.gguf"))
            .args(["--host", "127.0.0.1", "--port", &port.to_string()])
            .args([
                "-c",
                "8192",
                "-np",
                "1",
                "-cram",
                "0",
                // Half the memory for what it remembers, without a visible difference.
                "-fa",
                "on",
                "-ctk",
                "q8_0",
                "-ctv",
                "q8_0",
                "--image-max-tokens",
                "1536",
            ])
            .args([
                "--no-ui",
                "--no-slots",
                "--offline",
                "-t",
                &threads.to_string(),
            ])
            .args(match card {
                true => ["-ngl", "99"],
                false => ["-dev", "none"],
            })
            // On the command line every program could read it.
            .env("LLAMA_API_KEY", &key)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let group = Together::new()?;
        let server = group.start(&mut command, share)?;
        let mut this = Self {
            server,
            _group: group,
            port,
            key,
        };
        let start = Instant::now();
        loop {
            live.check()?;
            if this.server.try_wait()?.is_some() || start.elapsed() > START {
                return Err(Trouble::say("The vision model could not be started"));
            }
            if this
                .call("GET", "/health", b"", Duration::from_secs(2), live)
                .is_ok_and(|a| a.0 == 200)
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        let memory = memory_of(&this.server);
        live.status.loaded = Some((Part::Vision.about().name.into(), memory));
        live.write();
        Ok(this)
    }

    /// A few lines instead of an HTTP library: no proxy, no redirect, no other address is possible.
    fn call(
        &mut self,
        method: &str,
        path: &str,
        body: &[u8],
        patience: Duration,
        live: &mut Live,
    ) -> Step<(u16, Vec<u8>)> {
        let address = SocketAddr::from((Ipv4Addr::LOCALHOST, self.port));
        let mut line = TcpStream::connect_timeout(&address, Duration::from_secs(2))?;
        line.set_read_timeout(Some(Duration::from_millis(300)))?;
        line.set_write_timeout(Some(Duration::from_secs(30)))?;
        let head = format!(
            "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {}\r\n\
             Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            self.key,
            body.len()
        );
        line.write_all(head.as_bytes())?;
        line.write_all(body)?;
        let start = Instant::now();
        let mut answer = Vec::new();
        let mut buffer = [0; 16 << 10];
        loop {
            if live.must_stop() {
                return Err(Trouble::Cancelled);
            }
            match line.read(&mut buffer) {
                Ok(0) => break,
                Ok(count) => answer.extend_from_slice(&buffer[..count]),
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                    ) =>
                {
                    if start.elapsed() > patience {
                        return Err(Trouble::say("The vision model took too long"));
                    }
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(_) => return Err(Trouble::say("The vision model stopped unexpectedly")),
            }
        }
        parse(&answer).ok_or(Trouble::say("The vision model stopped unexpectedly"))
    }
}

/// Where a value may be null, an empty text is not allowed. The small model chose that when it wanted
/// to write a bare number.
fn not_empty(schema: &Value) -> Value {
    let mut schema = schema.clone();
    let of = |schema: &mut Value| *schema = not_empty(schema);
    match &mut schema {
        Value::Object(parts) => {
            parts.values_mut().for_each(of);
            let kinds = parts.get("type").and_then(Value::as_array);
            if kinds.is_some_and(|k| k.contains(&json!("string")) && k.contains(&json!("null"))) {
                parts.insert("minLength".into(), json!(1));
            }
        }
        Value::Array(parts) => parts.iter_mut().for_each(of),
        _ => {}
    }
    schema
}

fn secret() -> Step<String> {
    let mut bytes = [0; 24];
    getrandom::fill(&mut bytes).map_err(|e| Trouble::say(e.to_string()))?;
    Ok(crate::download::hex(&bytes))
}

fn parse(answer: &[u8]) -> Option<(u16, Vec<u8>)> {
    let end = answer.windows(4).position(|w| w == b"\r\n\r\n")?;
    let head = String::from_utf8_lossy(&answer[..end]).to_lowercase();
    let status = head.split(' ').nth(1)?.parse().ok()?;
    let body = &answer[end + 4..];
    if !head.contains("transfer-encoding: chunked") {
        return Some((status, body.to_vec()));
    }
    let (mut rest, mut whole) = (body, Vec::new());
    loop {
        let line = rest.windows(2).position(|w| w == b"\r\n")?;
        let size = std::str::from_utf8(&rest[..line])
            .ok()?
            .split(';')
            .next()?
            .trim();
        let size = usize::from_str_radix(size, 16).ok()?;
        if size == 0 {
            return Some((status, whole));
        }
        whole.extend_from_slice(rest.get(line + 2..line + 2 + size)?);
        rest = rest.get(line + 4 + size..)?;
    }
}

pub fn encoded(path: &PathBuf) -> Step<String> {
    Ok(BASE64_STANDARD.encode(fs::read(path)?))
}

impl Reader for Vision {
    fn name(&self) -> String {
        Part::Vision.about().name.into()
    }

    fn ask(&mut self, question: &Question, live: &mut Live) -> Step<String> {
        let mut content = Vec::new();
        for picture in &question.pictures {
            let url = format!("data:image/png;base64,{}", encoded(picture)?);
            content.push(json!({ "type": "image_url", "image_url": { "url": url } }));
        }
        content.push(json!({ "type": "text", "text": question.text }));
        let mut body = json!({
            "messages": [
                { "role": "system", "content": question.role },
                { "role": "user", "content": content },
            ],
            "max_tokens": question.most_words * 3 / 2,
            "temperature": 0,
            // The next question is often about the same picture, which comes first for that reason.
            "cache_prompt": true,
        });
        if let Some(schema) = &question.schema {
            body["response_format"] = json!({
                "type": "json_schema",
                "json_schema": { "name": "answer", "strict": true, "schema": not_empty(schema) },
            });
        }
        let body = body.to_string().into_bytes();
        let (status, answer) = self.call("POST", "/v1/chat/completions", &body, ANSWER, live)?;
        let memory = memory_of(&self.server);
        live.status.loaded = Some((self.name(), memory));
        let answer: Value = serde_json::from_slice(&answer).unwrap_or_default();
        let choice = &answer["choices"][0];
        match choice["message"]["content"].as_str() {
            Some(text) if status == 200 => Ok(text.to_owned()),
            _ => Err(Trouble::say(match status {
                400 => "This file is too large for the vision model",
                _ => "The vision model could not read this file",
            })),
        }
    }
}

impl Drop for Vision {
    fn drop(&mut self) {
        let _ = self.server.kill();
        let _ = self.server.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_that_may_be_null_is_never_an_empty_text() {
        let cell = json!({ "type": ["string", "null"] });
        let schema = json!({ "properties": { "amount": cell, "title": { "type": "string" } } });
        let sent = not_empty(&schema);
        assert_eq!(sent["properties"]["amount"]["minLength"], 1);
        assert_eq!(sent["properties"]["title"], json!({ "type": "string" }));
    }

    #[test]
    fn both_kinds_of_answers_are_read() {
        let plain = b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nhi";
        assert_eq!(parse(plain), Some((200, b"hi".to_vec())));
        let parts = b"HTTP/1.1 503 X\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\nA;x\r\n0123456789\r\n0\r\n\r\n";
        assert_eq!(parse(parts), Some((503, b"abc0123456789".to_vec())));
        assert_eq!(
            parse(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nFF\r\nabc"),
            None
        );
        assert_eq!(parse(b""), None);
    }
}
