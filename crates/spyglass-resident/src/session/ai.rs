//! What the resident has to do with the work of `spyglass-ai`: it hears when a job ends and says
//! so, and it starts a look at a watched folder when something changed there. It never reads a
//! document and never loads a model.
use super::{Session, Task};
use spyglass_core::{
    ai::{job::Asked, parts, Job, Part, Queue, ResultStore, State, Want},
    files, log,
    recording::Transcript,
};
use spyglass_platform::watch::{Folder, Watch};
use spyglass_ui_model::{
    flow::{panel_state::PanelState, Effect},
    studio::View,
};
use std::{
    collections::{HashSet, VecDeque},
    fs,
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, Sender},
    time::Duration,
};

mod words;
use words::{Button, Item, Kind, Notice};

/// How long a watched folder must be quiet before it is looked at.
const QUIET: Duration = Duration::from_secs(2);
/// Jobs end with one rename, so there is nothing to wait for.
const AT_ONCE: Duration = Duration::from_millis(100);
/// Shown below a saved recording.
pub(super) const FOLLOWS: &str = "A transcript follows";

pub(super) struct Ai {
    watch: Option<Watch>,
    changed: Sender<PathBuf>,
    heard: Receiver<PathBuf>,
    /// The folders with rules that are watched now.
    folders: Vec<PathBuf>,
    /// Jobs that ended and were seen.
    seen: HashSet<String>,
    notices: VecDeque<Notice>,
    /// `Flow::panel_shows` when the first notice was put in the panel.
    showing: Option<u64>,
    pub(super) start_scan: fn(&Path) -> std::io::Result<()>,
    pub(super) start_work: fn() -> std::io::Result<()>,
}

impl Default for Ai {
    fn default() -> Self {
        let (changed, heard) = mpsc::channel();
        Self {
            watch: None,
            changed,
            heard,
            folders: Vec::new(),
            seen: HashSet::new(),
            notices: VecDeque::new(),
            showing: None,
            start_scan: spyglass_platform::work::start_ai_scan,
            start_work: spyglass_platform::work::start_ai_work,
        }
    }
}

impl Session {
    /// Starts to listen. Once, and not in automated runs.
    pub fn use_ai(&mut self) {
        let ended = ended_folders(&self.paths.ai());
        for folder in &ended {
            if let Err(e) = fs::create_dir_all(folder) {
                log::failed("Making the folder for finished work", e);
            }
        }
        self.ai.seen = ids(&ended);
        self.watch_folders();
        let queue = Queue::new(self.paths.ai());
        let left = !queue.list(State::Waiting).is_empty() || !queue.list(State::Running).is_empty();
        if left {
            self.start_ai_work();
        }
    }

    /// After the settings changed.
    pub(super) fn rewatch(&mut self) {
        if self.ai.watch.is_some() && self.ai.folders != self.settings.ai.watched {
            self.watch_folders();
        }
    }

    fn watch_folders(&mut self) {
        self.ai.folders = self.settings.ai.watched.clone();
        let ended = ended_folders(&self.paths.ai());
        let ended = ended.map(|path| Folder {
            path,
            quiet: AT_ONCE,
        });
        let watched = self.ai.folders.iter().map(|path| Folder {
            path: path.clone(),
            quiet: QUIET,
        });
        let all = ended.into_iter().chain(watched).collect();
        let (changed, wake) = (self.ai.changed.clone(), self.wake.clone());
        // The old one ends first. The new one tells every folder once, so what came while nobody
        // watched is looked at as well.
        self.ai.watch = None;
        let started = Watch::start(all, move |folder| {
            if changed.send(folder.to_owned()).is_ok() {
                wake();
            }
        });
        match started {
            Ok(watch) => self.ai.watch = Some(watch),
            Err(e) => {
                log::failed("Watching folders", e);
                for folder in &self.ai.folders {
                    self.scan(folder);
                }
            }
        }
    }

    fn scan(&self, folder: &Path) {
        if let Err(e) = (self.ai.start_scan)(folder) {
            log::failed("Looking at a watched folder", e);
        }
    }

    fn start_ai_work(&self) {
        if let Err(e) = (self.ai.start_work)() {
            log::failed("Starting the work in the background", e);
        }
    }

    /// Keeps the menu of the file manager on the programs that run now, which an upgrade or a
    /// moved folder changes.
    pub fn use_explorer_menu(&mut self) {
        if !self.settings.ai.explorer_menu || !spyglass_platform::explorer_menu::is_possible() {
            return;
        }
        let program = std::env::current_exe().map_err(|e| e.to_string());
        let done = program.and_then(|p| spyglass_platform::explorer_menu::set(true, &p));
        if let Err(e) = done {
            log::failed("Keeping the menu of the file manager", e);
        }
    }

