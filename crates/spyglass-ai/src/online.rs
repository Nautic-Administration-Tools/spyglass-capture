//! The online service that the user chose, for pictures and pages. ChatGPT works through the Codex
//! program of OpenAI, where the user signed in with their own subscription; Spyglass never sees that
//! sign-in. Claude works with a key of the Claude API: Anthropic does not let other programs use a
//! Claude subscription, so for that Claude itself connects to Spyglass (see `mcp`).
use crate::{
    ask::{Question, Reader},
    live::{Live, Step, Trouble},
    vision::encoded,
};
use serde_json::{json, Value};
use spyglass_core::ai::{Online, OnlineService};
use spyglass_platform::work::{Share, Together};
use std::{
    env, fs,
    io::Write,
    path::PathBuf,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

/// Where the key is in the credential store of Windows.
pub const KEY_OWNER: &str = "ai.claude";
pub const KEY_FIELD: &str = "key";
/// Used when the user chose none.
const CLAUDE_MODEL: &str = "claude-opus-5-6";
const PATIENCE: Duration = Duration::from_secs(600);

pub fn reader(service: OnlineService, choice: &Online) -> Step<Box<dyn Reader>> {
    let model = choice.model.trim().to_owned();
    match service {
        OnlineService::ChatGpt => {
            let program = codex().ok_or(Trouble::say(
                "ChatGPT needs the Codex program of OpenAI, which is not on this computer",
            ))?;
            Ok(Box::new(Codex { program, model }))
        }
        OnlineService::Claude => {
            let store = spyglass_platform::secret_store();
            let key = store
                .get(KEY_OWNER, KEY_FIELD)
                .ok()
                .flatten()
                .filter(|k| !k.is_empty());
            let key = key.ok_or(Trouble::say(
                "Claude needs a key. Add it in Settings, Text and AI",
            ))?;
            let model = if model.is_empty() {
                CLAUDE_MODEL.into()
            } else {
                model
            };
            Ok(Box::new(Claude { key, model }))
        }
    }
}

struct Codex {
    program: PathBuf,
    model: String,
}

/// On the path, or where its installer puts it. A folder that is not absolute is never searched.
pub fn codex() -> Option<PathBuf> {
    let mut folders: Vec<PathBuf> = env::var_os("PATH")
        .map(|p| env::split_paths(&p).filter(|f| f.is_absolute()).collect())
        .unwrap_or_default();
    if let Some(local) = env::var_os("LOCALAPPDATA") {
        folders.push(PathBuf::from(local).join("Programs/OpenAI/Codex/bin"));
    }
    if let Some(roaming) = env::var_os("APPDATA") {
        folders.push(PathBuf::from(roaming).join("npm"));
    }
    let names = ["codex.exe", "codex.cmd"];
    folders
        .iter()
        .flat_map(|f| names.map(|n| f.join(n)))
        .find(|p| p.is_file())
}

/// What an assistant could do besides answering. It has to look at a picture and nothing else.
const OFF: [&str; 8] = [
    "shell_tool",
    "unified_exec",
    "apps",
    "plugins",
    "hooks",
    "browser_use",
    "computer_use",
    "image_generation",
];

impl Reader for Codex {
    fn name(&self) -> String {
        match self.model.as_str() {
            "" => "ChatGPT (online)".into(),
            model => format!("ChatGPT {model} (online)"),
        }
    }

    fn ask(&mut self, question: &Question, live: &mut Live) -> Step<String> {
        // Empty, so there is nothing else to read, and gone afterwards.
        let folder = Scratch::new()?;
        let (schema, answer) = (folder.0.join("schema.json"), folder.0.join("answer.txt"));
        let mut command = Command::new(&self.program);
        command.args([
            "exec",
            "--ephemeral",
            "--ignore-user-config",
            "--ignore-rules",
        ]);
        command.args(["--skip-git-repo-check", "--sandbox", "read-only"]);
        command.args([
            "--web-search",
            "disabled",
            "--no-subagents",
            "--color",
            "never",
        ]);
        for feature in OFF {
            command.args(["--disable", feature]);
        }
        if !self.model.is_empty() {
            command.args(["--model", &self.model]);
        }
        if let Some(value) = &question.schema {
            fs::write(&schema, value.to_string())?;
            command.arg("--output-schema").arg(&schema);
        }
        for picture in &question.pictures {
            command.arg("--image").arg(picture);
        }
        command
            .arg("--output-last-message")
            .arg(&answer)
            .arg("--cd")
            .arg(&folder.0)
            .arg("-");
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        command.current_dir(&folder.0);
        let group = Together::new()?;
        let mut codex = group.start(&mut command, Share::Balanced)?;
        if let Some(mut input) = codex.stdin.take() {
            let text = format!(
                "{}\nAnswer directly, without tools.\n\n{}",
                question.role, question.text
            );
            // On its own thread, because a program that does not read would hold up the user. When it
            // ended already, its result says why.
            std::thread::spawn(move || input.write_all(text.as_bytes()));
        }
        let start = Instant::now();
        let status = loop {
            if let Some(status) = codex.try_wait()? {
                break status;
            }
            if live.must_stop() || start.elapsed() > PATIENCE {
                drop(group);
                let _ = codex.wait();
                live.check()?;
                return Err(Trouble::say("ChatGPT did not answer in time"));
            }
            std::thread::sleep(Duration::from_millis(100));
        };
        match fs::read_to_string(&answer) {
            Ok(text) if status.success() => Ok(text),
            _ => Err(Trouble::say(match status_of_codex(&self.program).1 {
                false => "You are not signed in to ChatGPT. Sign in again in Settings, Text and AI",
                true => "ChatGPT gave no answer. The limit of your subscription may be reached",
            })),
        }
    }
}

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Step<Self> {
        let mut bytes = [0; 8];
        getrandom::fill(&mut bytes).map_err(|e| Trouble::say(e.to_string()))?;
        let folder = env::temp_dir().join(format!("spyglass-{}", crate::download::hex(&bytes)));
        fs::create_dir(&folder)?;
        Ok(Self(folder))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn quiet(program: &PathBuf, arguments: &[&str]) -> Command {
    let mut command = Command::new(program);
    command
        .args(arguments)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const NO_CONSOLE: u32 = 0x0800_0000;
        command.creation_flags(NO_CONSOLE);
    }
    command
}

/// What it says about the sign-in, and whether there is one. Asks nothing on the internet.
fn status_of_codex(program: &PathBuf) -> (String, bool) {
    let Ok(output) = quiet(program, &["login", "status"]).output() else {
        return (String::new(), false);
    };
    let said = [output.stdout, output.stderr].concat();
    let said = String::from_utf8_lossy(&said);
    let line = said
        .lines()
        .find(|l| l.contains("ogged in"))
        .unwrap_or_default()
        .trim()
        .to_owned();
    (line, output.status.success())
}

/// For the settings page: `status` or `sign-in`.
pub fn command(what: &str) -> anyhow::Result<()> {
    let program = codex();
    if what == "sign-in" {
        let program = program
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("The Codex program was not found"))?;
        // Opens the browser. The sign-in stays between the user, OpenAI and that program.
        let done = quiet(program, &["login"]).status()?;
        anyhow::ensure!(done.success(), "The sign-in was not finished");
    }
    let (detail, signed_in) = program.as_ref().map(status_of_codex).unwrap_or_default();
    let found = json!({
        "service": "chatgpt", "installed": program.is_some(), "signed_in": signed_in, "detail": detail,
    });
    println!("{found}");
    Ok(())
}

