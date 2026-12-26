//! The part of Spyglass that is always in memory: tray, capture keys, overlay and next-step panel.
//! It draws with tiny-skia and has no GUI toolkit. Windows, pictures and fonts exist only during
//! a capture. Larger windows belong to the studio, a program of its own.
mod access;
pub mod app;
mod audio_view;
pub mod backend;
mod blit;
mod cameras;
pub mod canvas;
mod countdown;
pub mod demo;
pub mod measure;
mod overlay;
mod panel;
mod pins;
mod recorder;
mod recording_view;
pub mod save_as;
mod screen;
pub mod session;
pub mod setup;
pub mod store;
pub mod text;
mod tray;
mod video_setup;
mod widgets;
