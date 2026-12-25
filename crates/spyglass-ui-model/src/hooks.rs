//! Places where storage and saving plug in. All are optional: the programs hide what is missing.
use crate::selection::Source;
use spyglass_core::{job::JobContext, library::Saved, registry::Problem, Bitmap, Rect};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::SystemTime,
};

/// One finished capture. Cheap to clone.
#[derive(Clone, Debug)]
pub struct Capture {
    pub id: u64,
    /// Freed when the panel closes and the file exists. `CaptureStore::load` brings it back.
    pub image: Option<Arc<Bitmap>>,
    /// A small copy for the panel.
    pub thumbnail: Arc<Bitmap>,
    /// Where it was on the desktop.
    pub area: Rect,
    /// Window title and app name for file names, when a window was chosen.
    pub source: Source,
    pub taken: SystemTime,
    /// The file of the original, once it is saved.
    pub file: Option<PathBuf>,
}

impl Capture {
    pub fn size(&self) -> (u32, u32) {
        (self.area.width, self.area.height)
    }
}

/// Keeps the original of every capture. Runs off the UI thread, before anything else.
pub trait CaptureStore: Send + Sync {
    /// Writes the original and records it in the history. Returns the file, with a problem when it had to go elsewhere.
    fn save_original(&self, capture: &Capture, job: &JobContext) -> Result<Saved, Problem>;
    /// Reads an original back, to copy or pin it again after its pixels were freed.
    fn load(&self, file: &Path) -> Result<Bitmap, Problem>;
}

/// "Save as". Runs off the UI thread and may show the file dialog of the system.
pub trait SaveAs: Send + Sync {
    /// `None` when the user closed the dialog.
    fn save_as(&self, capture: &Capture, job: &JobContext) -> Result<Option<PathBuf>, Problem>;
}

/// The optional parts of the resident.
#[derive(Clone, Default)]
pub struct Extensions {
    pub store: Option<Arc<dyn CaptureStore>>,
    pub save_as: Option<Arc<dyn SaveAs>>,
}
