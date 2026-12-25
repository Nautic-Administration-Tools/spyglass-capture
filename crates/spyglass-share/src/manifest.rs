//! `plugin.toml` version 1. Anything unknown is an error, so a plugin never half works.
mod check;
mod read;

use crate::{
    address::Server,
    template::{Part, Template},
};
use serde::{Deserialize, Serialize};
use spyglass_core::registry::{Problem, SettingKind, SettingSpec};
use std::fmt;

pub const MANIFEST_VERSION: i64 = 1;
/// The highest plugin interface that this program offers.
pub const HOST_API: (u32, u32) = (1, 0);
/// The same for a plugin with image effects. Their interface is not final yet, so it stays below
/// 1.0, and a plugin that asks for more needs a newer Spyglass.
pub const EFFECT_API: (u32, u32) = (0, 1);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Version(pub u32, pub u32, pub u32);

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}
impl From<Version> for String {
    fn from(version: Version) -> Self {
        version.to_string()
    }
}
impl TryFrom<String> for Version {
    type Error = String;
    fn try_from(text: String) -> Result<Self, String> {
        let numbers = numbers(&text).filter(|n| n.len() == 3);
        let numbers = numbers.ok_or("must be three numbers, such as 1.2.0")?;
        Ok(Self(numbers[0], numbers[1], numbers[2]))
    }
}

/// Plain numbers only: the version becomes a folder name.
fn numbers(text: &str) -> Option<Vec<u32>> {
    text.split('.')
        .map(|part| {
            let plain = part.bytes().all(|b| b.is_ascii_digit());
            let short = part == "0" || !part.starts_with('0');
            (plain && short).then(|| part.parse().ok()).flatten()
        })
        .collect()
}

/// Who can see an upload, as stated by the author.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Visibility {
    Public,
    AnyoneWithLink,
    Private,
    Unknown,
}

impl Visibility {
    pub fn sentence(self) -> &'static str {
        match self {
            Self::Public => "Anyone can find and see what you upload",
            Self::AnyoneWithLink => "Anyone with the link can see what you upload",
            Self::Private => "Only people with access to that server can see what you upload",
            Self::Unknown => "It is not known who can see what you upload",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Method {
    Post,
    Put,
    Patch,
}

#[derive(Clone, Debug)]
pub(crate) enum JsonTemplate {
    Text(Template),
    Fixed(serde_json::Value),
    List(Vec<JsonTemplate>),
    Object(Vec<(String, JsonTemplate)>),
}

pub(crate) type Fields = Vec<(String, Template)>;

#[derive(Clone, Debug)]
pub(crate) enum BodySpec {
    Multipart {
        file_field: Option<String>,
        fields: Fields,
    },
    Form(Fields),
    Json(JsonTemplate),
    Binary,
}

#[derive(Clone, Debug)]
pub(crate) struct RequestSpec {
    pub method: Method,
    pub url: Template,
    pub headers: Fields,
    pub body: BodySpec,
}

#[derive(Clone, Debug)]
pub(crate) struct ResponseSpec {
    pub link: Template,
    pub delete_link: Option<Template>,
    pub error: Option<Template>,
}

#[derive(Clone, Debug)]
pub struct DestinationSpec {
    pub id: String,
    pub label: Option<String>,
    pub accepts: Vec<String>,
    pub visibility: Visibility,
    /// From the address in the request, never from a name the author chose.
    pub server: Server,
    pub(crate) request: RequestSpec,
    pub(crate) response: ResponseSpec,
}

impl DestinationSpec {
    pub(crate) fn uses_secret(&self, id: &str) -> bool {
        let wanted = |part: &Part| matches!(part, Part::Secret(found) if found == id);
        let request = &self.request;
        let mut all = request.body.templates();
        all.push(&request.url);
        all.extend(request.headers.iter().map(|(_, t)| t));
        all.iter().any(|t| t.contains(wanted))
    }

    pub fn accepts(&self, media_type: &str) -> bool {
        let plain = media_type
            .split(';')
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        self.accepts.iter().any(|pattern| {
            pattern == "*/*"
                || *pattern == plain
                || pattern
                    .strip_suffix('*')
                    .is_some_and(|group| plain.starts_with(group))
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EffectSpec {
    pub id: String,
    pub label: String,
    /// The author states that separate parts of an image can be handled at the same time.
    pub parallel: bool,
}

#[derive(Clone, Debug)]
pub struct Manifest {
    /// Permanent, in reverse domain order.
    pub id: String,
    pub name: String,
    pub version: Version,
    pub api: (u32, u32),
    pub publisher: String,
    pub description: String,
    pub wasm: bool,
    pub destinations: Vec<DestinationSpec>,
    pub effects: Vec<EffectSpec>,
    pub settings: Vec<SettingSpec>,
}

impl Manifest {
    pub fn parse(source: &str) -> Result<Self, Problem> {
        read::manifest(source)
    }

    /// A reason why this version of Spyglass cannot run a plugin that is otherwise correct.
    pub fn needs_newer_version(&self) -> Option<Problem> {
        let offered = match self.effects.is_empty() {
            true => HOST_API,
            false => EFFECT_API,
        };
        let (major, minor) = self.api;
        (self.api > offered).then(|| newer(format!("{} asks for api {major}.{minor}", self.id)))
    }

    pub fn secrets(&self) -> impl Iterator<Item = &SettingSpec> {
        self.settings
            .iter()
            .filter(|s| s.kind == SettingKind::Secret)
    }
}

pub(crate) fn newer(detail: impl Into<String>) -> Problem {
    Problem::new("This plugin needs a newer version of Spyglass", detail)
}

pub(crate) fn is_plugin_id(id: &str) -> bool {
    let labels: Vec<&str> = id.split('.').collect();
    id.len() <= 100
        && labels.len() >= 2
        // The id becomes a folder name, and Windows reserves names such as con.example.
        && !crate::text::is_reserved_name(id)
        && labels.iter().all(|l| {
            !l.is_empty()
                && !l.starts_with('-')
                && !l.ends_with('-')
                && l.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
}

pub(crate) fn is_item_id(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"-_".contains(&b))
}
