//! Tools that write: what the assistant read itself, tags, corrections, names, pins and deleting.
//! The words of a machine and the corrections of the user stay apart.
use super::{
    context::{done, file_name, kind_name, Context, Done, SOUND_DELETED},
    files::No,
    look::result_of,
};
use serde_json::{json, Value};
use spyglass_core::{
    ai::{output::markdown, store::now_ms, Page, PageSource, Reading, Shown},
    files,
    history::{CaptureFile, Entry, Kind},
    naming,
};
use spyglass_platform::{move_to_recycle_bin, RecycleError};
use std::path::Path;

/// Changes the result of a capture, making one when there is none, and puts it in the index.
fn write(
    context: &mut Context,
    entry: &Entry,
    change: impl FnOnce(&mut Reading),
) -> Result<Reading, String> {
    let cannot = |e: std::io::Error| format!("The result cannot be saved: {e}.");
    let store = context.store();
    let id = match result_of(context, entry) {
        Some(result) => result.id,
        None => store.add(&entry.path).map_err(cannot)?.id,
    };
    let result = store.change(&id, change).map_err(cannot)?;
    // The history takes it over, so that a search finds it at once.
    context.history()?;
    Ok(result)
}

fn words<'a>(arguments: &'a Value, name: &str) -> Option<&'a str> {
    arguments[name].as_str().map(str::trim)
}

fn tags_of(value: &Value) -> Option<Vec<String>> {
    let list = value.as_array()?;
    Some(
        list.iter()
            .filter_map(Value::as_str)
            .map(String::from)
            .collect(),
    )
}

pub(crate) fn save_reading(context: &mut Context, arguments: &Value) -> Done {
    let entry = context.entry(arguments)?;
    if entry.kind == Kind::Transcript {
        return Err(SOUND_DELETED.into());
    }
    if !matches!(entry.kind, Kind::Image | Kind::Animation | Kind::Document) {
        return Err(format!(
            "A {} has a transcript, not a reading. Use read_file.",
            kind_name(entry.kind)
        ));
    }
    let description = words(arguments, "description").unwrap_or_default();
    let title = words(arguments, "title").unwrap_or_default();
    if description.is_empty() && title.is_empty() && words(arguments, "text").is_none() {
        return Err("Give a title, a description or the text.".into());
    }
    let kept = "The user corrected or approved this result, so it stays as it is. Use \
                correct_text or set_tags only when the user asks for it.";
    let is_kept = |r: &Reading| r.corrected.is_some() || r.reviewed;
    if result_of(context, &entry).is_some_and(|r| is_kept(&r)) {
        return Err(kept.into());
    }
    let client = context.client.clone();
    let application = if entry.app.is_empty() {
        words(arguments, "application").unwrap_or_default()
    } else {
        entry.app.as_str()
    };
    let mut refused = false;
    let result = write(context, &entry, |result| {
        // Looked at again, now that nobody else can change it.
        if is_kept(result) {
            refused = true;
            return;
        }
        let found = &mut result.found;
        let set = |to: &mut String, name: &str| {
            if let Some(value) = words(arguments, name) {
                *to = value.to_owned();
            }
        };
        set(&mut found.title, "title");
        set(&mut found.category, "category");
        set(&mut found.description, "description");
        set(&mut found.language, "language");
        found.application = application.to_owned();
        if let Some(tags) = tags_of(&arguments["tags"]) {
            found.tags = tags;
            found.tidy_tags();
        }
        if let Some(text) = words(arguments, "text") {
            found.pages = vec![Page {
                number: 1,
                source: PageSource::Careful,
                blocks: markdown::read(text),
                check: None,
            }];
        }
        result.made.engines = vec![client.clone()];
        result.made.time_ms = now_ms();
    })?;
    if refused {
        return Err(kept.into());
    }
    done(json!({ "id": entry.id, "saved": true, "engine": client, "revision": result.revision }))
}

/// Changes what the user sees, and keeps what the machine found.
fn correct(
    context: &mut Context,
    entry: &Entry,
    change: impl FnOnce(&mut Shown),
) -> Result<Reading, String> {
    write(context, entry, |result| {
        let mut shown = result.shown().clone();
        change(&mut shown);
        result.corrected = Some(shown);
    })
}

