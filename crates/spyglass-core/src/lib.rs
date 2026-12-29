//! Portable model of Spyglass Capture. No GUI and no operating-system calls.
pub mod ai;
pub mod audio;
pub mod bitmap;
pub mod document;
pub mod files;
pub mod geometry;
#[cfg(feature = "history")]
pub mod history;
pub mod inbox;
pub mod job;
pub mod keyboard;
pub mod library;
pub mod log;
pub mod memory;
pub mod mp4;
pub mod naming;
pub mod paths;
pub mod recording;
pub mod registry;
pub mod release;
pub mod settings;
pub mod sound;
pub mod tidy;
pub mod video;
pub use bitmap::Bitmap;
pub use geometry::{Point, Rect};
