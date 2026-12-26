//! Gives a recording a name from what was said: `2026-12-26 04.39 Planning of berth 4.m4a`.
use crate::live::{Step, Trouble};
use spyglass_core::{
    ai::{Job, Queue, Reading, ResultStore, Segment},
    files,
    naming::{safe_name, Stamp},
};
use std::{fs, path::Path, time::Duration};

const LONGEST: usize = 60;

/// Without a model: the first sentence that says something.
pub fn from_words(segments: &[Segment]) -> String {
    const SMALL_TALK: [&str; 30] = [
        "hello",
        "hi",
        "hey",
        "good",
        "morning",
        "afternoon",
        "everyone",
        "okay",
        "ok",
        "yes",
        "um",
        "uh",
        "hallo",
        "goedemorgen",
        "goedemiddag",
        "goed",
        "ja",
        "nou",
        "guten",
        "morgen",
        "tag",
        "bonjour",
        "oui",
        "hola",
        "buenos",
        "días",
        "ciao",
        "buongiorno",
        "sì",
        "allemaal",
    ];
    let score = |text: &str| {
        let words = text
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty());
        words
            .filter(|w| w.chars().count() > 2 && !SMALL_TALK.contains(&w.to_lowercase().as_str()))
            .count()
    };
    let early = segments.iter().take(12);
    let best = early
        .clone()
        .find(|s| score(&s.text) >= 4)
        .or(early.max_by_key(|s| score(&s.text)));
    best.map_or(String::new(), |s| shorten(&s.text))
}

pub fn shorten(text: &str) -> String {
    let text = text.trim().trim_end_matches(['.', ',', '!', '?', ';', ':']);
    let mut short = String::new();
    let mut cut = false;
    for word in text.split_whitespace() {
        if !short.is_empty() && short.chars().count() + word.chars().count() >= LONGEST {
            cut = true;
            break;
        }
        if !short.is_empty() {
            short.push(' ');
        }
        short.extend(word.chars().take(LONGEST));
    }
    // "Ships arrive with the" is no name: the small words before the cut go too.
    while let Some((before, last)) = short.rsplit_once(' ').filter(|_| cut) {
        if last.chars().count() > 4 || !before.contains(' ') {
            break;
        }
        short.truncate(before.len());
    }
    short.trim_end_matches([',', ';', ':', '.']).to_owned()
}

/// `minutes` is the distance of the local time from UTC.
fn stem(title: &str, time_ms: i64, minutes: i32) -> String {
    let t = Stamp::from_unix_ms(time_ms, minutes);
    let date = format!(
        "{:04}-{:02}-{:02} {:02}.{:02}",
        t.year, t.month, t.day, t.hour, t.minute
    );
    safe_name(format!("{date} {}", shorten(title)).trim())
}

/// Renames the recording and the folder with its sources. The history follows through the result.
/// Never writes over a file. What will happen is noted first, so a crash in between is repaired.
pub fn apply(
    title: &str,
    job: &mut Job,
    result: &Reading,
    queue: &Queue,
    results: &ResultStore,
) -> Step<()> {
    let old = result.original.clone();
    let Some(folder) = old.parent() else {
        return Ok(());
    };
    let text =
        |part: Option<&std::ffi::OsStr>| part.unwrap_or_default().to_string_lossy().into_owned();
    let (old_stem, extension) = (text(old.file_stem()), text(old.extension()));
    let again = !job.done.naming.is_empty();
    if !again {
        let new = stem(
            title,
            job.work.time_ms,
            spyglass_platform::utc_offset_minutes(job.work.time_ms),
        );
        if title.trim().is_empty() || new == old_stem {
            return Ok(());
        }
        job.done.naming = new;
        queue.keep(job)?;
    }
    let new_stem = job.done.naming.clone();
    // Another file can have the old name by now: after a crash, or while the title was made.
    let is_it = crate::steps::sha256_of(&old).is_ok_and(|s| s == result.sha256);
    if old.exists() && !is_it && !again {
        return Ok(());
    }
    let new = if is_it {
        match move_file(&old, folder, &new_stem, &extension) {
            Some(new) => new,
            // A name is a convenience: without it the transcript is still there.
            None => return Ok(()),
        }
    } else {
        // A crash came after the move: the file is there under its new name.
        renamed(folder, &new_stem, &extension, &result.sha256)?
    };
    // When this fails, the job is tried again and goes on here: the history must know the new name.
    results.change(&result.id, |r| {
        r.earlier_name = Some(old.clone());
        r.original.clone_from(&new);
    })?;
    let sources = folder.join(format!("{old_stem} sources"));
    if sources.is_dir() {
        let target = folder.join(format!("{} sources", text(new.file_stem())));
        if !target.exists() {
            let _ = files::rename_with_retry(&sources, &target);
        }
    }
    Ok(())
}

