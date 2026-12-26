//! `mcp-setup`, with made-up programs and folders. The real settings of no assistant are touched.
#![cfg(windows)]
use serde_json::{json, Value};
use std::{path::Path, process::Command};

fn setup(root: &Path, target: &str) -> (bool, String) {
    let done = Command::new(env!("CARGO_BIN_EXE_spyglass-ai"))
        .args(["mcp-setup", target])
        .env("PATH", root.join("bin"))
        .env("APPDATA", root.join("roaming"))
        .env("LOCALAPPDATA", root.join("local"))
        .env("USERPROFILE", root)
        .env("SPYGLASS_DATA_DIR", root.join("data"))
        .output()
        .unwrap();
    let line: Value = serde_json::from_slice(&done.stdout).expect("one line of JSON");
    let ok = line["ok"].as_bool().unwrap();
    assert_eq!(done.status.success(), ok);
    (ok, line["message"].as_str().unwrap().to_owned())
}

#[test]
fn the_desktop_app_keeps_what_it_had() {
    let root = tempfile::tempdir().unwrap();
    let (ok, why) = setup(root.path(), "claude-desktop");
    assert!(!ok && why.contains("not found"), "{why}");
    let folder = root.path().join("roaming").join("Claude");
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join("claude_desktop_config.json");

    std::fs::write(&file, "{ broken").unwrap();
    let (ok, why) = setup(root.path(), "claude-desktop");
    assert!(!ok && why.contains("not changed"), "{why}");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "{ broken");

    let before = json!({ "theme": "dark", "mcpServers": { "other": { "command": "x" } } });
    std::fs::write(&file, before.to_string()).unwrap();
    let (ok, why) = setup(root.path(), "claude-desktop");
    assert!(ok, "{why}");
    let after: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!(after["theme"], "dark");
    assert_eq!(after["mcpServers"]["other"]["command"], "x");
    assert_eq!(after["mcpServers"]["spyglass"]["args"], json!(["mcp"]));
    let backup = folder.join("claude_desktop_config.backup.json");
    assert_eq!(std::fs::read_to_string(backup).unwrap(), before.to_string());
}

#[test]
fn command_line_programs_are_asked_to_add_it() {
    let root = tempfile::tempdir().unwrap();
    let bin = root.path().join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let (ok, why) = setup(root.path(), "codex");
    assert!(!ok && why.contains("not found"), "{why}");
    let said = root.path().join("said.txt");
    for name in ["claude", "codex"] {
        let script = format!("@echo off\r\necho {name} %*>>\"{}\"\r\n", said.display());
        std::fs::write(bin.join(format!("{name}.cmd")), script).unwrap();
    }
    assert!(setup(root.path(), "claude-code").0);
    assert!(setup(root.path(), "codex").0);
    let said = std::fs::read_to_string(said).unwrap();
    assert!(
        said.contains("claude mcp add --scope user spyglass --"),
        "{said}"
    );
    assert!(said.contains("codex mcp add spyglass --"), "{said}");

    let (ok, text) = setup(root.path(), "print");
    let config: Value = serde_json::from_str(&text).unwrap();
    assert!(ok);
    assert_eq!(config["mcpServers"]["spyglass"]["args"], json!(["mcp"]));
    assert!(!setup(root.path(), "word").0);
}
