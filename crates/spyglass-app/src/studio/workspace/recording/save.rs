//! "Save as a new recording" writes the edit to a file beside the original, which stays as it is.
//! "Overwrite" puts it in the place of the original. The transcript is cut along.
use crate::{ai, overwrite, services::Services};
use spyglass_core::{
    ai::{Reading, State},
    files,
    history::{Entry, History, Kind, NewEntry},
    job::JobContext,
    log,
    registry::Problem,
    sound::{Edit, Render},
};
use spyglass_platform::sound::{SoundFile, SoundWriter, CHANNELS, RATE};
use std::path::Path;

fn problem(why: impl Into<String>) -> Problem {
    let why = why.into();
    Problem::new(
        format!("The new recording could not be saved. {why}. Your changes are still here."),
        why.clone(),
    )
}

/// What was saved, and what to say about it.
pub type Saved = (Entry, String);

/// Writes over the recording itself. `None`: the user cancelled.
pub fn overwrite(
    services: &Services,
    entry: &Entry,
    edit: &Edit,
    job: &JobContext,
    draw: &dyn Fn(),
) -> Result<Option<Saved>, Problem> {
    let path = &entry.path;
    let failed = |why: String| {
        let text = format!(
            "The recording was not overwritten. {why}. It is unchanged, and your changes are still \
             here."
        );
        Problem::new(text, why)
    };
    let extension = path.extension().unwrap_or_default().to_string_lossy();
    let extension = extension.to_lowercase();
    if !["m4a", "wav"].contains(&extension.as_str()) {
        let why = "Spyglass can only write M4A and WAV files. Save it as a new recording instead";
        return Err(failed(why.into()));
    }
    if edit.length() == 0 {
        return Err(failed("Nothing is left of the recording".into()));
    }
    // One that waits would look for the separate sources under their old name.
    overwrite::is_free(services, path, &[State::Running, State::Waiting])?;
    let folder = path.parent().unwrap_or(Path::new("."));
    let stem = crate::picture::stem(path);
    let temporary = folder.join(format!(".{stem}.{}.part.{extension}", std::process::id()));
    let written = write(path, edit, &temporary, job, draw);
    if !matches!(written, Ok(true)) {
        let _ = std::fs::remove_file(&temporary);
        return written.map(|_| None).map_err(failed);
    }
    let kept = files::exchange(&temporary, path).map_err(|e| {
        let why = files::reason(&e).unwrap_or("Another program may be using the file");
        failed(why.into())
    })?;
    // The separate sources do not have the edits, so they stay with the version before.
    let sources = |of: &Path| of.with_file_name(format!("{} sources", crate::picture::stem(of)));
    let (from, to) = (sources(path), sources(&kept));
    let mut text = "Saved over the recording. ".to_owned();
    if from.is_dir() {
        match files::rename_with_retry(&from, &to) {
            Ok(()) => {
                let name = ai::file_name(&to);
                text.push_str(&format!("Its separate sources are now in “{name}”. "));
            }
            Err(e) => log::failed("Renaming the separate sources", e),
        }
    }
    let store = ai::results(services);
    if let Some(old) = store.of(path) {
        let cut = |result: &mut Reading| {
            // It is about the new sound from now on.
            result.sha256.clear();
            cut_lines(result, edit);
        };
        if let Err(e) = store.change(&old.id, cut) {
            log::failed("Cutting the transcript of an edited recording", e);
        }
    }
    overwrite::tell_history(services, path, None, false);
    text.push_str(&overwrite::put_away(services, &kept));
    let listed = History::open(&services.paths.history_file()).and_then(|h| h.get(entry.id));
    let entry = listed.ok().flatten().unwrap_or_else(|| entry.clone());
    Ok(Some((entry, text)))
}

