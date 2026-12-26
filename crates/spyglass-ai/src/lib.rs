//! The work behind text, descriptions and transcripts. One process looks after the queue; every
//! engine runs in a process of its own, which gives all its memory back by ending.
mod add;
mod ask;
mod child;
mod download;
mod kind;
mod live;
pub mod mcp;
mod name;
mod net;
mod online;
pub mod read;
mod scan;
mod speech;
mod steps;
mod tidy;
mod vision;
mod work;

use spyglass_core::paths::Paths;
use std::{ffi::OsString, process::ExitCode};

const HELP: &str = "spyglass-ai work                      do what waits in the queue, then end
spyglass-ai scan FOLDER...            look for new files in folders with rules
spyglass-ai add WHAT FILE...          WHAT is text, describe, transcribe or all; with --beside the
                                      text also comes beside the file (--beside=md, json or xml)
spyglass-ai tidy                      clear the history of captures whose files were deleted
spyglass-ai online status             whether the online service can be used
spyglass-ai mcp                       serve an AI assistant over standard input and output
spyglass-ai mcp-setup PROGRAM         add Spyglass to claude-code, claude-desktop or codex, or print
";

/// The first argument is the command. `read` and `speech` are for this program itself.
pub fn run(arguments: Vec<OsString>) -> ExitCode {
    let command = arguments
        .first()
        .and_then(|a| a.to_str())
        .unwrap_or_default()
        .to_owned();
    let rest = arguments.get(1..).unwrap_or_default();
    let done = match command.as_str() {
        "read" => read::serve(),
        "mcp" => Paths::find().and_then(|paths| mcp::serve(&paths)),
        "mcp-setup" => mcp::setup(rest),
        "speech" => speech::serve(),
        "work" => Paths::find().and_then(|paths| work::serve(&paths)),
        "scan" => Paths::find().and_then(|paths| scan::run(&paths, rest)),
        "add" => Paths::find().and_then(|paths| add::run(&paths, rest)),
        spyglass_core::ai::TIDY => Paths::find().and_then(|paths| tidy::run(&paths)),
        "online" => online::command(rest.first().and_then(|a| a.to_str()).unwrap_or_default()),
        _ => {
            print!("{HELP}");
            Ok(())
        }
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error:#}");
            ExitCode::FAILURE
        }
    }
}
