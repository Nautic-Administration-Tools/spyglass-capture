//! `spyglass-studio [home | history | settings | edit FILE | share FILE]`
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() -> std::process::ExitCode {
    let result = match std::env::var("SPYGLASS_DEMO") {
        // For developers, who have a console.
        Ok(view) => spyglass_app::demo::write(&view),
        Err(_) => spyglass_app::studio::start(std::env::args_os().skip(1)),
    };
    match result {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            tell(&e);
            std::process::ExitCode::FAILURE
        }
    }
}

/// There is no window and no console, so without this nothing at all would happen.
fn tell(error: &anyhow::Error) {
    spyglass_core::log::failed("The studio", format!("{error:#}"));
    eprintln!("{error:#}");
    if std::env::var_os("SPYGLASS_DEMO").is_none() {
        let text = spyglass_app::studio::start_failure(error);
        spyglass_platform::show_message("Spyglass Capture", &text);
    }
}
