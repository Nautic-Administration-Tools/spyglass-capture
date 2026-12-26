//! One job from the file to the result.
mod language;
mod merge;
mod notes;

use crate::{
    ask::{self, Example, Known, Reader},
    child::Child,
    kind::{self, Kind},
    live::{Live, Step, Trouble},
    name, online,
    read::{self, Note},
    speech,
    vision::Vision,
};
use language::language_of;
use sha2::{Digest, Sha256};
use spyglass_core::{
    ai::{
        output, rules::Rules, settings::LANGUAGES, store::now_ms, AiSettings, Asked, Job, Machine,
        Page, PageSource, Part, Queue, Reading, ResultStore, Shown, Speed, TextLevel, Want,
    },
    history::History,
    inbox::{Inbox, NewEntry},
    paths::Paths,
};
use spyglass_platform::work::Share;
use std::{
    fs::{self, File},
    io,
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

/// Pages that careful reading looks at. The rest of a longer file is read quickly.
const MOST_CAREFUL: u32 = 300;
/// About ten thousand full pages.
const MOST_LETTERS: usize = 32 << 20;

/// The engines that are in memory. Never two at a time: a normal computer has no room for them.
#[derive(Default)]
pub struct Engines {
    speech: Option<Child>,
    vision: Option<Vision>,
    speed: Speed,
}

impl Engines {
    pub fn unload(&mut self, live: &mut Live) {
        (self.speech, self.vision) = (None, None);
        live.status.loaded = None;
    }

    pub fn has_speech(&self) -> bool {
        self.speech.is_some()
    }
    pub fn has_vision(&self) -> bool {
        self.vision.is_some()
    }
}

pub struct Room<'a> {
    pub paths: &'a Paths,
    pub settings: &'a AiSettings,
    pub queue: &'a Queue,
    pub results: &'a ResultStore,
}

pub fn sha256_of(path: &Path) -> io::Result<String> {
    let mut hash = Sha256::new();
    io::copy(&mut File::open(path)?, &mut hash)?;
    Ok(crate::download::hex(&hash.finalize()))
}

/// The rules of the folder that a job belongs to.
pub fn rules_of(job: &Job) -> Result<Option<Rules>, String> {
    job.work.rules.as_deref().map(Rules::load).transpose()
}

pub fn speed_of(job: &Job, settings: &AiSettings) -> Speed {
    match job.work.asked {
        Asked::Automatic => settings.speed_automatic,
        Asked::User | Asked::Agent => settings.speed_asked,
    }
}

fn threads(speed: Speed) -> usize {
    speed.threads(std::thread::available_parallelism().map_or(4, usize::from))
}

