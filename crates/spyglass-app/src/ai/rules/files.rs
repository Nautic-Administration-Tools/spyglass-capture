//! What the window reads and writes in the folder.
use super::{name_of, Form, Loaded};
use spyglass_core::{
    ai::{
        output,
        rules::{inside, Example, Rules, EXAMPLES, MAX_EXAMPLES},
        ResultStore,
    },
    files,
    registry::Problem,
    Bitmap,
};
use std::{
    ffi::OsStr,
    fs::{self, File},
    io,
    path::Path,
};

pub(super) fn load(folder: &Path) -> Loaded {
    let saved = Rules::exist_in(folder);
    let (rules, problem) = match saved.then(|| Rules::load(folder)) {
        Some(Ok(rules)) => (rules, None),
        Some(Err(problem)) => (Rules::default(), Some(problem)),
        None => (Rules::default(), None),
    };
    Loaded {
        form: Form::new(rules),
        saved,
        problem,
    }
}

/// How many files the rules would take now.
pub(super) fn count(folder: &Path, rules: &Rules) -> usize {
    let items = fs::read_dir(folder).into_iter().flatten().flatten();
    items
        .filter(|item| item.file_type().is_ok_and(|t| t.is_file()))
        .filter(|item| rules.take(&item.file_name().to_string_lossy()))
        .count()
}

/// A small picture of the file, when it is a picture.
pub(super) fn preview(file: &Path) -> Option<Bitmap> {
    let bytes = fs::read(file).ok()?;
    let picture = spyglass_render::decode(&bytes).ok()?;
    Some(crate::picture::shrink(&picture, 640, 800))
}

fn failed(e: impl std::fmt::Display) -> Problem {
    Problem::new(
        format!("The example could not be kept: {e}."),
        "keeping an example",
    )
}

/// Keeps a copy of the file and its corrected values below the folder. Never over a file that the
/// rules do not name: it can be of the user.
pub(super) fn keep_example(
    results: &ResultStore,
    folder: &Path,
    rules: &Rules,
    file: &Path,
) -> Result<Example, Problem> {
    let result = results.of(file).ok_or_else(|| {
        Problem::new(
            "Try the file first, and correct what is wrong.",
            "no result",
        )
    })?;
    let result = serde_json::to_string_pretty(&output::value(&result)).map_err(failed)?;
    let store = |to: &Path| files::write_atomic(&folder.join(to), result.as_bytes());

    let mut known = rules.examples.iter();
    // The rules can come from somebody else and name any file, so only an example that Spyglass wrote
    // is replaced.
    let is_own = |e: &Example| {
        let result = folder.join(&e.result);
        inside(&folder.join(EXAMPLES), &result).is_some() && output::is_ours(&result)
    };
    if let Some(known) = known.find(|e| is_copy(file, &folder.join(&e.file)) && is_own(e)) {
        store(&known.result).map_err(failed)?;
        return Ok(known.clone());
    }
    if rules.examples.len() >= MAX_EXAMPLES {
        let text = format!("There are {MAX_EXAMPLES} examples already, and no more are used.");
        return Err(Problem::new(text, "too many examples"));
    }
    let place = folder.join(EXAMPLES);
    fs::create_dir_all(&place).map_err(failed)?;
    let parent = file.parent().and_then(|p| p.canonicalize().ok());
    let is_there = parent.is_some() && parent == place.canonicalize().ok();
    let example = claim(folder, file, is_there).map_err(failed)?;
    let copied = match is_there {
        true => Ok(()),
        false => fs::copy(file, folder.join(&example.file)).map(drop),
    };
    copied.and_then(|()| store(&example.result)).map_err(|e| {
        // Both were made a moment ago.
        if !is_there {
            let _ = fs::remove_file(folder.join(&example.file));
        }
        let _ = fs::remove_file(folder.join(&example.result));
        failed(e)
    })?;
    Ok(example)
}

/// The same file, or another one with the same content.
fn is_copy(a: &Path, b: &Path) -> bool {
    let size = |path: &Path| fs::metadata(path).map(|m| m.len()).ok();
    if size(a).is_none() || size(a) != size(b) {
        return false;
    }
    matches!((fs::read(a), fs::read(b)), (Ok(a), Ok(b)) if a == b)
}

