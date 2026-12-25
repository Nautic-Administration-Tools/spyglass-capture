//! "Save as": asks for a name and writes a copy of the capture. The original stays as it is.
//!
//! The file dialog of Windows leaves about 16 MB behind in the program that shows it. So this program
//! starts itself once more for the dialog alone, and that copy ends with the dialog.
use crate::store::format_of;
use anyhow::{bail, ensure, Context, Result};
use spyglass_core::{
    files,
    job::JobContext,
    naming,
    paths::Paths,
    registry::Problem,
    settings::{ImageFormat, Settings},
};
use spyglass_platform::SaveRequest;
use spyglass_render::codec;
use spyglass_ui_model::{
    backend::AskSavePath,
    flow::work,
    hooks::{Capture, CaptureStore, SaveAs},
};
use std::{
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{Arc, Mutex},
};

/// The argument that turns this program into the dialog.
pub const DIALOG: &str = "--save-dialog";

const KINDS: [(ImageFormat, &str); 3] = [
    (ImageFormat::Png, "PNG picture"),
    (ImageFormat::Jpeg, "JPEG picture"),
    (ImageFormat::WebP, "WebP picture"),
];

pub struct Saver {
    ask: AskSavePath,
    paths: Paths,
    settings: Arc<Mutex<Settings>>,
    store: Arc<dyn CaptureStore>,
}

impl Saver {
    pub fn new(
        ask: AskSavePath,
        paths: Paths,
        settings: Arc<Mutex<Settings>>,
        store: Arc<dyn CaptureStore>,
    ) -> Self {
        Self {
            ask,
            paths,
            settings,
            store,
        }
    }
}

impl SaveAs for Saver {
    fn save_as(&self, capture: &Capture, _job: &JobContext) -> Result<Option<PathBuf>, Problem> {
        let settings = self
            .settings
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let stem = capture.file.as_deref().and_then(Path::file_stem);
        let request = SaveRequest {
            title: "Save the capture as".into(),
            folder: self.paths.captures(settings.capture_folder.as_deref()),
            name: naming::safe_name(&stem.unwrap_or_default().to_string_lossy()),
            kinds: KINDS
                .iter()
                .map(|(format, label)| ((*label).into(), format.extension().into()))
                .collect(),
            kind: KINDS
                .iter()
                .position(|(f, _)| *f == settings.image_format)
                .unwrap_or(0),
        };
        let answer =
            (self.ask)(&request).map_err(|e| Problem::new(work::sentence(&e), format!("{e:#}")))?;
        let Some(path) = answer else {
            return Ok(None);
        };
        let (target, format) = with_format(&path);
        let image = work::pixels(capture, Some(&*self.store))
            .map_err(|why| Problem::new(why.clone(), why))?;
        let format = format_of(format, settings.advanced.jpeg_quality);
        let bytes = codec::encode(&image, format)?;
        let written = match target {
            Target::Agreed(path) => files::write_atomic(&path, &bytes).map(|()| path),
            Target::Longer(folder, stem) => files::write_new(&folder, &stem, "png", &bytes),
        };
        let path = written.map_err(|e| {
            let folder = path.parent().unwrap_or(&path).display();
            Problem::new(
                format!("The file could not be written in {folder}"),
                e.to_string(),
            )
        })?;
        Ok(Some(path))
    }
}

enum Target {
    /// The system asked before a file with this name is replaced.
    Agreed(PathBuf),
    /// Folder and stem of a name that nobody was asked about, so it must be a new file.
    Longer(PathBuf, String),
}

/// The ending of the name decides the format. Another ending gets `.png` added.
fn with_format(path: &Path) -> (Target, ImageFormat) {
    let ending = path
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase();
    match ending.as_str() {
        "png" => (Target::Agreed(path.into()), ImageFormat::Png),
        "jpg" | "jpeg" => (Target::Agreed(path.into()), ImageFormat::Jpeg),
        "webp" => (Target::Agreed(path.into()), ImageFormat::WebP),
        _ => {
            let folder = path.parent().unwrap_or(Path::new("")).to_owned();
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            (Target::Longer(folder, name.into_owned()), ImageFormat::Png)
        }
    }
}

type Message = (String, PathBuf, String, Vec<(String, String)>, usize);

/// Runs the dialog in a second copy of this program and waits for it.
pub fn ask_in_own_program(request: &SaveRequest) -> Result<Option<PathBuf>> {
    let failed = "The file dialog could not be opened";
    let program = std::env::current_exe().context(failed)?;
    let mut child = Command::new(program)
        .arg(DIALOG)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context(failed)?;
    spyglass_platform::allow_foreground(child.id());
    let r = request.clone();
    let message: Message = (r.title, r.folder, r.name, r.kinds, r.kind);
    let mut input = child.stdin.take().context(failed)?;
    input
        .write_all(&serde_json::to_vec(&message)?)
        .context(failed)?;
    // Closed, so the other side sees the end.
    drop(input);
    let output = child.wait_with_output().context(failed)?;
    ensure!(
        output.status.success(),
        "{failed}. {}",
        String::from_utf8_lossy(&output.stderr).trim()
    );
    serde_json::from_slice(&output.stdout).context(failed)
}