impl Room<'_> {
    /// Finished steps are noted in the job, so a crash repeats none of them.
    pub fn run(&self, job: &mut Job, engines: &mut Engines, live: &mut Live) -> Step<()> {
        let speed = speed_of(job, self.settings);
        if engines.speed != speed {
            engines.unload(live);
            engines.speed = speed;
        }
        if job.work.asked == Asked::Agent && job.done.result.is_none() {
            // It was allowed when it was asked, but a folder can have become a link since then.
            let history = History::open(&self.paths.history_file())
                .map_err(|e| Trouble::Failed(e.to_string()))?;
            let file = crate::mcp::readable(&job.work.file, self.settings, &history);
            job.work.file = file.map_err(|no| Trouble::Failed(no.into()))?;
        }
        let result = match job
            .done
            .result
            .as_deref()
            .and_then(|id| self.results.get(id))
        {
            Some(done) => done,
            None => {
                let result = self.read(job, engines, live)?;
                job.done.result = Some(result.id.clone());
                self.queue.keep(job)?;
                result
            }
        };
        let id = result.id.clone();
        if job.work.in_history {
            self.add_to_history(&result.original);
        }
        if !job.done.name {
            if job.work.rename && self.settings.name_recordings {
                let title = self.title(job, &result, engines, live)?;
                name::apply(&title, job, &result, self.queue, self.results)?;
            }
            job.done.name = true;
            self.queue.keep(job)?;
        }
        if !job.done.files {
            let result = self
                .results
                .get(&id)
                .ok_or(Trouble::say("The result was deleted"))?;
            self.write_files(job, &result)?;
            job.done.files = true;
            self.queue.keep(job)?;
        }
        Ok(())
    }

    fn read(&self, job: &Job, engines: &mut Engines, live: &mut Live) -> Step<Reading> {
        let file = &job.work.file;
        let kind = kind::of(file).ok_or(Trouble::say("Spyglass cannot read this kind of file"))?;
        let sha256 = sha256_of(file)?;
        let rules = rules_of(job).map_err(Trouble::Failed)?;
        let known = job
            .work
            .result
            .as_deref()
            .and_then(|id| self.results.get(id));
        // Another file came in the place of the old one: what was corrected there is not about this.
        let earlier = known
            .or_else(|| self.results.of(file))
            .filter(|r| r.is_about(&sha256));
        let mut new = New::default();
        if kind.is_heard() {
            if job.work.want.contains(&Want::Transcript) {
                self.transcribe(job, engines, live, &mut new)?;
            }
        } else {
            let scratch = Scratch::new(&self.paths.ai().join("temp").join(&job.id))?;
            let task = Look {
                job,
                kind,
                rules: rules.as_ref(),
                scratch: &scratch.0,
            };
            let text = earlier
                .as_ref()
                .map(|r| r.shown().plain())
                .unwrap_or_default();
            self.look(&task, text, engines, live, &mut new)?;
        }
        live.check()?;
        if sha256_of(file)? != sha256 {
            return Err(Trouble::say(
                "The file changed while it was read. Try again",
            ));
        }
        let id = match earlier {
            Some(result) => result.id,
            None => self.results.about(file, &sha256)?.id,
        };
        let result = self.results.change(&id, |r| {
            merge::take(r, &new);
            r.sha256 = sha256;
            r.made.time_ms = now_ms();
        })?;
        Ok(result)
    }

    fn transcribe(
        &self,
        job: &Job,
        engines: &mut Engines,
        live: &mut Live,
        new: &mut New,
    ) -> Step<()> {
        let ai = self.paths.ai();
        let model = job.work.speech_model.unwrap_or(self.settings.speech_model);
        let [engine, silences, weights] = Part::of_speech(model);
        let language = job
            .work
            .language
            .as_ref()
            .unwrap_or(&self.settings.language);
        let mut tracks: Vec<_> = job
            .work
            .sources
            .iter()
            .filter(|(path, _)| path.is_file())
            .map(|(path, source)| (path.clone(), source.label().to_owned()))
            .collect();
        if tracks.len() < 2 {
            tracks = vec![(job.work.file.clone(), String::new())];
        }
        let ask = speech::Ask {
            engine: engine.folder(&ai),
            silences: silences.folder(&ai),
            model,
            model_folder: weights.folder(&ai),
            language: if model.takes_language() {
                language.clone()
            } else {
                String::new()
            },
            threads: threads(engines.speed),
            tracks,
        };
        engines.vision = None;
        let mut child = match engines.speech.take() {
            Some(child) => child,
            None => Child::start("speech", Share::from(engines.speed))?,
        };
        // It is put back only when all went well: after a problem it starts again.
        new.shown.segments = speech::hear(&mut child, &ask, live)?;
        engines.speech = Some(child);
        new.shown.language = match ask.language.is_empty() {
            true => language_of(&new.shown.plain()).to_owned(),
            false => ask.language,
        };
        if new.shown.segments.is_empty() {
            new.checks
                .push("No speech was found in this recording".into());
        }
        new.wants.push(Want::Transcript);
        new.made.engines.push(weights.about().name.into());
        Ok(())
    }

    fn look(
        &self,
        task: &Look,
        earlier: String,
        engines: &mut Engines,
        live: &mut Live,
        new: &mut New,
    ) -> Step<()> {
        let work = &task.job.work;
        let wants = |want| work.want.contains(&want);
        let has_fields = task.rules.is_some_and(|r| !r.fields.is_empty());
        let service = self.settings.online_for(work.by_hand(), work.online);
        let level = work
            .text_level
            .or(task.rules.map(|r| r.text))
            .unwrap_or(self.settings.text_level);
        let careful = wants(Want::Text) && (level == TextLevel::Careful || service.is_some());
        let describes = wants(Want::Describe) || task.rules.is_some_and(|r| r.describe);
        let needs_model = careful || describes || has_fields;
        // To say what a picture is, a small one is enough beside its text, and much faster.
        let longest = if careful || has_fields { 1600 } else { 1024 };
        // Only careful reading looks at more than the first pages. Each picture takes disk space.
        let most = if careful { MOST_CAREFUL } else { 5 };
        let pictures = needs_model.then_some((longest, most));
        // Careful reading sees the whole page.
        let wants_notes = wants(Want::Text) && !careful && self.has_vision();
        let (mut pages, words, pictures, notes) = self.pages(task, pictures, wants_notes, live)?;
        new.made.engines.push(engine_of(&pages).into());
        let read_notes = self.read_notes(task, &mut pages, notes, engines, live)?;
        if let Some(vision) = engines
            .vision
            .as_ref()
            .filter(|_| read_notes && !needs_model)
        {
            new.made.engines.push(vision.name());
        }
        if needs_model {
            let mut far = service
                .map(|s| online::reader(s, &self.settings.online))
                .transpose()?;
            if far.is_none() {
                self.vision(engines, live)?;
            }
            let reader: &mut dyn Reader = match (&mut far, &mut engines.vision) {
                (Some(far), _) => far.as_mut(),
                (None, Some(near)) => near,
                (None, None) => return Err(Trouble::say("The vision model could not be started")),
            };
            // More fits in the model of a big computer centre.
            let (most_pictures, most_letters) = if service.is_some() {
                (5, 60_000)
            } else {
                (2, 6_000)
            };
            if careful {
                for (i, page) in pages.iter_mut().enumerate() {
                    live.tell(
                        &format!("Reading page {} of {}", i + 1, words.len()),
                        i as u64,
                        words.len() as u64,
                    );
                    let picture = pictures.get(i).cloned().flatten();
                    if page.source != PageSource::File && i >= MOST_CAREFUL as usize {
                        page.check = Some("Read quickly, because the file is so long".into());
                    }
                    // The text in the file itself is better than what anybody reads from a picture.
                    if let (true, Some(picture)) = (page.source != PageSource::File, picture) {
                        let (blocks, check) = ask::read_page(reader, picture, &words[i], live)?;
                        if !blocks.is_empty() {
                            (page.blocks, page.check) = (blocks, check);
                            page.source = PageSource::Careful;
                        }
                    }
                }
            }
            let text = match pages.is_empty() {
                true => earlier,
                false => pages
                    .iter()
                    .map(Page::plain)
                    .collect::<Vec<_>>()
                    .join("\n\n"),
            };
            let short: String = text.chars().take(most_letters).collect();
            let some: Vec<_> = pictures
                .iter()
                .flatten()
                .take(most_pictures)
                .cloned()
                .collect();
            if describes {
                live.tell("Describing", 0, 0);
                let first = some.iter().take(1).cloned().collect();
                let shown = ask::describe(
                    reader,
                    first,
                    &self.known(task, &short, service.is_some()),
                    live,
                )?;
                let (title, category) = (shown.title, shown.category);
                new.shown = Shown {
                    title,
                    category,
                    ..new.shown.clone()
                };
                new.shown.application = shown.application;
                (new.shown.description, new.shown.tags) = (shown.description, shown.tags);
                new.wants.push(Want::Describe);
            }
            if let Some(rules) = task.rules.filter(|_| has_fields) {
                live.tell("Finding the values that the rules ask for", 0, 0);
                let examples = examples(work.rules.as_deref(), rules, most_letters / 6);
                let found = ask::fields(reader, rules, &examples, some, &short, live)?;
                new.checks.extend(rules.missing(&found));
                if short.len() < text.len() {
                    new.checks.push(
                        "Only the first part of this long file was used for the values".into(),
                    );
                }
                (new.shown.fields, new.has_fields) = (found, true);
            }
            new.made.engines.push(reader.name());
        }
        if wants(Want::Text) {
            if pages.iter().all(|p| p.blocks.is_empty()) {
                new.checks.push("No text was found in this file".into());
            }
            let text = pages.iter().map(Page::plain).collect::<Vec<_>>().join("\n");
            new.shown.language = language_of(&text).to_owned();
            new.shown.pages = pages;
            new.wants.push(Want::Text);
        }
        Ok(())
    }

    /// Text, words, pictures and what was not read of the pages, from the child that opens the file.
    #[allow(clippy::type_complexity)]
    fn pages(
        &self,
        task: &Look,
        pictures: Option<(u32, u32)>,
        notes: bool,
        live: &mut Live,
    ) -> Step<(Vec<Page>, Vec<String>, Vec<Option<PathBuf>>, Vec<Vec<Note>>)> {
        let ask = read::Ask {
            file: task.job.work.file.clone(),
            text: true,
            pdfium: (task.kind == Kind::Pdf).then(|| Part::Pdf.folder(&self.paths.ai())),
            pictures: pictures.map(|_| task.scratch.to_path_buf()),
            longest: pictures.map_or(0, |p| p.0),
            most_pictures: pictures.map_or(0, |p| p.1),
            notes: notes.then(|| task.scratch.to_path_buf()),
        };
        let mut child = Child::start("read", Share::Balanced)?;
        child.send(&ask)?;
        let (mut pages, mut words, mut files) = (Vec::new(), Vec::new(), Vec::new());
        let mut notes = Vec::new();
        let (mut whole, mut letters) = (0, 0);
        live.tell("Reading", 0, 0);
        loop {
            match child.next(live)? {
                Some(read::Said::Pages { count }) => whole = u64::from(count),
                Some(read::Said::Page {
                    page,
                    words: found,
                    picture,
                    notes: left,
                }) => {
                    notes.push(left);
                    letters += found.len();
                    if letters > MOST_LETTERS {
                        return Err(Trouble::say("This file has too much text to read at once"));
                    }
                    pages.push(page);
                    words.push(found);
                    files.push(picture);
                    live.tell("Reading", pages.len() as u64, whole);
                }
                Some(read::Said::Password) => {
                    return Err(Trouble::say("This PDF needs a password"))
                }
                Some(read::Said::Failed { message }) => return Err(Trouble::Failed(message)),
                Some(read::Said::Done) => return Ok((pages, words, files, notes)),
                None => return Err(Trouble::say("This file cannot be read. It may be damaged")),
            }
        }
    }

    fn known(&self, task: &Look, text: &str, online: bool) -> Known<'_> {
        // Tags help the model to stay with the words of the user, but nothing depends on them. They
        // are about other files, so an online service does not get them.
        let work = &task.job.work;
        let history = History::open(&self.paths.history_file()).ok();
        let tags = history.as_ref().filter(|_| !online);
        let tags = tags.and_then(|h| h.tags().ok()).unwrap_or_default();
        let application = match (&work.application, history) {
            (name, Some(history)) if name.is_empty() => {
                history.app_of(&work.file).unwrap_or_default()
            }
            (name, _) => name.clone(),
        };
        let code = &self.settings.describe_in;
        let language = LANGUAGES.iter().find(|(c, _)| !c.is_empty() && c == code);
        Known {
            categories: &self.settings.categories,
            tags: tags.into_iter().take(30).map(|(tag, _)| tag).collect(),
            application,
            language: language.map_or(String::new(), |(_, name)| (*name).to_owned()),
            file_name: task
                .job
                .work
                .file
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            text: text.chars().take(3_000).collect(),
        }
    }

    /// From the vision model when it is there anyway, and otherwise from the words themselves.
    fn title(
        &self,
        job: &Job,
        result: &Reading,
        engines: &mut Engines,
        live: &mut Live,
    ) -> Step<String> {
        let shown = result.shown();
        let simple = name::from_words(&shown.segments);
        let said: String = shown.plain().chars().take(5_000).collect();
        if shown.segments.is_empty() || said.chars().count() < 80 {
            return Ok(simple);
        }
        live.tell("Finding a name", 0, 0);
        let service = self
            .settings
            .online_for(job.work.by_hand(), job.work.online);
        let asked = match service {
            Some(service) => online::reader(service, &self.settings.online)
                .and_then(|mut reader| ask::title(reader.as_mut(), &said, live)),
            None if self.has_vision() && crate::work::fits_vision(true) => {
                engines.unload(live);
                self.vision(engines, live)
                    .and_then(|vision| ask::title(vision, &said, live))
            }
            None => return Ok(simple),
        };
        match asked {
            Ok(title) if !title.is_empty() => {
                self.results
                    .change(&result.id, |r| r.found.title.clone_from(&title))?;
                Ok(title)
            }
            Err(Trouble::Cancelled) => Err(Trouble::Cancelled),
            _ => Ok(simple),
        }
    }

    fn write_files(&self, job: &Job, result: &Reading) -> Step<()> {
        let mut places = Vec::new();
        if let Some(format) = job.work.beside {
            places.extend(result.original.parent().map(|p| (p.to_path_buf(), format)));
        }
        if let Some(folder) = &job.work.rules {
            let rules = Rules::load(folder).map_err(Trouble::Failed)?;
            let inside = rules.output_ready(folder).map_err(Trouble::Failed)?;
            places.push((inside, rules.output));
        }
        let transcript = job.work.want.contains(&Want::Transcript);
        if let Some(folder) = self
            .settings
            .transcript_folder
            .as_ref()
            .filter(|_| transcript)
        {
            places.push((folder.clone(), self.settings.format));
        }
        for (folder, format) in places {
            fs::create_dir_all(&folder)?;
            let written = output::save(result, format, &folder)?;
            let mark = output::mark(&written).unwrap_or_default();
            self.results.change(&result.id, |r| {
                r.written.insert(written.display().to_string(), mark);
                if !r.outputs.contains(&written) {
                    r.outputs.push(written);
                }
            })?;
        }
        Ok(())
    }

    /// The time of the file is its place in the history, so asking twice adds it once.
    fn add_to_history(&self, file: &Path) {
        let known = History::open(&self.paths.history_file()).and_then(|h| h.knows(file));
        let (Ok(false), Some(kind)) = (known, kind::of(file)) else {
            return;
        };
        let changed = fs::metadata(file).and_then(|m| m.modified()).ok();
        let since = changed.and_then(|t| t.duration_since(UNIX_EPOCH).ok());
        let (width, height) = match kind {
            Kind::Picture => image::image_dimensions(file).unwrap_or_default(),
            _ => (0, 0),
        };
        let entry = NewEntry {
            path: file.to_path_buf(),
            time_ms: since.map_or_else(now_ms, |t| t.as_millis() as i64),
            kind: kind.in_history(),
            width,
            height,
            ..Default::default()
        };
        let _ = Inbox::new(self.paths.inbox()).leave(&entry);
    }
}

