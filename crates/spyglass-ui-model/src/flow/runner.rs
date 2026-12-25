//! Runs the effects of the flow on background threads and brings the results back as events.
use super::{
    work::{self, sentence},
    Effect, Event,
};
use crate::{
    backend::{Services, Wake},
    hooks::{CaptureStore, Extensions, SaveAs},
};
use spyglass_core::{
    job::{Job, JobContext},
    log,
    registry::Problem,
};
use spyglass_platform::{CaptureOptions, Clipboard, ScreenCapture, TextRecognition, WindowList};
use std::{
    path::{Path, PathBuf},
    sync::{mpsc, Arc},
    time::{Duration, Instant},
};

/// Another program can hold up a copy for ever. The next one then tries anyway.
const COPY_TURN: Duration = Duration::from_secs(10);
const STOPPED: &str = "The work stopped unexpectedly";

fn problem(problem: Problem) -> String {
    log::failed("Saving a capture", &problem.detail);
    sentence(problem)
}

struct Task {
    job: Job<Event>,
    /// Reported when the work panics, so the flow never waits for ever.
    lost: Option<Event>,
    /// Must end before the program closes.
    important: bool,
}

pub struct Runner {
    capture: Arc<dyn ScreenCapture>,
    windows: Option<Arc<dyn WindowList>>,
    clipboard: Arc<dyn Clipboard>,
    text: Option<Arc<dyn TextRecognition>>,
    store: Option<Arc<dyn CaptureStore>>,
    save_as: Option<Arc<dyn SaveAs>>,
    wake: Wake,
    tasks: Vec<Task>,
    /// Closes when the last copy to the clipboard has ended.
    last_copy: Option<mpsc::Receiver<()>>,
}

impl Runner {
    pub fn new(services: &Services, extensions: &Extensions, wake: Wake) -> Self {
        Self {
            capture: services.capture.clone(),
            windows: services.windows.clone(),
            clipboard: services.clipboard.clone(),
            text: services.text.clone(),
            store: extensions.store.clone(),
            save_as: extensions.save_as.clone(),
            wake,
            tasks: Vec::new(),
            last_copy: None,
        }
    }

