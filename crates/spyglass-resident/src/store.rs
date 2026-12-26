//! Saves captures with the settings of the user, and leaves a note for the history of the studio.
use spyglass_core::{
    ai::{self, settings::NewPictures, Want},
    audio::AudioSource,
    files,
    inbox::{Inbox, Kind, NewEntry},
    job::JobContext,
    library::{Library, Saved},
    log,
    memory::Memory,
    naming::{self, NameContext, Stamp},
    paths::Paths,
    recording::{AudioJob, Job, Transcript},
    registry::Problem,
    settings::{ImageFormat, Settings},
    Bitmap,
};
use spyglass_render::codec::{self, Format};
use spyglass_ui_model::{
    flow::VideoTarget,
    hooks::{Capture, CaptureStore},
    selection::Source,
};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

/// Older temporary files belong to no running program.
const LEFTOVER_AGE: Duration = Duration::from_secs(24 * 3600);

/// No capture takes this long to write, so a complete one was never named.
const RESCUE_AGE: Duration = Duration::from_secs(10 * 60);

pub struct Store {
    paths: Paths,
    library: Library,
    settings: Arc<Mutex<Settings>>,
    memory: Memory,
    utc_offset_minutes: Option<fn(i64) -> i32>,
}

impl Store {
    pub fn new(
        paths: Paths,
        settings: Settings,
        utc_offset_minutes: Option<fn(i64) -> i32>,
    ) -> Self {
        let library = Library::new(paths.edits(), paths.rescued_captures());
        Self {
            memory: Memory::open(paths.memory_file()),
            paths,
            library,
            settings: Arc::new(Mutex::new(settings)),
            utc_offset_minutes,
        }
    }

    /// The settings in use, also after `set_settings`.
    pub fn shared_settings(&self) -> Arc<Mutex<Settings>> {
        self.settings.clone()
    }

    pub fn memory(&self) -> &Memory {
        &self.memory
    }

    /// Removes what a crash left behind, on a thread of its own that ends afterwards.
    pub fn remove_leftovers(&self) {
        let settings = self.settings.lock().unwrap_or_else(|e| e.into_inner());
        let captures = self.paths.captures(settings.capture_folder.as_deref());
        let pattern = &settings.advanced.subfolder;
        let depth = naming::subfolder(pattern, &NameContext::default())
            .components()
            .count();
        let folders = [
            (self.paths.data().to_owned(), 0),
            (self.paths.inbox(), 0),
            (self.paths.edits(), 0),
            (self.paths.rescued_captures(), 0),
            (captures, depth),
        ];
        let inbox = Inbox::new(self.paths.inbox());
        let rescue = self.paths.rescued_captures();
        std::thread::spawn(move || {
            for (folder, depth) in [(&folders[4].0, depth), (&rescue, 0)] {
                for file in files::rescue_leftovers(folder, depth, RESCUE_AGE) {
                    log::note("A capture from before a forced stop was recovered", &[]);
                    if let Err(e) = inbox.leave(&recovered(file)) {
                        log::failed("Adding a capture to the history", e);
                    }
                }
            }
            for (folder, depth) in folders {
                files::remove_leftovers(&folder, depth, LEFTOVER_AGE);
            }
        });
    }

    pub fn set_settings(&self, settings: Settings) {
        *self.settings.lock().unwrap_or_else(|e| e.into_inner()) = settings;
    }
}

fn recovered(path: PathBuf) -> NewEntry {
    let written = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
    let since = written.and_then(|t| t.duration_since(UNIX_EPOCH).ok());
    let image = files::read(&path).ok().and_then(|b| codec::decode(&b).ok());
    NewEntry {
        time_ms: since.map_or(0, |d| d.as_millis() as i64),
        width: image.as_ref().map_or(0, Bitmap::width),
        height: image.as_ref().map_or(0, Bitmap::height),
        path,
        ..NewEntry::default()
    }
}

/// The encoder for a format of the settings, for speed rather than the smallest file.
pub fn format_of(format: ImageFormat, jpeg_quality: u8) -> Format {
    match format {
        ImageFormat::Png => Format::PngFast,
        ImageFormat::Jpeg => Format::Jpeg {
            quality: jpeg_quality,
        },
        ImageFormat::WebP => Format::WebP,
    }
}

