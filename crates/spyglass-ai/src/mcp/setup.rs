//! `spyglass-ai mcp-setup`: adds Spyglass to an assistant in the way that program offers.
use anyhow::{anyhow, bail, Context, Result};
use serde_json::{json, Value};
use spyglass_core::files;
use std::{
    ffi::{OsStr, OsString},
    path::{Path, PathBuf},
    process::Command,
};

const NAME: &str = "spyglass";
const DESKTOP_FILE: &str = "claude_desktop_config.json";

/// Prints one line of JSON: whether it worked, and a sentence.
pub fn run(arguments: &[OsString]) -> Result<()> {
    let target = arguments
        .first()
        .and_then(|a| a.to_str())
        .unwrap_or_default();
    let done = setup(target);
    let ok = done.is_ok();
    let message = done.unwrap_or_else(|e| format!("{e:#}"));
    println!("{}", json!({ "ok": ok, "message": message }));
    if ok {
        Ok(())
    } else {
        Err(anyhow!(message))
    }
}

fn setup(target: &str) -> Result<String> {
    let mut program = std::env::current_exe().context("The path of Spyglass is not known")?;
    let store = spyglass_core::paths::from_store();
    if store {
        program = spyglass_core::paths::store_alias("spyglass-ai.exe")
            .context("The path of Spyglass is not known")?;
    }
    match target {
        "claude-code" => command_line("claude", "Claude Code", &["--scope", "user"], &program),
        "codex" => command_line("codex", "Codex", &[], &program),
        // Windows would keep the changed file to Spyglass, and Claude would not see it.
        "claude-desktop" if store => bail!(
            "Spyglass from the Microsoft Store may not change the settings of the Claude app. \
             Choose Copy the configuration, and paste it there"
        ),
        "claude-desktop" => desktop(&program),
        "print" => Ok(serde_json::to_string_pretty(
            &json!({ "mcpServers": { NAME: server(&program) } }),
        )?),
        _ => bail!("Say claude-code, claude-desktop, codex or print"),
    }
}

fn server(program: &Path) -> Value {
    json!({ "command": program.to_string_lossy(), "args": ["mcp"] })
}

/// A program on the PATH. Only whole folders count, so nothing is taken from the current one.
fn find(name: &str) -> Option<PathBuf> {
    let endings: &[&str] = if cfg!(windows) {
        &[".exe", ".cmd", ".bat"]
    } else {
        &[""]
    };
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .filter(|folder| folder.is_absolute())
        .flat_map(|folder| {
            endings
                .iter()
                .map(move |end| folder.join(format!("{name}{end}")))
        })
        .find(|file| file.is_file())
}

fn command_line(name: &str, title: &str, options: &[&str], program: &Path) -> Result<String> {
    let tool = find(name).with_context(|| {
        format!("{title} was not found. Install it, or add Spyglass by hand with: {name} mcp add")
    })?;
    let call = |arguments: &[&OsStr]| {
        Command::new(&tool)
            .args(arguments)
            .stdin(std::process::Stdio::null())
            .output()
            .with_context(|| format!("{title} could not be started"))
    };
    let mut add: Vec<&OsStr> = vec!["mcp".as_ref(), "add".as_ref()];
    add.extend(options.iter().map(|o| OsStr::new(*o)));
    add.extend([
        NAME.as_ref(),
        "--".as_ref(),
        program.as_os_str(),
        "mcp".as_ref(),
    ]);
    let mut done = call(&add)?;
    let said = |o: &std::process::Output| {
        let text = [&o.stderr[..], &o.stdout[..]].concat();
        String::from_utf8_lossy(&text).trim().to_owned()
    };
    // An earlier copy of Spyglass can be there, with another path.
    if !done.status.success() && said(&done).contains("already exists") {
        let mut remove: Vec<&OsStr> = vec!["mcp".as_ref(), "remove".as_ref()];
        remove.extend(options.iter().map(|o| OsStr::new(*o)));
        remove.push(NAME.as_ref());
        call(&remove)?;
        done = call(&add)?;
    }
    if !done.status.success() {
        let why: String = said(&done).chars().take(400).collect();
        bail!("{title} did not add Spyglass: {why}");
    }
    Ok(format!(
        "Spyglass was added to {title}. Start {title} again."
    ))
}

/// The folders where the Claude desktop app keeps its settings. The one from the Store has its own.
fn desktop_folder() -> Option<PathBuf> {
    let folder = |name: &str| std::env::var_os(name).map(PathBuf::from);
    let store = folder("LOCALAPPDATA").and_then(|local| {
        let packages = std::fs::read_dir(local.join("Packages")).ok()?;
        packages
            .flatten()
            .filter(|p| p.file_name().to_string_lossy().starts_with("Claude_"))
            .map(|p| p.path().join("LocalCache").join("Roaming").join("Claude"))
            .find(|p| p.is_dir())
    });
    store.or_else(|| {
        let usual = folder("APPDATA")?.join("Claude");
        usual.is_dir().then_some(usual)
    })
}

/// Adds one server and leaves the rest as it is. A file that is not JSON is not touched.
fn desktop(program: &Path) -> Result<String> {
    let folder = desktop_folder().context(
        "The Claude desktop app was not found. Install it and start it once, then try again",
    )?;
    let file = folder.join(DESKTOP_FILE);
    let before = match std::fs::read(&file) {
        Ok(bytes) => Some(bytes),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(e).context("The settings of Claude cannot be read"),
    };
    let broken = || {
        format!(
            "{} is not valid, so it was not changed. Repair it, or add Spyglass by hand",
            file.display()
        )
    };
    let mut config: Value = match &before {
        None => json!({}),
        Some(bytes) => {
            let text = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
            match text.iter().all(u8::is_ascii_whitespace) {
                true => json!({}),
                false => serde_json::from_slice(text).with_context(broken)?,
            }
        }
    };
    let servers = config
        .as_object_mut()
        .with_context(broken)?
        .entry("mcpServers")
        .or_insert_with(|| json!({}));
    servers
        .as_object_mut()
        .with_context(broken)?
        .insert(NAME.into(), server(program));
    if let Some(bytes) = &before {
        files::write_new(&folder, "claude_desktop_config.backup", "json", bytes)
            .context("No backup could be made, so nothing was changed")?;
    }
    let mut text = serde_json::to_string_pretty(&config)?;
    text.push('\n');
    files::write_atomic(&file, text.as_bytes()).context("The settings of Claude were not saved")?;
    Ok("Spyglass was added to the Claude desktop app. Close it fully and start it again.".into())
}
