//! Hands the effects of installed plugins to the program that runs them.
use super::{hash, Plugins, WASM};
use spyglass_core::registry::Problem;
use spyglass_plugin_client::{EffectInfo, Plugin, WasmSource};
use std::{fs, io, sync::Arc};

impl Plugins {
    /// The image effects of every enabled plugin, and the plugins that could not be loaded.
    pub(crate) fn effects(&self) -> (Vec<Plugin>, Vec<(String, Problem)>) {
        let (mut found, mut problems) = (Vec::new(), Vec::new());
        let state = match self.state() {
            Ok(state) => state,
            Err(e) => return (found, vec![(String::new(), e)]),
        };
        for (id, plugin) in state.plugins.into_iter().filter(|(_, p)| p.enabled) {
            let release = plugin.current;
            let Some(expected) = release.files.get(WASM).cloned() else {
                continue;
            };
            let manifest = match self.load(&id, &release) {
                Ok(manifest) => manifest,
                Err(e) => {
                    problems.push((id, e));
                    continue;
                }
            };
            let path = self.release_folder(&id, release.version).join(WASM);
            // Read again at each use: an unused plugin costs no memory, and a changed file never
            // runs.
            let wasm: WasmSource = Arc::new(move || {
                let bytes = fs::read(&path)?;
                match hash(&bytes) == expected {
                    true => Ok(bytes),
                    false => Err(io::ErrorKind::InvalidData.into()),
                }
            });
            let effects = manifest.effects.into_iter().map(|effect| EffectInfo {
                id: effect.id,
                label: effect.label,
                parallel: effect.parallel,
            });
            found.push(Plugin {
                id,
                name: manifest.name,
                publisher: manifest.publisher,
                settings: manifest.settings,
                effects: effects.collect(),
                wasm,
            });
        }
        (found, problems)
    }
}
