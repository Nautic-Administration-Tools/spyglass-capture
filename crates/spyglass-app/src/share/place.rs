//! One destination with everything that a send needs.
use crate::{fields::Keys, plugins::is_key, services::Services};
use spyglass_core::registry::{
    Destination, Disclosure, Origin, Problem, SettingKind, SettingSpec, Value, Values,
};
use spyglass_share::folder::{FOLDER_ID, FOLDER_SETTING};
use std::{path::Path, sync::Arc};

#[derive(Clone)]
pub struct Place {
    pub destination: Arc<dyn Destination>,
    pub values: Values,
    pub keys: Keys,
}

impl Place {
    pub fn id(&self) -> &str {
        &self.destination.descriptor().id
    }
    pub fn label(&self) -> &str {
        &self.destination.descriptor().label
    }
    pub fn plugin(&self) -> Option<&str> {
        match &self.destination.descriptor().origin {
            Origin::Plugin { id, .. } => Some(id),
            Origin::BuiltIn => None,
        }
    }
    pub fn is_folder(&self) -> bool {
        self.id() == FOLDER_ID
    }
    pub fn folder(&self) -> Option<&str> {
        match self.values.get(FOLDER_SETTING) {
            Some(Value::Text(path)) if self.is_folder() && !path.trim().is_empty() => Some(path),
            _ => None,
        }
    }
    pub fn disclosure(&self) -> Disclosure {
        self.destination.disclosure(&self.values)
    }
    pub fn settings(&self) -> &[SettingSpec] {
        &self.destination.descriptor().settings
    }

    /// What the user must do first.
    pub fn missing(&self) -> Option<String> {
        if self.is_folder() {
            let empty = self.folder().is_none();
            return empty.then(|| "Choose a folder first.".into());
        }
        let key = self
            .settings()
            .iter()
            .find(|s| s.kind == SettingKind::Secret && !self.keys.stored.contains(&s.id));
        key.map(|key| format!("Fill in “{}” first.", key.label))
    }
}

pub fn find(services: &Services, id: &str) -> Result<Arc<dyn Destination>, Problem> {
    let tools = services.tools();
    tools.registry.destination(id).cloned().ok_or_else(|| {
        Problem::new(
            "This destination is not available now. Its plugin was turned off or removed. Choose another destination.",
            format!("no destination {id}"),
        )
    })
}

/// Reads the disk and the password store, so call it on a job.
pub fn read(services: &Services, id: &str) -> Result<Place, Problem> {
    let destination = find(services, id)?;
    let mut place = Place {
        destination,
        values: Values::new(),
        keys: Keys::default(),
    };
    match place.plugin().map(str::to_owned) {
        None => place.values = services.share_memory.values(id),
        Some(plugin) => {
            place.values = services.plugins.settings(&plugin)?;
            let keys: Vec<_> = place.settings().iter().filter(|s| is_key(s)).collect();
            let mut stored = Vec::new();
            for key in keys {
                if services.secrets.get(&plugin, &key.id)?.is_some() {
                    stored.push(key.id.clone());
                }
            }
            place.keys.stored.extend(stored);
        }
    }
    Ok(place)
}

/// Destinations that can be offered: the folder only when one was chosen.
pub fn all(services: &Services) -> Vec<(String, String)> {
    let has_folder = has_folder(services);
    let tools = services.tools();
    let all = tools.registry.destinations().iter().map(|d| d.descriptor());
    all.filter(|d| d.id != FOLDER_ID || has_folder)
        .map(|d| (d.id.clone(), d.label.clone()))
        .collect()
}

fn has_folder(services: &Services) -> bool {
    let values = services.share_memory.values(FOLDER_ID);
    matches!(values.get(FOLDER_SETTING), Some(Value::Text(path)) if !path.trim().is_empty())
}

/// The one from the settings, else the last one used, else the only one.
pub fn first(services: &Services) -> Option<String> {
    let all = all(services);
    let known = |id: &String| all.iter().any(|(known, _)| known == id);
    services
        .settings
        .get()
        .default_destination
        .filter(known)
        .or_else(|| services.share_memory.last().filter(known))
        .or_else(|| (all.len() == 1).then(|| all[0].0.clone()))
}

pub fn of_plugin(services: &Services, plugin: &str) -> Option<String> {
    let tools = services.tools();
    let all = tools.registry.destinations().iter().map(|d| d.descriptor());
    all.into_iter()
        .find(|d| matches!(&d.origin, Origin::Plugin { id, .. } if id == plugin))
        .map(|d| d.id.clone())
}

pub fn set_folder(services: &Services, folder: &Path) -> Result<String, Problem> {
    let path = folder.to_string_lossy().into_owned();
    let values = Values::from([(FOLDER_SETTING.to_owned(), Value::Text(path))]);
    services.share_memory.set_values(FOLDER_ID, values)?;
    Ok(FOLDER_ID.into())
}
