//! Results as files for people and other programs: Markdown, JSON, XML, and text or subtitles for
//! what was said. The shape of the JSON and XML is described in `docs/ai-files.md`.
pub mod markdown;
mod xml;

use super::result::{Block, PageSource, Result, Segment, Shown};
use crate::files;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    fs::File,
    io::{self, Read},
    path::{Path, PathBuf},
};

/// In every file that Spyglass writes, so that it never reads its own output as something new and
/// never replaces a file of somebody else.
pub const MADE_BY: &str = "Spyglass Capture";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    #[default]
    Md,
    Json,
    Xml,
}

impl Format {
    pub const ALL: [Self; 3] = [Self::Md, Self::Json, Self::Xml];

    pub fn extension(self) -> &'static str {
        match self {
            Self::Md => "md",
            Self::Json => "json",
            Self::Xml => "xml",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Md => "Markdown (md)",
            Self::Json => "JSON",
            Self::Xml => "XML",
        }
    }

    pub fn write(self, result: &Result) -> String {
        match self {
            Self::Md => markdown::file(result),
            Self::Json => {
                let mut text = serde_json::to_string_pretty(&export(result)).unwrap_or_default();
                text.push('\n');
                text
            }
            Self::Xml => xml::file(result),
        }
    }
}

/// What was said, for reading and for players.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Subtitles {
    Txt,
    Srt,
    Vtt,
}

impl Subtitles {
    pub const ALL: [Self; 3] = [Self::Txt, Self::Srt, Self::Vtt];

    pub fn extension(self) -> &'static str {
        match self {
            Self::Txt => "txt",
            Self::Srt => "srt",
            Self::Vtt => "vtt",
        }
    }

    pub fn write(self, segments: &[Segment]) -> String {
        let mut text = String::new();
        if self == Self::Vtt {
            text.push_str("WEBVTT\n\n");
        }
        for (i, s) in segments.iter().enumerate() {
            let said = match s.speaker.is_empty() {
                true => s.text.clone(),
                false => format!("{}: {}", s.speaker, s.text),
            };
            match self {
                Self::Txt => text.push_str(&format!("{said}\n")),
                Self::Srt | Self::Vtt => {
                    let dot = if self == Self::Srt { ',' } else { '.' };
                    let (from, to) = (clock(s.from_ms, dot), clock(s.to_ms, dot));
                    // An empty line or an arrow would end the subtitle early.
                    let said = said.replace(['\r', '\n'], " ").replace("-->", "→");
                    if self == Self::Srt {
                        text.push_str(&format!("{}\n", i + 1));
                    }
                    text.push_str(&format!("{from} --> {to}\n{said}\n\n"));
                }
            }
        }
        text
    }
}

/// "01:02:03.456"
fn clock(ms: u64, dot: char) -> String {
    let s = ms / 1000;
    let (h, m, s, ms) = (s / 3600, s / 60 % 60, s % 60, ms % 1000);
    format!("{h:02}:{m:02}:{s:02}{dot}{ms:03}")
}

/// The JSON for other programs. Names in it are never changed, only added. The mark comes first, so
/// `is_ours` finds it in a large file too.
#[derive(Serialize)]
struct Export<'a> {
    made_by: &'static str,
    version: u32,
    file: String,
    sha256: &'a str,
    made_at: String,
    engines: &'a [String],
    reviewed: bool,
    checks: Vec<String>,
    #[serde(flatten)]
    facts: BTreeMap<&'static str, &'a str>,
    tags: &'a [String],
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    fields: BTreeMap<&'a str, &'a Value>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pages: Vec<ExportPage<'a>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    transcript: Vec<&'a Segment>,
}

#[derive(Serialize)]
struct ExportPage<'a> {
    number: u32,
    source: PageSource,
    blocks: &'a [Block],
    /// All words of the page, for programs that need no structure.
    text: String,
}

pub fn value(result: &Result) -> Value {
    serde_json::to_value(export(result)).unwrap_or_default()
}