    /// What the watch heard since the last look.
    pub(super) fn ai_news(&mut self) {
        let ended = ended_folders(&self.paths.ai());
        let mut jobs = false;
        while let Ok(folder) = self.ai.heard.try_recv() {
            match ended.contains(&folder) {
                true => jobs = true,
                false if self.ai.folders.contains(&folder) => self.scan(&folder),
                false => {}
            }
        }
        if jobs {
            self.look_at_jobs();
        }
    }

    fn look_at_jobs(&mut self) {
        let folder = self.paths.ai();
        let now = ids(&ended_folders(&folder));
        let mut new: Vec<&String> = now.difference(&self.ai.seen).collect();
        new.sort();
        let (queue, results) = (Queue::new(&folder), ResultStore::new(&folder));
        let found: Vec<_> = new.into_iter().filter_map(|id| queue.find(id)).collect();
        self.ai.seen = now;
        for (state, job) in found {
            if matches!(state, State::Done | State::Failed) {
                self.job_ended(state, &job, &results);
            }
        }
        self.show_ai_notice();
    }

    fn job_ended(&mut self, state: State, job: &Job, results: &ResultStore) {
        let failed = state == State::Failed;
        let transcript = job.work.want.contains(&Want::Transcript);
        let result = job.done.result.as_deref().and_then(|id| results.get(id));
        let renamed = result.as_ref().is_some_and(|r| {
            r.earlier_name
                .as_ref()
                .is_some_and(|old| *old != r.original)
        });
        // The result knows the name of now.
        let original = result.as_ref().map(|r| r.original.clone());
        let original = original.unwrap_or_else(|| job.work.file.clone());
        let output = result.as_ref().and_then(|r| r.outputs.first().cloned());
        let beside = job.work.beside.is_some();
        let kind = match () {
            _ if job.work.asked != Asked::User => Kind::Background,
            _ if failed => Kind::Failed,
            _ if beside => Kind::Beside,
            _ => Kind::Ready,
        };
        if transcript {
            self.ai.notices.retain(|n| n.kind != Kind::NeedModel);
        }
        self.add_notice(
            kind,
            Item {
                file: match beside {
                    true => output.unwrap_or_else(|| original.clone()),
                    false => original.clone(),
                },
                original,
                result: result.map(|r| r.id),
                problem: job.problem.clone(),
                transcript,
                failed,
                beside,
                renamed,
            },
        );
    }

    /// Many files share one notice.
    fn add_notice(&mut self, kind: Kind, item: Item) {
        match self.ai.notices.iter_mut().find(|n| n.kind == kind) {
            Some(notice) => notice.items.push(item),
            None => self.ai.notices.push_back(Notice {
                kind,
                items: vec![item],
            }),
        }
        // The one in the panel says more now.
        self.changes += 1;
    }

    /// A recording with this wish was saved.
    pub(super) fn transcript_asked(&mut self, transcript: &Transcript, file: &Path) {
        let needed = Part::of_speech(transcript.model);
        if !parts::missing(&needed, &transcript.ai).is_empty() {
            self.ai.notices.retain(|n| n.kind != Kind::NeedModel);
            self.add_notice(
                Kind::NeedModel,
                Item {
                    file: file.to_owned(),
                    original: file.to_owned(),
                    transcript: true,
                    ..Item::default()
                },
            );
        }
    }

    /// Puts the oldest notice in the panel, when the panel is free. It stays until it is closed or, for
    /// good news, its time is over, and
    /// comes back when a capture took its place.
    pub(super) fn show_ai_notice(&mut self) {
        let Some(notice) = self.ai.notices.front() else {
            self.ai.showing = None;
            return;
        };
        let ours = self.ai.showing == Some(self.flow.panel_shows) && self.flow.panel_visible;
        if !self.flow.is_idle() || (self.flow.panel_visible && !ours) {
            return;
        }
        let state = notice.panel();
        if ours {
            let message = self.flow.panel.take().and_then(|p| p.message);
            self.flow.panel = Some(PanelState { message, ..state });
        } else {
            self.flow.show(state);
            self.ai.showing = Some(self.flow.panel_shows);
        }
    }

    /// The panel is being closed by the user.
    pub(super) fn close_ai_notice(&mut self) {
        if self.ai.showing == Some(self.flow.panel_shows) {
            self.ai.notices.pop_front();
            self.ai.showing = None;
        }
    }