/// `None`: another program uses it, for example because somebody is listening to it now.
fn move_file(old: &Path, folder: &Path, stem: &str, extension: &str) -> Option<std::path::PathBuf> {
    for _ in 0..4 {
        if let Ok(new) = files::name_new(old, folder, stem, extension) {
            return Some(new);
        }
        std::thread::sleep(Duration::from_secs(1));
    }
    None
}

fn renamed(folder: &Path, stem: &str, extension: &str, sha256: &str) -> Step<std::path::PathBuf> {
    let files = fs::read_dir(folder)?.flatten().map(|f| f.path());
    let mut fitting = files.filter(|p| {
        let name = p.file_stem().unwrap_or_default().to_string_lossy();
        name.starts_with(stem)
            && p.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case(extension))
    });
    let same = |p: &std::path::PathBuf| crate::steps::sha256_of(p).is_ok_and(|s| s == sha256);
    fitting
        .find(same)
        .ok_or(Trouble::say("The file was moved or deleted"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use spyglass_core::ai::Work;

    fn said(text: &str) -> Segment {
        Segment {
            text: text.into(),
            ..Default::default()
        }
    }

    #[test]
    fn small_talk_is_no_name() {
        let talk = [
            said("Good morning everyone."),
            said("Yes, hi."),
            said("We plan berth four for the Aurora, and more."),
            said("Next week."),
        ];
        assert_eq!(
            from_words(&talk),
            "We plan berth four for the Aurora, and more"
        );
        assert_eq!(from_words(&[said("Goedemorgen.")]), "Goedemorgen");
        assert_eq!(from_words(&[]), "");
        assert!(shorten(&"harbour ".repeat(30)).chars().count() <= LONGEST);
        let long = "According to the plan ships can arrive in the harbour with a new pilot";
        assert_eq!(
            shorten(long),
            "According to the plan ships can arrive in the harbour"
        );
    }

    #[test]
    fn a_recording_gets_its_name_once_also_after_a_crash() {
        let folder = tempfile::tempdir().unwrap();
        let (queue, results) = (
            Queue::new(folder.path().join("ai")),
            ResultStore::new(folder.path().join("ai")),
        );
        let old = folder.path().join("Recording 1.m4a");
        fs::write(&old, b"sound").unwrap();
        fs::create_dir(folder.path().join("Recording 1 sources")).unwrap();
        let id = results.add(&old).unwrap().id;
        let hash = crate::steps::sha256_of(&old).unwrap();
        let result = results.change(&id, |r| r.sha256 = hash.clone()).unwrap();
        // 26 December 2026, 04:39 UTC.
        let work = Work {
            file: old.clone(),
            time_ms: 1_798_259_940_000,
            ..Default::default()
        };
        let id = queue.add(work).unwrap();
        let mut job = queue.claim(&id).unwrap().unwrap();
        apply("Plan: berth 4?", &mut job, &result, &queue, &results).unwrap();
        let new = results.get(&result.id).unwrap();
        let name = new
            .original
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        assert!(
            name.starts_with("2026-12-26 ") && name.ends_with(".m4a"),
            "{name}"
        );
        assert!(name.contains("berth 4") && !name.contains(':'), "{name}");
        assert!(new.original.exists() && !old.exists());
        assert_eq!(new.earlier_name.as_deref(), Some(old.as_path()));
        let stem = new
            .original
            .file_stem()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        assert!(folder.path().join(format!("{stem} sources")).is_dir());
        // The crash: the file has its new name, but nobody noted it.
        let back = results
            .change(&result.id, |r| r.original = old.clone())
            .unwrap();
        apply("Something else", &mut job, &back, &queue, &results).unwrap();
        assert_eq!(results.get(&result.id).unwrap().original, new.original);
        // The same, while a later recording has the old name by now.
        let back = results
            .change(&result.id, |r| r.original = old.clone())
            .unwrap();
        fs::write(&old, b"another sound").unwrap();
        apply("Something else", &mut job, &back, &queue, &results).unwrap();
        assert_eq!(results.get(&result.id).unwrap().original, new.original);
        assert_eq!(fs::read(&old).unwrap(), b"another sound");
    }
}
