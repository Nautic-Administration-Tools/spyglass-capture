//! What an AI assistant asks for through `spyglass-ai mcp`: captures and recordings. The switches in
//! the settings are checked here again, and every recording shows the usual bar.
use super::{open_studio, App, UserEvent};
use crate::{session::Task, store::Store};
use spyglass_core::{ai::AgentRights, job::JobContext, paths::Paths, settings::Settings};
use spyglass_platform::{Access, CaptureOptions, ScreenCapture};
use spyglass_ui_model::{
    flow::{work, BarAction, Event as FlowEvent, Frozen, Phase},
    hooks::{Capture, CaptureStore},
    selection::{Choice, Mode, Source},
    studio::{
        right_of, AssistantAnswer, AssistantQuestion as Question, AssistantRequest,
        Question as Ask, Right, ScreenArea, VideoNow, View,
    },
};
use std::{
    sync::{mpsc, Arc, Mutex},
    time::{Duration, SystemTime},
};
use winit::event_loop::{ActiveEventLoop, EventLoopProxy};

/// The link waits two seconds for its answer.
const ANSWER: Duration = Duration::from_millis(1800);

#[derive(Debug)]
pub enum Event {
    Asked(Question, mpsc::SyncSender<AssistantAnswer>),
    /// The file of a capture that was made for an assistant.
    Captured(String),
}

/// Runs on the thread of the link. `None`: the line is no question of an assistant.
pub(super) fn hear(line: &str, proxy: &Mutex<EventLoopProxy<UserEvent>>) -> Option<Option<String>> {
    let request: AssistantRequest = serde_json::from_str(line).ok()?;
    let answer = || {
        let (reply, answer) = mpsc::sync_channel(1);
        let event = Event::Asked(request.assistant, reply);
        proxy
            .lock()
            .ok()?
            .send_event(UserEvent::Assistant(event))
            .ok()?;
        serde_json::to_string(&answer.recv_timeout(ANSWER).ok()?).ok()
    };
    Some(answer())
}

fn refused(why: impl Into<String>) -> AssistantAnswer {
    AssistantAnswer {
        problem: Some(why.into()),
        ..Default::default()
    }
}

impl App {
    pub(super) fn assist(&mut self, event_loop: &ActiveEventLoop, event: Event) {
        let (question, reply) = match event {
            Event::Asked(question, reply) => (question, reply),
            Event::Captured(name) => {
                self.session
                    .flow
                    .notice("An assistant captured your screen", name);
                return self.perform(event_loop, Vec::new());
            }
        };
        let answer = match self.allowed(&question) {
            Err(why) => refused(why),
            Ok(settings) => match question {
                // Answers later, from its own thread.
                Question::Capture(area) => return self.assist_capture(area, settings, reply),
                other => self.assist_now(event_loop, other),
            },
        };
        let _ = reply.try_send(answer);
    }

    /// The settings are read again for every question. Unreadable settings mean no.
    fn allowed(&self, question: &Question) -> Result<Settings, String> {
        let paths = Paths::find().map_err(|e| format!("{e:#}"))?;
        let settings = Settings::load(&paths.settings_file()).map_err(|e| e.to_string())?;
        let right = match question {
            Question::Open(_) => Right::Look,
            Question::Run(command) => right_of(*command),
            _ => Right::Capture,
        };
        let rights: &AgentRights = &settings.ai.agents;
        if !right.allowed(rights) {
            return Err(right.refusal(rights));
        }
        Ok(settings)
    }

    fn assist_now(&mut self, event_loop: &ActiveEventLoop, question: Question) -> AssistantAnswer {
        // An earlier failure is no news for other questions.
        let starts_audio = question == Question::RecordAudio;
        let tasks = match question {
            Question::Capture(_) => Vec::new(),
            Question::RecordVideo(area) => match self.assist_video(area) {
                Ok(tasks) => tasks,
                Err(why) => return refused(why),
            },
            Question::RecordAudio => match self.assist_audio() {
                Ok(tasks) => tasks,
                Err(why) => return refused(why),
            },
            Question::Stop { video, audio } => {
                let mut tasks = Vec::new();
                if video {
                    // Also ends a countdown.
                    if matches!(
                        self.session.flow.phase,
                        Phase::Recording(_) | Phase::CountingVideo(_)
                    ) {
                        tasks.extend(self.session.handle(FlowEvent::Bar(BarAction::Stop)));
                    }
                }
                if audio && self.session.audio().is_some() {
                    tasks.extend(self.session.audio_bar(BarAction::Stop));
                }
                tasks
            }
            Question::Recording => Vec::new(),
            Question::Open(file) => match open_studio(&View::Edit(file)) {
                Ok(_) => Vec::new(),
                Err(e) => return refused(format!("{e:#}")),
            },
            Question::Run(command) => self.session.run(command),
        };
        self.perform(event_loop, tasks);
        self.recording_now(starts_audio)
    }