    /// A button of a notice.
    pub(super) fn ai_button(&mut self, index: usize) -> Vec<Task> {
        let Some(notice) = self.ai.notices.front() else {
            return Vec::new();
        };
        let (Some(button), Some(first)) = (
            notice.buttons().get(index).copied(),
            notice.items.first().cloned(),
        ) else {
            return Vec::new();
        };
        let view = match button {
            Button::Open(view) => view.into(),
            Button::Edit => View::Edit(first.original),
            Button::ShowInFolder => {
                if let Err(e) = spyglass_platform::show_in_folder(&first.file) {
                    self.say(Err(format!("{e:#}.")));
                }
                return Vec::new();
            }
            Button::CopyText => {
                self.copy_text(first.result.as_deref());
                return Vec::new();
            }
            Button::UndoName => {
                self.undo_name(first.result.as_deref());
                return Vec::new();
            }
        };
        self.close_ai_notice();
        let mut tasks = vec![Task::OpenStudio(view)];
        tasks.extend(self.handle(spyglass_ui_model::flow::Event::PanelClosed));
        tasks
    }

    fn say(&mut self, message: Result<&str, String>) {
        if let Some(panel) = &mut self.flow.panel {
            panel.message = Some(message.map(str::to_owned));
        }
        self.changes += 1;
    }

    fn copy_text(&mut self, result: Option<&str>) {
        let store = ResultStore::new(self.paths.ai());
        let text = result
            .and_then(|id| store.get(id))
            .map(|r| r.shown().plain());
        match text {
            Some(text) if !text.is_empty() => {
                // No capture has the number 0, so the answer changes nothing else.
                self.runner.run(Effect::CopyText { id: 0, text });
                self.say(Ok("Text copied"));
            }
            Some(_) => self.say(Err("No speech found in this recording.".into())),
            None => self.say(Err("The text is not there any more.".into())),
        }
    }

    fn undo_name(&mut self, result: Option<&str>) {
        let store = ResultStore::new(self.paths.ai());
        let restored = result.ok_or_else(|| "The name is not known any more.".to_owned());
        match restored.and_then(|id| restore_name(&store, id)) {
            Ok(file) => {
                if let Some(item) = self
                    .ai
                    .notices
                    .front_mut()
                    .and_then(|n| n.items.first_mut())
                {
                    (item.file, item.original, item.renamed) = (file.clone(), file, false);
                }
                self.say(Ok("The old name is back"));
                self.show_ai_notice();
            }
            Err(why) => self.say(Err(why)),
        }
    }
}

/// Gives a recording its earlier name again, and the folder of its sources with it. A file that has
/// taken that name since is never replaced.
fn restore_name(store: &ResultStore, id: &str) -> Result<PathBuf, String> {
    let gone = "The file was moved or deleted. The text is still here.";
    let result = store.get(id).ok_or(gone)?;
    let (Some(old), now) = (result.earlier_name, result.original) else {
        return Err("The name was not changed.".into());
    };
    if !now.is_file() {
        return Err(gone.into());
    }
    let text = |p: Option<&std::ffi::OsStr>| p.unwrap_or_default().to_string_lossy().into_owned();
    let folder = old.parent().unwrap_or(Path::new("."));
    let (stem, extension) = (text(old.file_stem()), text(old.extension()));
    let target = files::name_new(&now, folder, &stem, &extension)
        .map_err(|e| format!("The name could not be changed: {e}."))?;
    let sources = |file: &Path| {
        let stem = text(file.file_stem());
        file.with_file_name(format!("{stem} sources"))
    };
    let (from, to) = (sources(&now), sources(&target));
    if from.is_dir() && !to.exists() {
        if let Err(e) = files::rename_with_retry(&from, &to) {
            log::failed("Renaming the folder of the sources", e);
        }
    }
    let restored = target.clone();
    store
        .change(id, |r| {
            r.original = restored;
            // So the history finds the capture that had this name.
            r.earlier_name = Some(now);
        })
        .map_err(|e| format!("The name is back, but the history does not know it yet: {e}."))?;
    Ok(target)
}

fn ended_folders(ai: &Path) -> [PathBuf; 2] {
    [ai.join("done"), ai.join("failed")]
}

fn ids(folders: &[PathBuf]) -> HashSet<String> {
    let files = folders.iter().filter_map(|f| fs::read_dir(f).ok());
    let names = files.flat_map(|f| f.flatten()).filter_map(|f| {
        let name = f.file_name().into_string().ok()?;
        Some(name.strip_suffix(".json")?.to_owned())
    });
    names.collect()
}

#[cfg(test)]
mod tests;
