//! `spyglass-ai add`: the Explorer menu and scripts put files in the queue.
use crate::kind;
use anyhow::{bail, Result};
use spyglass_core::{
    ai::{
        parts::{missing, needed},
        Format, Queue, Want, Work,
    },
    paths::Paths,
    settings::Settings,
};
use std::{
    ffi::{OsStr, OsString},
    path::Path,
};

/// `add WHAT [--beside] FILE...`. With `--beside` the text also comes beside each file, in the format
/// of the settings, and the file gets a place in the history.
pub fn run(paths: &Paths, arguments: &[OsString]) -> Result<()> {
    let settings = Settings::load(&paths.settings_file())
        .unwrap_or_default()
        .ai;
    let mut arguments = arguments.iter();
    let what = arguments
        .next()
        .and_then(|a| a.to_str())
        .unwrap_or_default();
    let (options, files): (Vec<&OsString>, Vec<_>) =
        arguments.partition(|a| a.to_string_lossy().starts_with("--"));
    let mut beside = None;
    for option in options {
        beside = Some(match option.to_str() {
            Some("--beside") => settings.format,
            Some("--beside=md") => Format::Md,
            Some("--beside=json") => Format::Json,
            Some("--beside=xml") => Format::Xml,
            _ => bail!("Unknown option {}", option.display()),
        });
    }
    if files.is_empty() {
        bail!("Which file?");
    }
    let queue = Queue::new(paths.ai());
    let mut ask_first = false;
    for file in files {
        let Some(work) = work(what, file, beside)? else {
            eprintln!(
                "{} is skipped: Spyglass cannot do this with it",
                file.display()
            );
            continue;
        };
        let parts = missing(&needed(&work, &settings, false), &paths.ai());
        ask_first |= parts.iter().any(|p| !p.is_agreed(&paths.ai()));
        println!("{}", queue.add(work)?);
    }
    if ask_first {
        // The window says what has to be downloaded. The files wait until then.
        open_studio()?;
    }
    spyglass_platform::work::start_ai_work()?;
    Ok(())
}

fn work(what: &str, file: &OsStr, beside: Option<Format>) -> Result<Option<Work>> {
    let file = std::path::absolute(Path::new(file))?;
    if !file.is_file() {
        bail!("{} was not found", file.display());
    }
    let Some(kind) = kind::of(&file) else {
        return Ok(None);
    };
    let want = match what {
        "text" => vec![Want::Text],
        "describe" => vec![Want::Describe],
        "transcribe" => vec![Want::Transcript],
        "all" => kind.all(),
        _ => bail!("Say text, describe, transcribe or all"),
    };
    if want
        .iter()
        .any(|w| (*w == Want::Transcript) != kind.is_heard())
    {
        return Ok(None);
    }
    Ok(Some(Work {
        file,
        want,
        beside,
        in_history: true,
        ..Default::default()
    }))
}

fn open_studio() -> Result<()> {
    let name = format!("spyglass-studio{}", std::env::consts::EXE_SUFFIX);
    let program = std::env::current_exe()?.with_file_name(name);
    if program.is_file() {
        std::process::Command::new(program).arg("work").spawn()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_get_only_what_they_can_have() {
        let folder = tempfile::tempdir().unwrap();
        let file = |name: &str| {
            let path = folder.path().join(name);
            std::fs::write(&path, b"x").unwrap();
            path.into_os_string()
        };
        let want = |what, name: &str| work(what, &file(name), None).unwrap().map(|w| w.want);
        assert_eq!(want("text", "a.PNG"), Some(vec![Want::Text]));
        assert_eq!(want("all", "a.pdf"), Some(vec![Want::Text, Want::Describe]));
        assert_eq!(want("all", "a.mp4"), Some(vec![Want::Transcript]));
        assert_eq!(want("transcribe", "a.png"), None);
        assert_eq!(want("text", "a.exe"), None);
        assert!(work("dance", &file("a.png"), None).is_err());
        assert!(work("text", OsStr::new("nowhere.png"), None).is_err());
    }
}