impl Store {
    /// What the recorder needs for one video, named by the rules for pictures.
    pub fn video_job(&self, target: &VideoTarget, taken: SystemTime) -> Job {
        let settings = self
            .settings
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let time_ms = taken
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as i64);
        let advanced = &settings.advanced;
        let counts = [&advanced.file_name, &advanced.subfolder];
        let counter = match counts.iter().any(|p| naming::uses_counter(p)) {
            true => self.memory.next_number(),
            false => 0,
        };
        let names = NameContext {
            time: Stamp::from_unix_ms(time_ms, self.utc_offset_minutes.map_or(0, |f| f(time_ms))),
            window_title: target.window_title.clone(),
            app: target.app.clone(),
            width: target.area.width & !1,
            height: target.area.height & !1,
            counter,
        };
        let folder = self
            .paths
            .captures(settings.capture_folder.as_deref())
            .join(naming::subfolder(&advanced.subfolder, &names));
        let stem = naming::file_stem(&advanced.file_name, &names);
        Job {
            area: target.area,
            temporary: folder.join(format!("{stem}.recording-{time_ms}.mp4")),
            folder,
            stem,
            inbox: self.paths.inbox(),
            time_ms,
            app: target.app.clone(),
            window_title: target.window_title.clone(),
            sounds: settings.video_sounds.clone(),
            processor_only: !settings.video_on_graphics_card,
            options: settings.video.clone(),
            // Started during the countdown, and it records from `Go` on.
            wait: true,
            transcript: self.transcript(&settings, settings.ai.transcribe_video),
        }
    }
}

impl Store {
    /// What the recorder needs for one audio recording. It takes the name of the one app among
    /// the sources, and "Audio" otherwise.
    pub fn audio_job(&self, taken: SystemTime) -> AudioJob {
        let settings = self
            .settings
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let time_ms = taken
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as i64);
        let advanced = &settings.advanced;
        let counts = [&advanced.file_name, &advanced.subfolder];
        let counter = match counts.iter().any(|p| naming::uses_counter(p)) {
            true => self.memory.next_number(),
            false => 0,
        };
        let mut apps = settings.audio.sources.iter().filter_map(|s| match s {
            AudioSource::App { name, .. } => Some(name.clone()),
            _ => None,
        });
        let app = match (apps.next(), apps.next()) {
            (Some(name), None) => name,
            _ => "Audio".to_owned(),
        };
        let names = NameContext {
            time: Stamp::from_unix_ms(time_ms, self.utc_offset_minutes.map_or(0, |f| f(time_ms))),
            window_title: app.clone(),
            app,
            width: 0,
            height: 0,
            counter,
        };
        let folder = self
            .paths
            .captures(settings.capture_folder.as_deref())
            .join(naming::subfolder(&advanced.subfolder, &names));
        let stem = naming::file_stem(&advanced.file_name, &names);
        AudioJob {
            sources: settings.audio.sources.clone(),
            separate_files: settings.audio.separate_files,
            temporary: folder.join(format!("{stem}.recording-{time_ms}.m4a")),
            folder,
            stem,
            inbox: self.paths.inbox(),
            time_ms,
            transcript: self.transcript(&settings, settings.ai.transcribe_audio),
        }
    }
}

impl Store {
    fn transcript(&self, settings: &Settings, wanted: bool) -> Option<Transcript> {
        wanted.then(|| Transcript::from_settings(self.paths.ai(), &settings.ai))
    }

    /// What happens with every new picture, when the user asked for that.
    fn read_by_itself(&self, settings: &Settings, entry: &NewEntry) {
        let want = match settings.ai.new_pictures {
            NewPictures::Nothing => return,
            NewPictures::Text => vec![Want::Text],
            NewPictures::Everything => vec![Want::Text, Want::Describe],
        };
        let work = ai::Work {
            file: entry.path.clone(),
            want,
            asked: ai::Asked::Automatic,
            application: entry.app.clone(),
            time_ms: entry.time_ms,
            ..ai::Work::default()
        };
        match ai::Queue::new(self.paths.ai()).add(work) {
            Ok(_) => {
                if let Err(e) = spyglass_platform::work::start_ai_work() {
                    log::failed("Starting the work on a new picture", e);
                }
            }
            Err(e) => log::failed("Asking for the text of a new picture", e),
        }
    }
}

impl CaptureStore for Store {
    fn save_original(&self, capture: &Capture, _job: &JobContext) -> Result<Saved, Problem> {
        let settings = self
            .settings
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let image = capture.image.as_ref().ok_or_else(|| {
            Problem::new(
                "The capture is no longer in memory",
                "save after the pixels were freed",
            )
        })?;
        let format = format_of(settings.image_format, settings.advanced.jpeg_quality);
        let time_ms = capture
            .taken
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as i64);
        let (window_title, app) = match &capture.source {
            Source::Window { title, app } => (title.clone(), app.clone()),
            _ => Default::default(),
        };
        let (width, height) = (image.width(), image.height());
        let offset = self.utc_offset_minutes.map_or(0, |f| f(time_ms));
        let advanced = &settings.advanced;
        let counts = [&advanced.file_name, &advanced.subfolder];
        let counter = match counts.iter().any(|p| naming::uses_counter(p)) {
            true => self.memory.next_number(),
            false => 0,
        };
        let names = NameContext {
            time: Stamp::from_unix_ms(time_ms, offset),
            window_title: window_title.clone(),
            app: app.clone(),
            width,
            height,
            counter,
        };
        let folder = self
            .paths
            .captures(settings.capture_folder.as_deref())
            .join(naming::subfolder(&settings.advanced.subfolder, &names));
        let stem = naming::file_stem(&settings.advanced.file_name, &names);