    fn recording_now(&mut self, starts_audio: bool) -> AssistantAnswer {
        let video = match &self.session.flow.phase {
            Phase::CountingVideo(_) => Some(VideoNow {
                counting_down: true,
                ..Default::default()
            }),
            Phase::Recording(r) => Some(VideoNow {
                counting_down: false,
                started: r.started,
                paused: r.paused,
                stopping: r.stopping,
                ms: r.ms,
                notice: r.notice.clone(),
            }),
            _ => None,
        };
        let (status, _) = self.session.answer(Ask::Status);
        AssistantAnswer {
            problem: status
                .audio_problem
                .filter(|_| starts_audio && status.audio.is_none()),
            video,
            audio: status.audio,
            ..Default::default()
        }
    }

    fn assist_video(&mut self, area: ScreenArea) -> Result<Vec<Task>, String> {
        if !self.session.available.record_video {
            return Err("Videos cannot be recorded on this computer.".into());
        }
        if !self.session.flow.is_idle() {
            return Err("Spyglass is busy with another capture or recording.".into());
        }
        self.session.reload_settings();
        let monitors = self.capture.monitors().map_err(|e| format!("{e:#}"))?;
        let area = resolve(area, &monitors)?;
        let frozen = Frozen {
            frame: spyglass_platform::Frame {
                image: spyglass_core::Bitmap::new(0, 0),
                area,
            },
            monitors,
            windows: Vec::new(),
        };
        // The window with choices waits for a click, so the choices of last time count.
        let ask = std::mem::replace(&mut self.session.flow.video.ask_first, false);
        self.session.flow.phase = Phase::Choosing(Arc::new(frozen));
        let tasks = self.session.handle(FlowEvent::Chosen(Choice {
            window: None,
            area,
            source: Source::Region,
            mode: Mode::Video,
        }));
        self.session.flow.video.ask_first = ask;
        Ok(tasks)
    }

    fn assist_audio(&mut self) -> Result<Vec<Task>, String> {
        if !self.session.available.record_audio {
            return Err("Audio cannot be recorded on this computer.".into());
        }
        if self.session.audio().is_some() {
            return Err("An audio recording runs already.".into());
        }
        self.session.reload_settings();
        let audio = &self.session.settings.audio;
        if audio.sources.is_empty() || !audio.consent_read {
            return Err(
                "The user has to record audio once in Spyglass first, to choose the \
                        sources."
                    .into(),
            );
        }
        Ok(self.session.answer(Ask::StartAudio).1)
    }

    fn assist_capture(
        &mut self,
        area: ScreenArea,
        settings: Settings,
        reply: mpsc::SyncSender<AssistantAnswer>,
    ) {
        let busy = !self.session.flow.is_idle() && self.session.flow.recording().is_none();
        let why = if busy {
            Some("Spyglass is busy with another capture.")
        } else if self.capture.is_locked() {
            Some("The screen is locked.")
        } else if self.capture.only_picks() || self.capture.access() == Access::Unavailable {
            Some("This system does not let a program take the screen by itself.")
        } else {
            None
        };
        if let Some(why) = why {
            let _ = reply.try_send(refused(why));
            return;
        }
        // Our own panel must not be in the picture.
        let settle = self.session.flow.panel_visible;
        if settle {
            let tasks = self.session.handle(FlowEvent::PanelClosed);
            debug_assert!(tasks.is_empty());
            self.panel = None;
        }
        let (capture, proxy) = (self.capture.clone(), self.proxy.clone());
        std::thread::spawn(move || {
            let answer = match take(&*capture, area, settle, settings) {
                Ok((answer, name)) => {
                    let _ = proxy.send_event(UserEvent::Assistant(Event::Captured(name)));
                    answer
                }
                Err(why) => refused(why),
            };
            let _ = reply.try_send(answer);
        });
    }
}

