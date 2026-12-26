//! What happens to a file after its recording.
use spyglass_core::{audio::AudioSource, mp4, recording::Transcript};
use std::{
    fs,
    path::{Path, PathBuf},
    thread,
};

/// Queues the transcript and starts the worker. The recording is saved whatever happens here.
pub(super) fn ask_for(
    transcript: &Transcript,
    file: &Path,
    sources: Vec<(PathBuf, AudioSource)>,
    time_ms: i64,
    application: &str,
) {
    match transcript.queue(file, sources, time_ms, application) {
        Ok(_) => {
            if let Err(e) = spyglass_platform::work::start_ai_work() {
                eprintln!("The transcript waits, the worker did not start: {e}");
            }
        }
        Err(e) => eprintln!("The transcript could not be asked for: {e}"),
    }
}

pub(crate) fn discard_if_empty(path: &Path) {
    if fs::metadata(path).is_ok_and(|m| m.len() == 0) {
        let _ = fs::remove_file(path);
    }
}

/// Gives finished files their length and an index, so players can jump in them. One that cannot
/// have that stays as it was written, which plays too.
pub(super) fn settle<'a>(files: impl IntoIterator<Item = &'a Path>) {
    thread::scope(|scope| {
        for file in files {
            scope.spawn(move || {
                if let Err(e) = mp4::settle(file) {
                    eprintln!("A recording stays without an index: {e}");
                }
            });
        }
    });
}