struct Look<'a> {
    job: &'a Job,
    kind: Kind,
    rules: Option<&'a Rules>,
    scratch: &'a Path,
}

/// What this job found. Other parts of an earlier result stay.
#[derive(Default)]
struct New {
    shown: Shown,
    wants: Vec<Want>,
    has_fields: bool,
    checks: Vec<String>,
    made: Machine,
}

struct Scratch(PathBuf);

impl Scratch {
    fn new(folder: &Path) -> Step<Self> {
        let _ = fs::remove_dir_all(folder);
        fs::create_dir_all(folder)?;
        Ok(Self(folder.to_path_buf()))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn engine_of(pages: &[Page]) -> &'static str {
    match pages.iter().all(|p| p.source == PageSource::File) && !pages.is_empty() {
        true => "Text in the file",
        false => "Windows text recognition",
    }
}

fn examples(folder: Option<&Path>, rules: &Rules, most_letters: usize) -> Vec<Example> {
    let read = |path: PathBuf| {
        let small = fs::metadata(&path).is_ok_and(|m| m.len() < 4 << 20);
        let path = spyglass_core::ai::rules::inside(folder?, &path).filter(|_| small)?;
        fs::read_to_string(path).ok()
    };
    let one = |example: &spyglass_core::ai::rules::Example| {
        let folder = folder?;
        let saved: serde_json::Value =
            serde_json::from_str(&read(folder.join(&example.result))?).ok()?;
        let pages = saved["pages"].as_array().into_iter().flatten();
        let text: Vec<_> = pages.filter_map(|p| p["text"].as_str()).collect();
        let text: String = text.join("\n").chars().take(most_letters).collect();
        let result = saved.get("fields")?.to_string();
        Some(Example { text, result })
    };
    rules.examples.iter().filter_map(one).collect()
}