struct Claude {
    key: String,
    model: String,
}

impl Claude {
    fn request(&self, question: &Question) -> Step<Value> {
        let mut content = Vec::new();
        for picture in &question.pictures {
            let source =
                json!({ "type": "base64", "media_type": "image/png", "data": encoded(picture)? });
            content.push(json!({ "type": "image", "source": source }));
        }
        content.push(json!({ "type": "text", "text": question.text }));
        let mut output = json!({ "effort": "low" });
        if let Some(schema) = &question.schema {
            output["format"] = json!({ "type": "json_schema", "schema": schema });
        }
        Ok(json!({
            "model": self.model,
            "max_tokens": 16000,
            "system": question.role,
            "output_config": output,
            // A picture that is refused by mistake goes to another model of the same company.
            "fallbacks": "default",
            "messages": [{ "role": "user", "content": content }],
        }))
    }
}

/// The text of an answer, or why there is none.
fn claude_answer(status: u16, answer: &Value) -> Step<String> {
    let problem = match (status, answer["stop_reason"].as_str().unwrap_or_default()) {
        (200, "end_turn" | "stop_sequence") => {
            let blocks = answer["content"].as_array().into_iter().flatten();
            let mut text = blocks
                .filter(|b| b["type"] == "text")
                .filter_map(|b| b["text"].as_str());
            // Nothing to read is an answer too.
            return Ok(text.next_back().unwrap_or_default().to_owned());
        }
        (200, "max_tokens") => "This page has too much text for one answer",
        (200, "refusal") => "Claude did not want to read this file",
        (200, _) => "Claude gave no usable answer. Try again",
        (401 | 403, _) => "The key for Claude is not accepted. Check it in Settings, Text and AI",
        (404, _) => {
            "Claude does not know the model that you chose. Check it in Settings, Text and AI"
        }
        (413, _) => "This file is too large for Claude",
        (429 | 529, _) => "Claude is busy or your limit is reached. Try again later",
        (400, _) => {
            "Claude did not accept the request. Check the model and the credit of your account"
        }
        _ => "Claude cannot be used right now. Try again later",
    };
    Err(Trouble::say(problem))
}