/// `None`: the user cancelled.
pub fn export(
    services: &Services,
    original: &Entry,
    edit: &Edit,
    job: &JobContext,
    draw: &dyn Fn(),
) -> Result<Option<Saved>, Problem> {
    let folder = original.path.parent().unwrap_or(Path::new("."));
    let stem = crate::picture::stem(&original.path);
    let stem = stem.strip_suffix(" (edited)").unwrap_or(&stem);
    let stem = free_stem(services, folder, &format!("{stem} (edited)"));
    let temporary = folder.join(format!(".{stem}.{}.part.m4a", std::process::id()));
    let written = write(&original.path, edit, &temporary, job, draw);
    if !matches!(written, Ok(true)) {
        let _ = std::fs::remove_file(&temporary);
        return written.map(|_| None).map_err(problem);
    }
    let path = files::name_new(&temporary, folder, &stem, "m4a").map_err(|e| {
        let _ = std::fs::remove_file(&temporary);
        problem(e.to_string())
    })?;
    let title = match original.window_title.is_empty() {
        true => String::new(),
        false => format!("{} (edited)", original.window_title),
    };
    let new = NewEntry {
        path: path.clone(),
        time_ms: (services.now_ms)(),
        kind: Kind::Audio,
        width: 0,
        height: 0,
        app: original.app.clone(),
        window_title: title,
    };
    keep_transcript(services, &original.path, &path, edit);
    // The file is safe whatever happens now. Only the history would not list it.
    let listed = History::open(&services.paths.history_file()).and_then(|history| {
        let id = history.add(&new)?;
        history.get(id)
    });
    if let Err(e) = &listed {
        log::failed("Adding an edited recording to the history", e);
    }
    let fallback = Entry {
        id: -1,
        path,
        time_ms: new.time_ms,
        bytes: 0,
        window_title: new.window_title,
        text: None,
        link: None,
        delete_link: None,
        pinned: false,
        read: None,
        ..original.clone()
    };
    let entry = listed.ok().flatten().unwrap_or(fallback);
    let name = ai::file_name(&entry.path);
    let text = format!("Saved as {name}. The original is unchanged.");
    Ok(Some((entry, text)))
}

/// A name that no capture has. A recording whose sound was deleted keeps its place in the history,
/// and a new file there would take its transcript.
fn free_stem(services: &Services, folder: &Path, wanted: &str) -> String {
    let history = History::open(&services.paths.history_file());
    let history = history.inspect_err(|e| log::failed("Looking for a free name", e));
    let Ok(history) = history else {
        return wanted.to_owned();
    };
    let taken = |stem: &str| {
        let file = folder.join(format!("{stem}.m4a"));
        file.exists() || history.knows(&file).unwrap_or(false)
    };
    let numbered = (2..).map(|n| format!("{wanted} {n}"));
    let mut all = std::iter::once(wanted.to_owned()).chain(numbered);
    all.find(|stem| !taken(stem))
        .unwrap_or_else(|| wanted.to_owned())
}

/// False when the user cancelled.
fn write(
    from: &Path,
    edit: &Edit,
    to: &Path,
    job: &JobContext,
    draw: &dyn Fn(),
) -> Result<bool, String> {
    let mut sound = SoundFile::open(from, RATE, CHANNELS)?;
    let mut writer = SoundWriter::create(to)?;
    let mut render = Render::new(edit, RATE, CHANNELS, 0);
    let total = render.frames_left().max(1);
    let mut shown = 0;
    while let Some(samples) = render.next(&mut sound)? {
        if job.cancelled() {
            return Ok(false);
        }
        writer.write(&samples)?;
        let percent = ((total - render.frames_left()) * 100 / total) as u8;
        if percent != shown {
            shown = percent;
            job.progress(percent);
            draw();
        }
    }
    writer.finish()?;
    Ok(true)
}

fn cut_lines(result: &mut Reading, edit: &Edit) {
    for shown in std::iter::once(&mut result.found).chain(&mut result.corrected) {
        let lines = edit.said(&shown.segments).into_iter();
        shown.segments = lines.map(|said| said.segment).collect();
    }
}

fn keep_transcript(services: &Services, from: &Path, to: &Path, edit: &Edit) {
    let store = ai::results(services);
    let Some(old) = store.of(from) else {
        return;
    };
    if old.shown().segments.is_empty() {
        return;
    }
    let cut = |result: &mut Reading| {
        result.made = old.made.clone();
        result.found = old.found.clone();
        result.corrected = old.corrected.clone();
        result.voices = old.voices.clone();
        result.reviewed = old.reviewed;
        cut_lines(result, edit);
    };
    let kept = store.add(to).and_then(|new| store.change(&new.id, cut));
    if let Err(e) = kept {
        log::failed("Keeping the transcript of an edited recording", e);
    }
}
