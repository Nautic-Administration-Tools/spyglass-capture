//! One registry for built-in features and plugins. Menus, presets and settings read only this.
use crate::{job::JobContext, Bitmap};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, sync::Arc};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Origin {
    BuiltIn,
    Plugin { id: String, publisher: String },
}

/// Settings are declared, and the app draws them. Plugins never supply GUI code.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum SettingKind {
    Text {
        default: String,
    },
    Secret,
    Toggle {
        default: bool,
    },
    Choice {
        options: Vec<String>,
        default: String,
    },
    Slider {
        min: f64,
        max: f64,
        default: f64,
    },
    Color {
        default: [u8; 4],
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SettingSpec {
    pub id: String,
    pub label: String,
    #[serde(flatten)]
    pub kind: SettingKind,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Value {
    Toggle(bool),
    Number(f64),
    Text(String),
    Color([u8; 4]),
}
pub type Values = BTreeMap<String, Value>;

#[derive(Clone, Debug, PartialEq)]
pub struct Descriptor {
    /// `builtin.blur` or `com.example.warm-tint/warm`.
    pub id: String,
    pub label: String,
    pub settings: Vec<SettingSpec>,
    pub origin: Origin,
}

/// `message` is for the user. `detail` goes to the log and never holds secrets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    pub message: String,
    pub detail: String,
}

impl Problem {
    pub fn new(message: impl Into<String>, detail: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            detail: detail.into(),
        }
    }
}
impl std::fmt::Display for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}
impl std::error::Error for Problem {}

pub trait ImageEffect: Send + Sync {
    fn descriptor(&self) -> &Descriptor;
    /// Returns a new image, so a failed effect never leaves a half-changed one.
    fn apply(&self, input: &Bitmap, values: &Values, job: &JobContext) -> Result<Bitmap, Problem>;
}

/// An encoded file ready to share.
#[derive(Clone, Debug)]
pub struct Export {
    pub file_name: String,
    pub media_type: String,
    pub bytes: Arc<[u8]>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shared {
    /// A web address, or a path for a folder destination.
    pub link: Option<String>,
    pub delete_link: Option<String>,
}

/// Shown before the first use of a destination.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Disclosure {
    /// The real host from the address, or the folder. Never a name the plugin chose.
    pub target: String,
    pub audience: String,
    /// False for a local folder, which needs no consent.
    pub leaves_computer: bool,
}

pub trait Destination: Send + Sync {
    fn descriptor(&self) -> &Descriptor;
    fn accepts(&self, media_type: &str) -> bool;
    fn disclosure(&self, values: &Values) -> Disclosure;
    fn send(&self, item: &Export, values: &Values, job: &JobContext) -> Result<Shared, Problem>;
}

#[derive(Default, Clone)]
pub struct Registry {
    effects: Vec<Arc<dyn ImageEffect>>,
    destinations: Vec<Arc<dyn Destination>>,
}

impl Registry {
    /// Refuses a second item with the same id.
    pub fn add_effect(&mut self, item: Arc<dyn ImageEffect>) -> Result<(), Problem> {
        if self.effect(&item.descriptor().id).is_some() {
            return Err(duplicate(&item.descriptor().id));
        }
        self.effects.push(item);
        Ok(())
    }
    pub fn add_destination(&mut self, item: Arc<dyn Destination>) -> Result<(), Problem> {
        if self.destination(&item.descriptor().id).is_some() {
            return Err(duplicate(&item.descriptor().id));
        }
        self.destinations.push(item);
        Ok(())
    }
    pub fn effect(&self, id: &str) -> Option<&Arc<dyn ImageEffect>> {
        self.effects.iter().find(|e| e.descriptor().id == id)
    }
    pub fn destination(&self, id: &str) -> Option<&Arc<dyn Destination>> {
        self.destinations.iter().find(|d| d.descriptor().id == id)
    }
    pub fn effects(&self) -> &[Arc<dyn ImageEffect>] {
        &self.effects
    }
    pub fn destinations(&self) -> &[Arc<dyn Destination>] {
        &self.destinations
    }
}

fn duplicate(id: &str) -> Problem {
    Problem::new(
        "This plugin is already installed",
        format!("duplicate id {id}"),
    )
}