/// The other side: the question comes in as one line of JSON and the answer goes out the same way.
pub fn dialog() -> Result<()> {
    let _ = spyglass_platform::enable_high_dpi();
    let mut text = String::new();
    std::io::stdin().read_to_string(&mut text)?;
    let (title, folder, name, kinds, kind): Message = serde_json::from_str(&text)?;
    if kinds.is_empty() {
        bail!("No file type was given");
    }
    let request = SaveRequest {
        title,
        folder,
        name,
        kinds,
        kind,
    };
    let path = spyglass_platform::ask_save_path(&request)?;
    std::io::stdout().write_all(&serde_json::to_vec(&path)?)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use spyglass_core::{paths::Places, Bitmap, Rect};
    use spyglass_ui_model::{fakes::FakeStore, selection::Source};
    use std::time::SystemTime;

    fn capture(file: Option<PathBuf>) -> Capture {
        let mut image = Bitmap::new(8, 6);
        image.pixels_mut().fill(255);
        Capture {
            id: 1,
            thumbnail: Arc::new(image.clone()),
            image: Some(Arc::new(image)),
            area: Rect::new(0, 0, 8, 6),
            source: Source::Region,
            taken: SystemTime::now(),
            file,
        }
    }

    fn saver(folder: &Path, answer: Option<&str>) -> (Saver, Arc<Mutex<Vec<SaveRequest>>>) {
        let paths = Paths::choose(&Places {
            forced_data: Some(folder.join("data")),
            ..Places::default()
        });
        let asked = Arc::new(Mutex::new(Vec::new()));
        let (log, answer) = (asked.clone(), answer.map(|name| folder.join(name)));
        let ask: AskSavePath = Arc::new(move |request| {
            log.lock().unwrap().push(request.clone());
            Ok(answer.clone())
        });
        let store = Arc::new(FakeStore::default());
        (
            Saver::new(ask, paths.unwrap(), Arc::default(), store),
            asked,
        )
    }

    #[test]
    fn the_ending_decides_the_format_and_the_original_name_is_offered() {
        let folder = tempfile::tempdir().unwrap();
        let start = |name: &str| std::fs::read(folder.path().join(name)).unwrap()[..4].to_vec();
        for (name, written, first) in [
            ("a.png", "a.png", *b"\x89PNG"),
            ("a.webp", "a.webp", *b"RIFF"),
            ("a.JPG", "a.JPG", [0xff, 0xd8, 0xff, 0xe0]),
            ("berth 9.5", "berth 9.5.png", *b"\x89PNG"),
        ] {
            let (saver, asked) = saver(folder.path(), Some(name));
            let capture = capture(Some("captures/Approach.png".into()));
            let path = saver.save_as(&capture, &JobContext::default()).unwrap();
            assert_eq!(path, Some(folder.path().join(written)));
            assert_eq!(start(written), first, "{name}");
            let asked = asked.lock().unwrap();
            assert_eq!(
                (asked[0].name.as_str(), asked[0].kinds.len()),
                ("Approach", 3)
            );
        }
    }

    /// The dialog asked about "notes.gif", not about "notes.gif.png".
    #[test]
    fn a_name_that_got_an_ending_replaces_no_file() {
        let folder = tempfile::tempdir().unwrap();
        let old = folder.path().join("notes.gif.png");
        std::fs::write(&old, "of the user").unwrap();
        let (saver, _) = saver(folder.path(), Some("notes.gif"));
        let path = saver.save_as(&capture(None), &JobContext::default());
        let path = path.unwrap().unwrap();
        assert_eq!(std::fs::read(&old).unwrap(), b"of the user");
        assert_eq!(path, folder.path().join("notes.gif (2).png"));
        assert!(path.exists());
    }

    #[test]
    fn a_closed_dialog_writes_nothing_and_a_bad_folder_is_explained() {
        let folder = tempfile::tempdir().unwrap();
        let (closed, _) = saver(folder.path(), None);
        let job = JobContext::default();
        assert_eq!(closed.save_as(&capture(None), &job).unwrap(), None);
        assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 0);
        std::fs::write(folder.path().join("file"), "x").unwrap();
        let (blocked, _) = saver(folder.path(), Some("file/a.png"));
        let problem = blocked.save_as(&capture(None), &job).unwrap_err();
        assert!(problem.message.contains("could not be written"));
    }
}