        // WebP cannot hold very long images. A PNG of the same picture always works.
        let (bytes, format) = match codec::encode(image, format) {
            Ok(bytes) => (bytes, format),
            Err(_) if format != Format::PngFast => {
                (codec::encode(image, Format::PngFast)?, Format::PngFast)
            }
            Err(problem) => return Err(problem),
        };
        let saved = self
            .library
            .save_original(&folder, &stem, format.extension(), &bytes)?;
        let kind = Kind::Image;
        let entry = NewEntry {
            path: saved.path.clone(),
            time_ms,
            kind,
            width,
            height,
            app,
            window_title,
        };
        if let Err(e) = Inbox::new(self.paths.inbox()).leave(&entry) {
            // The capture itself is safe. Only the history will not list it.
            eprintln!("The capture could not be added to the history: {e}");
            log::failed("Adding a capture to the history", e);
        }
        self.read_by_itself(&settings, &entry);
        Ok(saved)
    }

    fn load(&self, file: &Path) -> Result<Bitmap, Problem> {
        let bytes = files::read(file).map_err(|e| {
            Problem::new(
                format!("The capture {} cannot be read", file.display()),
                e.to_string(),
            )
        })?;
        codec::decode(&bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use spyglass_core::{paths::Places, Rect};
    use spyglass_ui_model::flow::work::{pixels, shrink};
    use std::time::SystemTime;

    fn paths(folder: &Path) -> Paths {
        let places = Places {
            forced_data: Some(folder.join("data")),
            ..Places::default()
        };
        Paths::choose(&places).unwrap()
    }

    #[test]
    fn a_capture_from_before_a_forced_stop_reaches_the_history() {
        let folder = tempfile::tempdir().unwrap();
        let shots = folder.path().join("captures").join("2031-02");
        std::fs::create_dir_all(&shots).unwrap();
        let bytes = codec::encode(&Bitmap::new(30, 20), Format::PngFast).unwrap();
        let old = shots.join(".spyglass-9-0.tmp");
        std::fs::write(&old, bytes).unwrap();
        let file = std::fs::File::options().write(true).open(&old).unwrap();
        file.set_modified(SystemTime::now() - 2 * RESCUE_AGE)
            .unwrap();
        drop(file);
        let settings = Settings {
            capture_folder: Some(folder.path().join("captures")),
            ..Settings::default()
        };
        Store::new(paths(folder.path()), settings, None).remove_leftovers();
        let inbox = Inbox::new(paths(folder.path()).inbox());
        let end = std::time::Instant::now() + Duration::from_secs(20);
        while inbox.waiting().is_empty() {
            assert!(std::time::Instant::now() < end, "not recovered");
            std::thread::sleep(Duration::from_millis(20));
        }
        let note = &inbox.waiting()[0].1;
        assert_eq!((note.width, note.height), (30, 20));
        assert!(note.path.exists() && note.path.starts_with(&shots) && note.time_ms > 0);
    }

    #[test]
    fn a_capture_gets_a_file_a_name_and_a_note() {
        let folder = tempfile::tempdir().unwrap();
        let settings = Settings {
            capture_folder: Some(folder.path().join("captures")),
            ..Settings::default()
        };
        let store = Store::new(paths(folder.path()), settings, Some(|_| 60));
        let mut image = Bitmap::new(40, 30);
        image.pixels_mut().fill(200);
        image
            .pixels_mut()
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .for_each(|p| p[3] = 255);
        let mut capture = Capture {
            id: 1,
            thumbnail: Arc::new(shrink(&image, 10, 10)),
            image: Some(Arc::new(image.clone())),
            area: Rect::new(0, 0, 40, 30),
            source: Source::Window {
                title: "Arrival notes".into(),
                app: "notes".into(),
            },
            // 1 February 2026, 23:30 UTC: the next day at UTC+1.
            taken: SystemTime::UNIX_EPOCH + Duration::from_secs(1_769_988_600),
            file: None,
        };
        let saved = store
            .save_original(&capture, &JobContext::default())
            .unwrap();
        assert!(saved.problem.is_none());
        assert!(saved.path.starts_with(folder.path().join("captures")));
        assert!(
            saved.path.ends_with("26-02/26-02-02 00.30.00 notes.png")
                || saved
                    .path
                    .ends_with("2026-02/2026-02-02 00.30.00 notes.png"),
            "{:?}",
            saved.path
        );
        let notes = Inbox::new(paths(folder.path()).inbox()).waiting();
        assert_eq!((notes.len(), notes[0].1.width), (1, 40));
        assert_eq!(notes[0].1.path, saved.path);
        let mut settings = store.settings.lock().unwrap().clone();
        settings.advanced.file_name = "berth %i{3}".into();
        store.set_settings(settings);
        for name in ["berth 001.png", "berth 002.png"] {
            let saved = store.save_original(&capture, &JobContext::default());
            assert_eq!(saved.unwrap().path.file_name().unwrap(), name);
        }
        capture.image = None;
        capture.file = Some(saved.path);
        assert_eq!(*pixels(&capture, Some(&store)).unwrap(), image);
    }
}
