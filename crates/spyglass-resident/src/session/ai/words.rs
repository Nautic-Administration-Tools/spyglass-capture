//! The sentences and buttons of each notice.
use spyglass_ui_model::{flow::panel_state::PanelState, icons::Icon, studio::View};
use std::{path::PathBuf, time::Duration};

/// How long a notice about a file that is done stays.
const DONE_SHOWS: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    /// Text of something that the user asked for.
    Ready,
    /// Written beside the original.
    Beside,
    Failed,
    /// Asked by an agent or by folders: one notice for all of it.
    Background,
    NeedModel,
}

#[derive(Clone, Debug, Default)]
pub(super) struct Item {
    pub file: PathBuf,
    /// The capture itself, which `file` is not when the text was written beside it.
    pub original: PathBuf,
    pub result: Option<String>,
    pub problem: Option<String>,
    pub transcript: bool,
    pub failed: bool,
    pub beside: bool,
    /// Got a new name from what was said.
    pub renamed: bool,
}

pub(super) struct Notice {
    pub kind: Kind,
    /// Never empty.
    pub items: Vec<Item>,
}

#[derive(Clone, Copy)]
pub(super) enum Button {
    /// The recording or capture, with its text.
    Edit,
    Open(Opens),
    ShowInFolder,
    CopyText,
    UndoName,
}

/// The windows that a notice opens without a file.
#[derive(Clone, Copy)]
pub(super) enum Opens {
    History,
    Work,
}

impl Notice {
    pub fn buttons(&self) -> Vec<Button> {
        let one = self.items.len() == 1;
        let first = &self.items[0];
        let failed = self.items.iter().any(|i| i.failed);
        match self.kind {
            Kind::Ready if one => {
                let mut all = vec![Button::Edit];
                if first.result.is_some() {
                    all.push(Button::CopyText);
                }
                if first.renamed {
                    all.push(Button::UndoName);
                }
                all
            }
            Kind::Ready => vec![Button::Open(Opens::History)],
            Kind::Beside if one => vec![Button::Edit, Button::ShowInFolder],
            Kind::Beside => vec![Button::ShowInFolder],
            Kind::Failed | Kind::NeedModel => vec![Button::Open(Opens::Work)],
            Kind::Background if failed => vec![Button::Open(Opens::Work)],
            Kind::Background if one && first.beside => vec![Button::Edit, Button::ShowInFolder],
            Kind::Background if one => vec![Button::Edit],
            Kind::Background if self.items.iter().all(|i| i.beside) => vec![Button::ShowInFolder],
            Kind::Background => vec![Button::Open(Opens::History)],
        }
    }

    fn words(&self) -> (String, String) {
        let count = self.items.len();
        let one = count == 1;
        let first = &self.items[0];
        let name = first.file.file_name().unwrap_or_default().to_string_lossy();
        let all_transcripts = self.items.iter().all(|i| i.transcript);
        let problem = first.problem.as_deref().map(|p| format!("{p}."));
        let (title, body) = match self.kind {
            Kind::Ready => {
                let title = match (all_transcripts, one) {
                    (true, true) => "Transcript ready".into(),
                    (true, false) => format!("{count} transcripts ready"),
                    (false, true) => "Text ready".into(),
                    (false, false) => format!("{count} files are ready"),
                };
                let body = match one {
                    true if first.renamed => format!("Now named “{name}”."),
                    true => name.into_owned(),
                    false => "They are in the history.".into(),
                };
                (title, body)
            }
            Kind::Beside => match one {
                true => ("Text saved beside the file".into(), name.into_owned()),
                false => (
                    "Text saved beside the files".into(),
                    format!("{count} files."),
                ),
            },
            Kind::Failed if one && first.transcript => (
                "The transcript failed".into(),
                format!("Your recording is safe. {}", problem.unwrap_or_default()),
            ),
            Kind::Failed if one => (
                "The file could not be read".into(),
                format!("{name}: {}", problem.unwrap_or_default()),
            ),
            Kind::Failed => (
                format!("{count} files failed"),
                "The files themselves are safe.".into(),
            ),
            Kind::Background => {
                let failed = self.items.iter().filter(|i| i.failed).count();
                let done = count - failed;
                let title = match () {
                    _ if done == 0 => "Background work failed",
                    _ if failed == 0 && self.items.iter().all(|i| i.beside) => {
                        "Text saved beside the file"
                    }
                    _ => "Background work is done",
                };
                let body = match (done, failed) {
                    (d, 0) => files(d, "done"),
                    (0, f) => files(f, "failed"),
                    (d, f) => format!("{} {}", files(d, "done"), files(f, "failed")),
                };
                (title.into(), body)
            }
            Kind::NeedModel => (
                "The speech model has to be downloaded first".into(),
                "The transcript waits. Your recording is safe.".into(),
            ),
        };
        (title, body.trim_end().to_owned())
    }

    pub fn panel(&self) -> PanelState {
        let (title, body) = self.words();
        let mut state = PanelState::notice(&title, body);
        let failed = self.items.iter().any(|i| i.failed);
        state.good = !failed && self.kind != Kind::NeedModel;
        // Good news goes by itself. What failed or needs an answer stays.
        state.closes_after = state.good.then_some(DONE_SHOWS);
        let button = |b: Button| match b {
            Button::Edit => (Icon::Edit, "Show in editor"),
            Button::Open(_) => (Icon::Edit, "Open"),
            Button::ShowInFolder => (Icon::ShowInFolder, "Show in folder"),
            Button::CopyText => (Icon::Copy, "Copy text"),
            Button::UndoName => (Icon::TryAgain, "Undo name"),
        };
        state.buttons = self
            .buttons()
            .into_iter()
            .map(button)
            .map(|(icon, label)| (icon, label.to_owned()))
            .collect();
        state
    }
}

impl From<Opens> for View {
    fn from(view: Opens) -> Self {
        match view {
            Opens::History => Self::History,
            Opens::Work => Self::Work,
        }
    }
}

fn files(count: usize, what: &str) -> String {
    match count {
        1 => format!("1 file {what}."),
        n => format!("{n} files {what}."),
    }
}