fn export(result: &Result) -> Export<'_> {
    let shown = result.shown();
    Export {
        made_by: MADE_BY,
        version: 1,
        file: file_name(&result.original),
        sha256: &result.sha256,
        made_at: time_text(result.made.time_ms),
        engines: &result.made.engines,
        reviewed: result.reviewed,
        checks: checks(result),
        facts: facts(shown).into_iter().collect(),
        tags: &shown.tags,
        fields: shown
            .fields
            .iter()
            .map(|f| (f.name.as_str(), &f.value))
            .collect(),
        pages: shown
            .pages
            .iter()
            .map(|p| ExportPage {
                number: p.number,
                source: p.source,
                blocks: &p.blocks,
                text: p.plain(),
            })
            .collect(),
        transcript: shown.segments.iter().collect(),
    }
}

/// What is known, without what is empty.
fn facts(shown: &Shown) -> Vec<(&'static str, &str)> {
    let all = [
        ("title", &shown.title),
        ("category", &shown.category),
        ("application", &shown.application),
        ("description", &shown.description),
        ("language", &shown.language),
    ];
    all.into_iter()
        .filter(|(_, text)| !text.is_empty())
        .map(|(n, t)| (n, t.as_str()))
        .collect()
}

fn checks(result: &Result) -> Vec<String> {
    if result.reviewed {
        return Vec::new();
    }
    let page = |p: &super::Page| p.check.as_ref().map(|c| format!("Page {}: {c}", p.number));
    let pages = result.found.pages.iter().filter_map(page);
    result.checks.iter().cloned().chain(pages).collect()
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

/// "2026-12-26T04:39:00Z"
fn time_text(ms: i64) -> String {
    let t = crate::naming::Stamp::from_unix_ms(ms, 0);
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
        t.year, t.month, t.day, t.hour, t.minute, t.second
    )
}

/// Whether Spyglass wrote this file. The mark is near the start of each format.
pub fn is_ours(path: &Path) -> bool {
    let mut start = Vec::new();
    let read = File::open(path).and_then(|f| f.take(400).read_to_end(&mut start));
    read.is_ok() && String::from_utf8_lossy(&start).contains(MADE_BY)
}

/// To see later whether somebody changed the file.
pub fn mark(path: &Path) -> io::Result<String> {
    let mix = |hash: u64, byte: &u8| (hash ^ u64::from(*byte)).wrapping_mul(0x100_0000_01b3);
    let number = std::fs::read(path)?.iter().fold(0xcbf2_9ce4_8422_2325, mix);
    Ok(format!("{number:016x}"))
}

/// Whether this is still what Spyglass wrote. Somebody who corrected it by hand keeps that file.
fn is_untouched(result: &Result, path: &Path) -> bool {
    let before = result.written.get(&path.display().to_string());
    is_ours(path) && before.is_some_and(|m| mark(path).is_ok_and(|now| now == *m))
}

/// Writes the result as `invoice.pdf.md` in `folder`. Replaces an earlier output of Spyglass, and
/// takes another name when the file belongs to somebody else. Returns the path used.
pub fn save(result: &Result, format: Format, folder: &Path) -> io::Result<PathBuf> {
    let name = file_name(&result.original);
    let target = folder.join(format!("{name}.{}", format.extension()));
    let text = format.write(result);
    let earlier = result.outputs.contains(&target);
    if target.exists() && !(earlier && is_untouched(result, &target)) {
        // Two files of the same name in an output folder must not replace each other either.
        let same = std::fs::read(&target).is_ok_and(|old| old == text.as_bytes());
        if same {
            return Ok(target);
        }
        let numbered = result.outputs.iter().find(|o| {
            let of_us = o.parent() == Some(folder) && file_name(o).starts_with(&name);
            of_us
                && o.extension().is_some_and(|e| e == format.extension())
                && is_untouched(result, o)
        });
        if let Some(old) = numbered {
            files::write_atomic(old, text.as_bytes())?;
            return Ok(old.clone());
        }
        return files::write_new(folder, &name, format.extension(), text.as_bytes());
    }
    files::write_atomic(&target, text.as_bytes())?;
    Ok(target)
}

/// Rows with as many cells as the widest, so every format can write them.
fn even(rows: &[Vec<String>]) -> Vec<Vec<String>> {
    // One very wide row must not make thousands of others as wide.
    const MOST_CELLS: usize = 1_000_000;
    let width = rows.iter().map(Vec::len).max().unwrap_or(0);
    let width = width.min((MOST_CELLS / rows.len().max(1)).max(1));
    let fill = |row: &Vec<String>| {
        let mut row = row.clone();
        row.resize(width.max(row.len()), String::new());
        row
    };
    rows.iter().map(fill).collect()
}

#[cfg(test)]
mod tests;
