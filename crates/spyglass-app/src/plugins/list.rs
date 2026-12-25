//! What the page tells about each installed plugin.
use crate::{fields::Keys, services::Services};
use spyglass_core::registry::{Problem, SettingSpec, Values};
use spyglass_share::manifest::Version;

#[derive(Clone)]
pub struct Item {
    pub id: String,
    pub name: String,
    publisher: String,
    version: Version,
    pub previous: Option<Version>,
    pub enabled: bool,
    /// The servers and effects, from the file itself.
    pub does: Vec<String>,
    pub settings: Vec<SettingSpec>,
    pub values: Values,
    pub keys: Keys,
    pub problem: Option<String>,
}

impl Item {
    pub fn about(&self) -> String {
        let from = match self.publisher.trim() {
            "" => String::new(),
            publisher => format!("From {publisher} (not verified)  ·  "),
        };
        format!("{from}Version {}", self.version)
    }
}

/// Reads the disk and the password store, so call it on a job.
pub fn read(services: &Services) -> Result<Vec<Item>, Problem> {
    let tools = services.tools();
    let mut items = Vec::new();
    for info in services.plugins.list()? {
        let known = tools.problems.iter().find(|p| p.plugin == info.id);
        let mut item = Item {
            name: info.id.clone(),
            publisher: String::new(),
            version: info.version,
            previous: info.previous,
            enabled: info.enabled,
            does: Vec::new(),
            settings: Vec::new(),
            values: Values::new(),
            keys: Keys::default(),
            problem: known.map(|p| p.problem.message.clone()),
            id: info.id,
        };
        match services.plugins.manifest(&item.id) {
            Ok(manifest) => {
                item.name = manifest.name.clone();
                item.publisher = manifest.publisher.clone();
                let mut hosts: Vec<_> = manifest
                    .destinations
                    .iter()
                    .map(|d| d.server.host.clone())
                    .collect();
                hosts.sort();
                hosts.dedup();
                if !hosts.is_empty() {
                    item.does.push(format!("Shares to {}", hosts.join(", ")));
                }
                let effects: Vec<_> = manifest.effects.iter().map(|e| e.label.clone()).collect();
                if !effects.is_empty() {
                    item.does.push(format!("Effects: {}", effects.join(", ")));
                }
                for key in manifest.secrets() {
                    if services.secrets.get(&item.id, &key.id)?.is_some() {
                        item.keys.stored.insert(key.id.clone());
                    }
                }
                item.settings = manifest.settings.clone();
            }
            Err(problem) => item.problem = Some(problem.message),
        }
        match services.plugins.settings(&item.id) {
            Ok(values) => item.values = values,
            Err(problem) => item.problem = Some(problem.message),
        }
        items.push(item);
    }
    items.sort_by_key(|item| item.name.to_lowercase());
    Ok(items)
}
