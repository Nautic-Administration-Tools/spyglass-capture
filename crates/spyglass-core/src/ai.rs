//! Reading, describing and transcribing on this computer: what is asked, what comes out and where
//! it is kept. The studio, the tray program and `spyglass-ai` share these types. No engine is known
//! here. See `docs/ai-plan.md`.
pub mod job;
pub mod output;
pub mod parts;
pub mod result;
#[cfg(feature = "rules")]
pub mod rules;
pub mod settings;
pub mod store;
pub mod voices;

pub use job::{Asked, Job, Need, Progress, State, Status, Want, Work};
pub use output::{Format, Subtitles};
pub use parts::Part;
pub use result::{Block, Machine, Page, PageSource, Result as Reading, Segment, Shown};
pub use settings::{AgentRights, AiSettings, Online, OnlineService, SpeechModel, Speed, TextLevel};
pub use store::{Queue, ResultStore};
pub use voices::{NamedBy, People, Voice, VoiceStore};

/// The program that does the work, beside the others.
pub const PROGRAM: &str = "spyglass-ai";
/// Its command that clears the history of captures whose files were deleted.
pub const TIDY: &str = "tidy";
/// Its commands. `work` runs the queue and ends; `scan FOLDER` looks for new files.
pub const WORK: &str = "work";
pub const SCAN: &str = "scan";