pub(crate) fn set_tags(context: &mut Context, arguments: &Value) -> Done {
    let entry = context.entry(arguments)?;
    let given = tags_of(&arguments["tags"]).ok_or("Give a list of tags.")?;
    let how = words(arguments, "mode").unwrap_or("replace");
    if !["replace", "add", "remove"].contains(&how) {
        return Err("mode is replace, add or remove.".into());
    }
    let mut wanted = Shown {
        tags: given,
        ..Default::default()
    };
    wanted.tidy_tags();
    let result = correct(context, &entry, |shown| {
        match how {
            "add" => shown.tags.extend(wanted.tags.clone()),
            "remove" => shown.tags.retain(|t| !wanted.tags.contains(t)),
            _ => shown.tags = wanted.tags.clone(),
        }
        shown.tidy_tags();
    })?;
    let mut data = json!({ "id": entry.id, "saved": true });
    // With "add" and "remove" these are also tags that were there before.
    if context.may_look() {
        data["tags"] = json!(result.shown().tags);
    }
    done(data)
}

pub(crate) fn correct_text(context: &mut Context, arguments: &Value) -> Done {
    let entry = context.entry(arguments)?;
    let text = words(arguments, "text");
    let fields = ["title", "description", "category"];
    if text.is_none() && fields.iter().all(|f| words(arguments, f).is_none()) {
        return Err("Give what is right: text, title, description or category.".into());
    }
    let result = result_of(context, &entry);
    let shown = result.as_ref().map(Reading::shown);
    let segment = arguments["segment"].as_u64().map(|n| n as usize);
    let page = arguments["page"].as_u64().unwrap_or(1) as u32;
    if let Some(at) = segment {
        if shown.is_none_or(|s| at >= s.segments.len()) {
            return Err("The transcript has no such segment.".into());
        }
    } else if text.is_some() {
        let pages = shown.map_or(0, |s| s.pages.len());
        if shown.is_some_and(|s| !s.segments.is_empty()) {
            return Err("Say which segment of the transcript to correct.".into());
        }
        if page == 0
            || (page > 1 && !shown.is_some_and(|s| s.pages.iter().any(|p| p.number == page)))
        {
            return Err(format!("There is no page {page}. There are {pages}."));
        }
    }
    correct(context, &entry, |shown| {
        for (name, to) in [
            ("title", &mut shown.title),
            ("description", &mut shown.description),
            ("category", &mut shown.category),
        ] {
            if let Some(value) = words(arguments, name) {
                *to = value.to_owned();
            }
        }
        let Some(text) = text else { return };
        if let Some(at) = segment {
            if let Some(segment) = shown.segments.get_mut(at) {
                segment.text = text.to_owned();
            }
        } else {
            let blocks = markdown::read(text);
            match shown.pages.iter_mut().find(|p| p.number == page) {
                Some(found) => found.blocks = blocks,
                None => shown.pages.push(Page {
                    number: page,
                    blocks,
                    ..Default::default()
                }),
            }
        }
    })?;
    done(json!({ "id": entry.id, "corrected": true }))
}

