//! Starts the resident. `spyglass capture.region` runs a command, also when Spyglass already runs.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() -> std::process::ExitCode {
    let argument = std::env::args().nth(1);
    if argument.as_deref() == Some(spyglass_resident::save_as::DIALOG) {
        return finish(spyglass_resident::save_as::dialog());
    }
    if argument.as_deref() == Some(spyglass_resident::setup::INSTALLER) {
        let action = std::env::args().nth(2);
        return finish(spyglass_resident::setup::run(action.as_deref()));
    }
    let result = match (
        std::env::var("SPYGLASS_DEMO"),
        std::env::var("SPYGLASS_MEASURE"),
    ) {
        (Ok(view), _) => spyglass_resident::demo::write(&view),
        (_, Ok(what)) => spyglass_resident::measure::run(&what),
        _ => {
            let result = spyglass_resident::app::start(argument.as_deref());
            if let Err(e) = &result {
                tell(e);
            }
            result
        }
    };
    finish(result)
}

/// There is no window and no console, so without this the program would just be gone.
fn tell(error: &anyhow::Error) {
    spyglass_core::log::failed("The program", format!("{error:#}"));
    let folder = spyglass_core::paths::Paths::find().map(|p| p.logs());
    let folder = folder.map_or(String::new(), |f| {
        format!("\n\nThe log for a report is in {}.", f.display())
    });
    let text = format!("{error}.\n\nCaptures that were saved before are safe. Start Spyglass Capture again.{folder}");
    spyglass_platform::show_message("Spyglass Capture", &text);
}

fn finish(result: anyhow::Result<()>) -> std::process::ExitCode {
    match result {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e:#}");
            std::process::ExitCode::FAILURE
        }
    }
}