    /// Copies wait for each other, so the clipboard ends with the newest one. Keep what the closure
    /// returns until the copy is done.
    fn next_copy(&mut self) -> impl FnOnce() -> mpsc::Sender<()> + Send + 'static {
        let (ended, next) = mpsc::channel();
        let before = self.last_copy.replace(next);
        move || {
            if let Some(before) = before {
                // It never sends. An error means that it ended.
                let _ = before.recv_timeout(COPY_TURN);
            }
            ended
        }
    }

    /// Gives back effects that belong to the windows, such as showing the overlay.
    pub fn run(&mut self, effect: Effect) -> Option<Effect> {
        match effect {
            Effect::Freeze {
                settle,
                include_cursor,
            } => {
                let options = CaptureOptions { include_cursor };
                let (capture, windows) = (self.capture.clone(), self.windows.clone());
                self.start(Event::Frozen(Err(STOPPED.into())), false, move |_| {
                    Event::Frozen(work::freeze(&*capture, windows.as_deref(), settle, options))
                });
            }
            Effect::Pick {
                id,
                mode,
                settle,
                include_cursor,
            } => {
                let options = CaptureOptions { include_cursor };
                let capture = self.capture.clone();
                let lost = Event::Picked {
                    mode,
                    result: Err(STOPPED.into()),
                };
                self.start(lost, false, move |_| Event::Picked {
                    mode,
                    result: work::pick(id, &*capture, mode, settle, options),
                });
            }
            Effect::Cut { id, frozen, choice } => {
                let mode = choice.mode;
                let windows = self.windows.clone();
                self.start(
                    Event::Cut {
                        mode,
                        result: Err(STOPPED.into()),
                    },
                    true,
                    move |_| Event::Cut {
                        mode,
                        result: work::take(id, &frozen, choice, windows.as_deref()),
                    },
                );
            }
            Effect::Save(capture) => {
                let store = self.store.clone()?;
                let id = capture.id;
                self.start(
                    Event::Saved {
                        id,
                        result: Err(STOPPED.into()),
                    },
                    true,
                    move |job| {
                        let result = store.save_original(&capture, job).map_err(problem);
                        Event::Saved { id, result }
                    },
                );
            }
            Effect::CopyImage(capture) => {
                let (clipboard, store) = (self.clipboard.clone(), self.store.clone());
                let id = capture.id;
                let turn = self.next_copy();
                self.start(
                    Event::Copied {
                        id,
                        result: Err(STOPPED.into()),
                    },
                    true,
                    move |_| {
                        let _turn = turn();
                        let result = work::pixels(&capture, store.as_deref()).and_then(|image| {
                            clipboard
                                .set_image(&image)
                                .map_err(|e| work::told("Copying the picture", e))
                        });
                        Event::Copied { id, result }
                    },
                );
            }
            Effect::CopyText { id, text } => {
                let clipboard = self.clipboard.clone();
                let turn = self.next_copy();
                self.start(
                    Event::Copied {
                        id,
                        result: Err(STOPPED.into()),
                    },
                    true,
                    move |_| {
                        let _turn = turn();
                        let result = clipboard
                            .set_text(&text)
                            .map_err(|e| work::told("Copying the text", e));
                        Event::Copied { id, result }
                    },
                );
            }
            Effect::ReadText(capture) => {
                let text = self.text.clone()?;
                let id = capture.id;
                self.start(
                    Event::TextRead {
                        id,
                        result: Err(STOPPED.into()),
                    },
                    false,
                    move |_| {
                        let result = work::pixels(&capture, None).and_then(|image| {
                            text.recognize(&image)
                                .map_err(|e| work::told("Reading the text", e))
                        });
                        Event::TextRead { id, result }
                    },
                );
            }
            Effect::PreparePin(mut capture) => {
                let store = self.store.clone();
                self.start(Event::PinReady(Err(STOPPED.into())), false, move |_| {
                    Event::PinReady(work::pixels(&capture, store.as_deref()).map(|image| {
                        capture.image = Some(image);
                        capture
                    }))
                });
            }
            Effect::SaveAs(capture) => {
                let save_as = self.save_as.clone()?;
                let id = capture.id;
                self.start(
                    Event::SavedAs {
                        id,
                        result: Err(STOPPED.into()),
                    },
                    false,
                    move |job| {
                        let result = save_as.save_as(&capture, job).map_err(problem);
                        Event::SavedAs { id, result }
                    },
                );
            }
            Effect::PlayFile(file) => self.open(file, spyglass_platform::open_file),
            Effect::ShowFile(file) => self.open(file, spyglass_platform::show_in_folder),
            Effect::CopyFile { id, file } => {
                let clipboard = self.clipboard.clone();
                let turn = self.next_copy();
                let lost = Event::Copied {
                    id,
                    result: Err(STOPPED.into()),
                };
                self.start(lost, true, move |_| {
                    let _turn = turn();
                    let result = clipboard
                        .set_file(&file)
                        .map_err(|e| work::told("Copying the file", e));
                    Event::Copied { id, result }
                });
            }
            other => return Some(other),
        }
        None
    }

    fn open(&mut self, file: PathBuf, how: fn(&Path) -> anyhow::Result<()>) {
        let lost = Event::FileProblem(STOPPED.into());
        self.start(lost, false, move |_| match how(&file) {
            Ok(()) => Event::Copied {
                id: 0,
                result: Ok(()),
            },
            Err(e) => Event::FileProblem(sentence(e)),
        });
    }

    fn start(
        &mut self,
        lost: Event,
        important: bool,
        work: impl FnOnce(&JobContext) -> Event + Send + 'static,
    ) {
        let wake = self.wake.clone();
        let job = Job::start(JobContext::default(), move || wake(), work);
        self.tasks.push(Task {
            job,
            lost: Some(lost),
            important,
        });
    }

    /// The results since the last call. Never blocks.
    pub fn poll(&mut self) -> Vec<Event> {
        let mut events = Vec::new();
        self.tasks.retain_mut(|task| match task.job.poll() {
            Ok(None) => true,
            Ok(Some(event)) => {
                events.push(event);
                false
            }
            Err(_) => {
                events.extend(task.lost.take());
                false
            }
        });
        events
    }

    pub fn is_busy(&self) -> bool {
        !self.tasks.is_empty()
    }

    pub fn has_important_work(&self) -> bool {
        self.tasks.iter().any(|t| t.important)
    }

    /// Waits for saving and copying before the program ends. `follow_up` turns each event into new
    /// work, because a finished cut still has to be saved. False when the time ran out.
    pub fn finish(
        &mut self,
        limit: Duration,
        mut follow_up: impl FnMut(Event) -> Vec<Effect>,
    ) -> bool {
        let end = Instant::now() + limit;
        while self.has_important_work() {
            for event in self.poll() {
                for effect in follow_up(event) {
                    self.run(effect);
                }
            }
            if Instant::now() >= end {
                return false;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        true
    }
}