pub(crate) fn rename(context: &mut Context, arguments: &Value) -> Done {
    let entry = context.entry(arguments)?;
    if entry.kind == Kind::Transcript {
        return Err(SOUND_DELETED.into());
    }
    let extension = entry.path.extension().unwrap_or_default();
    let extension = extension.to_string_lossy().into_owned();
    let mut wanted = words(arguments, "name").unwrap_or_default();
    if wanted.is_empty() {
        return Err("Give the new name, without folder.".into());
    }
    let ending = format!(".{}", extension.to_lowercase());
    if wanted.to_lowercase().ends_with(&ending) {
        wanted = &wanted[..wanted.len() - ending.len()];
    }
    let stem = naming::safe_name(wanted);
    let folder = entry.path.parent().ok_or("That file has no folder.")?;
    context.file(&entry)?;
    let cannot = |e: std::io::Error| format!("The file cannot be renamed: {e}.");
    let same = folder.join(format!("{stem}.{extension}"));
    let target = if same == entry.path {
        same
    } else if files::is_same_file(&entry.path, &same) {
        // Only the capitals change. In a folder that tells them apart, the other name can be another
        // file, and that one is not touched.
        files::rename_new(&entry.path, &same).map_err(cannot)?;
        same
    } else {
        // Takes a free name, with a number when this one is taken.
        files::name_new(&entry.path, folder, &stem, &extension).map_err(cannot)?
    };
    if target != entry.path {
        let old = entry.path.clone();
        // The result goes first: it remembers the old name, whatever happens next.
        let new = target.clone();
        if let Err(why) = write(context, &entry, |result| {
            result.earlier_name.get_or_insert(old);
            result.original = new;
        }) {
            let Err(stays) = give_back(&target, &entry.path) else {
                return Err(why);
            };
            // The capture must not be lost, so the history learns the name that it has.
            let known = context.history()?.set_path(entry.id, &target);
            let known = known.map_err(|e| format!(" The history does not know it: {e}."));
            return Err(format!("{why} {stays}{}", known.err().unwrap_or_default()));
        }
        context
            .history()?
            .set_path(entry.id, &target)
            .map_err(|e| e.to_string())?;
    }
    let mut data = json!({ "id": entry.id, "name": file_name(&target) });
    if context.may_look() {
        data["earlier"] = file_name(&entry.path).into();
    }
    done(data)
}

/// Gives a file its old name again, unless another file has taken that name since.
fn give_back(now: &Path, old: &Path) -> Result<(), String> {
    files::rename_new(now, old).map_err(|e| {
        let why = match e.kind() {
            std::io::ErrorKind::AlreadyExists => "another file has its old name".to_owned(),
            _ => e.to_string(),
        };
        format!("The file is now called {}: {why}.", file_name(now))
    })
}

pub(crate) fn pin(context: &mut Context, arguments: &Value) -> Done {
    let entry = context.entry(arguments)?;
    let pinned = arguments["pinned"].as_bool().unwrap_or(true);
    context
        .history()?
        .set_pinned(entry.id, pinned)
        .map_err(|e| e.to_string())?;
    done(json!({ "id": entry.id, "pinned": pinned }))
}

pub(crate) fn delete(context: &mut Context, arguments: &Value) -> Done {
    let entry = context.entry(arguments)?;
    let mut recycled = false;
    let file = context.file(&entry);
    if let Err(No::Refused(why)) = file {
        return Err(why);
    }
    // Without a file there is nothing for the recycle bin: the transcript would go for good.
    if entry.kind == Kind::Transcript && file.is_err() {
        return Err(
            "Only the transcript is left of this recording, so it would be deleted for \
                    good. Assistants cannot do that. The user can delete it in Spyglass."
                .into(),
        );
    }
    if file.is_ok() {
        match move_to_recycle_bin(&entry.path) {
            Ok(()) => recycled = true,
            Err(RecycleError::NotPossible(why)) => {
                return Err(format!(
                    "{why} It was not deleted: assistants cannot delete for good."
                ))
            }
            Err(e) => return Err(format!("{e} The capture is still in its place.")),
        }
    }
    let results = spyglass_core::ai::ResultStore::new(context.paths.ai());
    context
        .history()?
        .remove(&[entry.id], CaptureFile::Keep, &results)
        .map_err(|e| e.to_string())?;
    done(json!({ "id": entry.id, "to_recycle_bin": recycled, "removed_from_history": true }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_way_back_replaces_no_file_and_says_so() {
        let dir = tempfile::tempdir().unwrap();
        let (now, old) = (dir.path().join("new.png"), dir.path().join("old.png"));
        std::fs::write(&now, "mine").unwrap();
        std::fs::write(&old, "came since").unwrap();
        let why = give_back(&now, &old).unwrap_err();
        assert!(why.contains("new.png"), "{why}");
        assert_eq!(std::fs::read(&old).unwrap(), b"came since");
        assert_eq!(std::fs::read(&now).unwrap(), b"mine");
        std::fs::remove_file(&old).unwrap();
        give_back(&now, &old).unwrap();
        assert_eq!(std::fs::read(&old).unwrap(), b"mine");
    }
}