/// Makes two empty files with names that nobody has. A file that is in the folder already keeps
/// its own name.
fn claim(folder: &Path, file: &Path, is_there: bool) -> io::Result<Example> {
    let part = |part: Option<&OsStr>| part.unwrap_or_default().to_string_lossy().into_owned();
    let (stem, ending) = (part(file.file_stem()), part(file.extension()));
    for n in 1..1000 {
        let number = if n == 1 {
            String::new()
        } else {
            format!(" ({n})")
        };
        let name = match (is_there, ending.is_empty()) {
            (true, _) => name_of(file),
            (_, true) => format!("{stem}{number}"),
            (_, false) => format!("{stem}{number}.{ending}"),
        };
        let json = match is_there {
            true => format!("{name}{number}.json"),
            false => format!("{name}.json"),
        };
        let example = Example {
            file: Path::new(EXAMPLES).join(name),
            result: Path::new(EXAMPLES).join(json),
        };
        let taken = |e: &io::Error| e.kind() == io::ErrorKind::AlreadyExists;
        match File::create_new(folder.join(&example.result)) {
            Err(e) if taken(&e) => continue,
            other => drop(other?),
        }
        if is_there {
            return Ok(example);
        }
        match File::create_new(folder.join(&example.file)) {
            Ok(_) => return Ok(example),
            Err(e) => {
                let _ = fs::remove_file(folder.join(&example.result));
                if !taken(&e) {
                    return Err(e);
                }
            }
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Place {
        root: tempfile::TempDir,
        results: ResultStore,
        rules: Rules,
    }

    impl Place {
        fn new() -> Self {
            let root = tempfile::tempdir().unwrap();
            fs::create_dir_all(root.path().join("notes").join(EXAMPLES)).unwrap();
            Self {
                results: ResultStore::new(root.path().join("ai")),
                root,
                rules: Rules::default(),
            }
        }
        fn folder(&self) -> std::path::PathBuf {
            self.root.path().join("notes")
        }
        fn read(&self, name: &str) -> String {
            fs::read_to_string(self.folder().join(EXAMPLES).join(name)).unwrap()
        }
        /// A file that was read, with this title.
        fn file(&self, at: &str, content: &str, title: &str) -> std::path::PathBuf {
            let file = self.root.path().join(at);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(&file, content).unwrap();
            let id = match self.results.of(&file) {
                Some(known) => known.id,
                None => self.results.add(&file).unwrap().id,
            };
            let title = title.to_owned();
            self.results.change(&id, |r| r.found.title = title).unwrap();
            file
        }
        fn keep(&mut self, file: &Path) -> Example {
            let kept = keep_example(&self.results, &self.folder(), &self.rules, file).unwrap();
            if !self.rules.examples.contains(&kept) {
                self.rules.examples.push(kept.clone());
            }
            kept
        }
    }

    #[test]
    fn two_files_with_one_name_and_a_file_of_the_user_all_stay() {
        let mut place = Place::new();
        let own = place.folder().join(EXAMPLES).join("invoice.pdf");
        fs::write(&own, "of the user").unwrap();
        let first = place.file("a/invoice.pdf", "first", "First");
        let second = place.file("b/invoice.pdf", "second", "Second");
        let (one, two) = (place.keep(&first), place.keep(&second));
        assert_ne!(one, two);
        assert_eq!(place.read("invoice.pdf"), "of the user");
        assert_eq!(place.read("invoice (2).pdf"), "first");
        assert_eq!(place.read("invoice (3).pdf"), "second");
        assert!(place.read("invoice (2).pdf.json").contains("First"));

        // The same content, corrected once more, takes the place of its own example.
        let first = place.file("a/invoice.pdf", "first", "Corrected");
        assert_eq!(place.keep(&first), one);
        assert_eq!(place.rules.examples.len(), 2);
        assert!(place.read("invoice (2).pdf.json").contains("Corrected"));
        assert!(place.read("invoice (3).pdf.json").contains("Second"));
    }

    #[test]
    fn a_file_that_is_there_already_is_not_copied() {
        let mut place = Place::new();
        let at = format!("notes/{EXAMPLES}/note.png");
        let file = place.file(&at, "a picture", "Note");
        let own = place.folder().join(EXAMPLES).join("note.png.json");
        fs::write(&own, "of the user").unwrap();
        let kept = place.keep(&file);
        assert_eq!(kept.file, Path::new(EXAMPLES).join("note.png"));
        assert_eq!(place.read("note.png"), "a picture");
        assert_eq!(place.read("note.png.json"), "of the user");
        assert!(place.read("note.png (2).json").contains("Note"));
        assert_eq!(fs::read_dir(own.parent().unwrap()).unwrap().count(), 3);
        assert_eq!(place.keep(&file), kept, "not a second time");
    }
}