impl Reader for Claude {
    fn name(&self) -> String {
        format!("{} (online)", self.model)
    }

    fn ask(&mut self, question: &Question, live: &mut Live) -> Step<String> {
        const ADDRESS: &str = "https://api.anthropic.com/v1/messages";
        let body = self.request(question)?.to_string();
        let key = self.key.clone();
        // On its own thread, so that the user can stop while it waits.
        let (tell, answer) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let agent = crate::net::agent(ADDRESS, 0);
            let result = agent
                .post(ADDRESS)
                .config()
                .http_status_as_error(false)
                .build()
                .header("x-api-key", key)
                .header("anthropic-version", "2026-10-21")
                .header("anthropic-beta", "server-side-fallback-2026-07-01")
                .header("content-type", "application/json")
                .send(body)
                .and_then(|mut a| Ok((a.status().as_u16(), a.body_mut().read_to_string()?)));
            let _ = tell.send(result);
        });
        loop {
            live.check()?;
            match answer.recv_timeout(Duration::from_millis(200)) {
                Ok(Ok((status, text))) => {
                    return claude_answer(status, &serde_json::from_str(&text).unwrap_or_default())
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                _ => {
                    let text = "Claude cannot be reached. Check the internet connection";
                    return Err(Trouble::say(text));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_and_problems_of_claude_become_text_and_sentences() {
        let answer =
            |stop: &str, content: Value| json!({ "stop_reason": stop, "content": content });
        let good = answer(
            "end_turn",
            json!([{ "type": "thinking", "thinking": "" }, { "type": "text", "text": "{}" }]),
        );
        assert_eq!(claude_answer(200, &good).unwrap(), "{}");
        assert_eq!(
            claude_answer(200, &answer("end_turn", json!([]))).unwrap(),
            ""
        );
        for stop in ["refusal", "max_tokens", "schema_enforcement_failed"] {
            assert!(
                claude_answer(200, &answer(stop, json!([]))).is_err(),
                "{stop}"
            );
        }
        assert!(claude_answer(401, &Value::Null)
            .unwrap_err()
            .to_string()
            .contains("key"));
    }

    #[test]
    fn a_request_holds_the_picture_the_schema_and_no_key() {
        let folder = tempfile::tempdir().unwrap();
        let picture = folder.path().join("a.png");
        fs::write(&picture, b"abc").unwrap();
        let claude = Claude {
            key: "secret".into(),
            model: CLAUDE_MODEL.into(),
        };
        let question = Question {
            role: "Read",
            text: "What?".into(),
            pictures: vec![picture],
            schema: Some(json!({ "type": "object" })),
            most_words: 10,
        };
        let body = claude.request(&question).unwrap();
        assert_eq!(body["messages"][0]["content"][0]["source"]["data"], "YWJj");
        assert_eq!(body["output_config"]["format"]["type"], "json_schema");
        assert!(!body.to_string().contains("secret"));
    }
}
