//! Destinations and plugin packages. Nothing is sent without a call to `Destination::send`.
//!
//! Spyglass ships no destination for a public web host; see `register`.
mod address;
pub mod folder;
pub mod http;
pub mod manifest;
pub mod package;
mod secret;
pub mod sxcu;
mod template;
mod text;

pub use address::{Approval, Server};
pub use secret::{Secret, SecretStore};

use spyglass_core::registry::{Problem, Registry};
use spyglass_plugin_client::{LoadedPlugin, PluginHost};
use std::sync::Arc;

/// A plugin that is installed and enabled but cannot be used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadProblem {
    /// Empty when the list of plugins itself cannot be read.
    pub plugin: String,
    pub problem: Problem,
}

/// Adds the built-in destinations and those of enabled plugins. It uses no network.
/// Pass `None` for `plugins` to start without plugins. After a change to a plugin, build a
/// new registry: one bad plugin never blocks the others.
pub fn register(
    registry: &mut Registry,
    plugins: Option<&package::Plugins>,
    secrets: Arc<dyn SecretStore>,
    options: &http::HttpOptions,
) -> Vec<LoadProblem> {
    let mut problems = Vec::new();
    if let Err(problem) = registry.add_destination(Arc::new(folder::FolderDestination::default())) {
        problems.push(LoadProblem {
            plugin: folder::FOLDER_ID.into(),
            problem,
        });
    }
    let Some(plugins) = plugins else {
        return problems;
    };
    let (destinations, failed) = plugins.destinations(&secrets, options);
    problems.extend(
        failed
            .into_iter()
            .map(|(plugin, problem)| LoadProblem { plugin, problem }),
    );
    for destination in destinations {
        let id = destination.plugin().to_string();
        if let Err(problem) = registry.add_destination(Arc::new(destination)) {
            problems.push(LoadProblem {
                plugin: id,
                problem,
            });
        }
    }
    problems
}

/// Adds the image effects of enabled plugins. It starts no worker. Keep the returned plugins to
/// see whether one is paused. A damaged plugin that has destinations too is reported by both
/// functions.
pub fn register_effects(
    registry: &mut Registry,
    plugins: &package::Plugins,
    host: &PluginHost,
) -> (Vec<LoadedPlugin>, Vec<LoadProblem>) {
    let (found, failed) = plugins.effects();
    let mut problems: Vec<_> = failed
        .into_iter()
        .map(|(plugin, problem)| LoadProblem { plugin, problem })
        .collect();
    let mut loaded = Vec::new();
    for plugin in found {
        let id = plugin.id.clone();
        let plugin = host.load(plugin);
        match plugin.register(registry) {
            Ok(()) => loaded.push(plugin),
            Err(problem) => problems.push(LoadProblem {
                plugin: id,
                problem,
            }),
        }
    }
    (loaded, problems)
}
