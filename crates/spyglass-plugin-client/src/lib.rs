//! Runs image effects from plugins in `spyglass-plugin-worker` and offers them as ordinary
//! [`ImageEffect`](spyglass_core::registry::ImageEffect)s.
//!
//! The worker starts with the first request, never earlier, and ends itself when it has no work.
//! This crate does not contain the WebAssembly engine.
mod confine;
mod failure;
mod plugin;
pub mod protocol;
mod worker;

pub use failure::{Failure, FailureKind};
pub use plugin::{EffectInfo, LoadedPlugin, Plugin, PluginEffect, WasmSource};
pub use worker::{PluginHost, WorkerConfig};
