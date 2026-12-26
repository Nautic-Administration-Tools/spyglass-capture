//! What was read, described or heard in one file. The words of the machine and the corrections of
//! the user are kept side by side, so neither is ever lost.
use super::voices::Voice;
use crate::inbox::NewEntry;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::PathBuf};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase", tag = "kind")]
pub enum Block {
    /// Level 1 to 6.
    Heading {
        level: u8,
        text: String,
    },
    Text {
        text: String,
    },
    List {
        items: Vec<String>,
    },
    /// The first row is the head when `head` is true. Every row has the same number of cells.
    Table {
        head: bool,
        rows: Vec<Vec<String>>,
    },
}

impl Block {
    pub fn plain(&self) -> String {
        match self {
            Self::Heading { text, .. } | Self::Text { text } => text.clone(),
            Self::List { items } => items.join("\n"),
            Self::Table { rows, .. } => {
                let rows: Vec<_> = rows.iter().map(|row| row.join("\t")).collect();
                rows.join("\n")
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PageSource {
    /// The text that was in the file.
    File,
    #[default]
    Quick,
    Careful,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Page {
    /// Counted from 1.
    pub number: u32,
    pub source: PageSource,
    pub blocks: Vec<Block>,
    /// Why somebody should look at it: one sentence. `None`: nothing strange.
    pub check: Option<String>,
}

impl Page {
    pub fn plain(&self) -> String {
        let blocks: Vec<_> = self.blocks.iter().map(Block::plain).collect();
        blocks.join("\n\n")
    }
}

/// Something that was said.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Segment {
    pub from_ms: u64,
    pub to_ms: u64,
    /// The name of who speaks, or of the source when each source was recorded on its own. Empty
    /// when nobody knows, or when there is only one.
    pub speaker: String,
    pub text: String,
}

/// A value that the rules of a folder asked for.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Field {
    pub name: String,
    /// Null when it is not in the file.
    pub value: serde_json::Value,
}

/// What can be shown, searched, corrected and written to a file.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Shown {
    pub title: String,
    pub category: String,
    pub application: String,
    pub description: String,
    /// Lower case, without doubles.
    pub tags: Vec<String>,
    /// Two letters, or empty.
    pub language: String,
    pub pages: Vec<Page>,
    pub segments: Vec<Segment>,
    pub fields: Vec<Field>,
}

impl Shown {
    /// All words, for search, copying and naming.
    pub fn plain(&self) -> String {
        let pages = self.pages.iter().map(Page::plain);
        let said = self.segments.iter().map(|s| match s.speaker.is_empty() {
            true => s.text.clone(),
            false => format!("{}: {}", s.speaker, s.text),
        });
        let all: Vec<_> = pages.chain(said).filter(|t| !t.is_empty()).collect();
        all.join("\n\n")
    }

    /// The lines of the machine and those with corrections.
    pub fn segments_of(result: &mut Result) -> impl Iterator<Item = &mut Segment> {
        let both = std::iter::once(&mut result.found).chain(&mut result.corrected);
        both.flat_map(|shown| &mut shown.segments)
    }

    pub fn tidy_tags(&mut self) {
        let mut tidy: Vec<String> = Vec::new();
        for tag in std::mem::take(&mut self.tags) {
            let tag = tag.trim().trim_start_matches('#').to_lowercase();
            if !tag.is_empty() && !tidy.contains(&tag) {
                tidy.push(tag);
            }
        }
        self.tags = tidy;
    }
}

/// Which engine did it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Machine {
    /// Names with versions, such as "Parakeet TDT 0.6B v3".
    pub engines: Vec<String>,
    /// Milliseconds since 1970, UTC.
    pub time_ms: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Result {
    pub version: u32,
    /// Also the name of its file.
    pub id: String,
    /// Goes up with each change.
    pub revision: u64,
    pub original: PathBuf,
    pub sha256: String,
    pub made: Machine,
    /// As the machines gave it.
    pub found: Shown,
    /// With the corrections of the user. `None`: nothing was corrected.
    pub corrected: Option<Shown>,
    /// Who speaks, in the order of starting. Empty: nobody listened for that. Never exported.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub voices: Vec<Voice>,
    /// The user said that it is right.
    pub reviewed: bool,
    /// Why somebody should look at it: one sentence each.
    pub checks: Vec<String>,
    /// Files that were written for other programs.
    pub outputs: Vec<PathBuf>,
    /// How each of them was left, so a file that somebody changed since then is not replaced.
    pub written: BTreeMap<String, String>,
    /// The name of the original before Spyglass gave it a better one.
    pub earlier_name: Option<PathBuf>,
    /// The capture that this is left of: the user deleted the sound and kept the transcript.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kept: Option<NewEntry>,
}

pub const VERSION: u32 = 1;

impl Result {
    /// Whether the original still holds what was read. An empty fingerprint says nothing.
    pub fn is_about(&self, sha256: &str) -> bool {
        self.sha256.is_empty() || sha256.is_empty() || self.sha256 == sha256
    }

    /// What counts: the corrected one when there is one.
    pub fn shown(&self) -> &Shown {
        self.corrected.as_ref().unwrap_or(&self.found)
    }

    pub fn needs_check(&self) -> bool {
        let pages = || self.found.pages.iter().any(|p| p.check.is_some());
        !self.reviewed && (!self.checks.is_empty() || pages())
    }
}