/// The part of the desktop that was asked for.
fn resolve(
    area: ScreenArea,
    monitors: &[spyglass_platform::Monitor],
) -> Result<spyglass_core::Rect, String> {
    let desktop = monitors.iter().map(|m| m.area).reduce(|a, b| {
        let (x, y) = (a.x.min(b.x), a.y.min(b.y));
        let right = a.right().max(b.right());
        let bottom = a.bottom().max(b.bottom());
        spyglass_core::Rect::new(x, y, (right - x) as u32, (bottom - y) as u32)
    });
    let desktop = desktop.ok_or("No screen was found.")?;
    match area {
        ScreenArea::All => Ok(desktop),
        ScreenArea::Monitor(number) => {
            let found = number.checked_sub(1).and_then(|i| monitors.get(i));
            found.map(|m| m.area).ok_or_else(|| {
                let list: Vec<_> = monitors
                    .iter()
                    .enumerate()
                    .map(|(i, m)| {
                        let a = m.area;
                        format!("{}: {}x{} at {},{}", i + 1, a.width, a.height, a.x, a.y)
                    })
                    .collect();
                format!("There is no such monitor. There are: {}.", list.join("; "))
            })
        }
        ScreenArea::Region(region) => region
            .intersect(&desktop)
            .filter(|r| !r.is_empty())
            .ok_or_else(|| "That area is not on the screen.".into()),
    }
}

fn take(
    screen: &dyn ScreenCapture,
    area: ScreenArea,
    settle: bool,
    settings: Settings,
) -> Result<(AssistantAnswer, String), String> {
    let options = CaptureOptions {
        include_cursor: settings.include_cursor,
    };
    let frozen = work::freeze(screen, None, settle, options).map_err(|why| match why {
        spyglass_ui_model::flow::NoCapture::Failed(why) => format!("{why}."),
        _ => "The system did not allow a capture.".into(),
    })?;
    let area = resolve(area, &frozen.monitors)?;
    let origin = frozen.frame.area;
    let mut part = area;
    part.x -= origin.x;
    part.y -= origin.y;
    let image = frozen
        .frame
        .image
        .crop(part)
        .ok_or("That area is not on the screen.")?;
    let (width, height) = (image.width(), image.height());
    let paths = Paths::find().map_err(|e| format!("{e:#}"))?;
    let store = Store::new(paths, settings, Some(spyglass_platform::utc_offset_minutes));
    let capture = Capture {
        id: 0,
        thumbnail: Arc::new(work::shrink(&image, 208, 144)),
        image: Some(Arc::new(image)),
        area,
        source: Source::Region,
        taken: SystemTime::now(),
        file: None,
    };
    let saved = store
        .save_original(&capture, &JobContext::default())
        .map_err(|problem| problem.to_string())?;
    let name = saved
        .path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let answer = AssistantAnswer {
        file: Some(saved.path),
        width,
        height,
        ..Default::default()
    };
    Ok((answer, name))
}

#[cfg(test)]
mod tests {
    use super::*;
    use spyglass_core::Rect;
    use spyglass_platform::Monitor;

    #[test]
    fn an_area_stays_on_the_screens() {
        let monitor = |x, width| Monitor {
            id: String::new(),
            area: Rect::new(x, 0, width, 100),
            scale: 1.0,
            primary: x == 0,
        };
        let both = [monitor(0, 200), monitor(-100, 100)];
        let all = resolve(ScreenArea::All, &both);
        assert_eq!(all, Ok(Rect::new(-100, 0, 300, 100)));
        let second = resolve(ScreenArea::Monitor(2), &both);
        assert_eq!(second, Ok(both[1].area));
        for number in [0, 3] {
            assert!(resolve(ScreenArea::Monitor(number), &both).is_err());
        }
        let part = resolve(ScreenArea::Region(Rect::new(150, 50, 500, 500)), &both);
        assert_eq!(part, Ok(Rect::new(150, 50, 50, 50)));
        assert!(resolve(ScreenArea::Region(Rect::new(900, 0, 5, 5)), &both).is_err());
        assert!(resolve(ScreenArea::All, &[]).is_err());
    }
}
