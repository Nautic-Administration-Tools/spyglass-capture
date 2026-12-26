//! Whose voice is whose. A transcript holds the voices that were heard in it; `voices.json` holds
//! the people that the user gave a name. Both stay on this computer: a voice print can identify
//! somebody, so it is never exported, sent or written to the log.
use super::result::{Result as Reading, Shown};
use crate::files;
use serde::{de::Error as _, Deserialize, Deserializer, Serialize, Serializer};
use std::{
    fs::{self, File},
    io,
    path::{Path, PathBuf},
};

/// The model that made the prints. Those of another model cannot be compared with them.
const MODEL: &str = "wespeaker-resnet34-lm:";
/// More of one person says nothing new.
const MOST_PRINTS: usize = 8;
/// The same person with another microphone gave 0.44 to 0.8, somebody else 0.49 at most.
const KNOWN: f32 = 0.5;
/// How much better than the next person it must be.
const LEAD: f32 = 0.05;
/// A shorter voice is too uncertain to put a name to.
pub const SHORTEST_SECONDS: u32 = 4;

/// A voice in numbers, one byte for each. Empty when it is not known.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Print(Vec<i8>);

impl Print {
    pub fn new(values: &[f32]) -> Self {
        let largest = values.iter().fold(0.0f32, |most, v| most.max(v.abs()));
        if !largest.is_normal() {
            return Self::default();
        }
        let small = |v: &f32| (v / largest * 127.0).round() as i8;
        Self(values.iter().map(small).collect())
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// 1 for the same, about 0 for somebody else.
    pub fn like(&self, other: &Self) -> f32 {
        if self.0.len() != other.0.len() || self.is_empty() {
            return 0.0;
        }
        let sum = |a: &[i8], b: &[i8]| -> f32 {
            let each = a.iter().zip(b).map(|(a, b)| i32::from(*a) * i32::from(*b));
            each.sum::<i32>() as f32
        };
        let size = (sum(&self.0, &self.0) * sum(&other.0, &other.0)).sqrt();
        if size > 0.0 {
            sum(&self.0, &other.0) / size
        } else {
            0.0
        }
    }

    /// Both together, each as heavy as it is long.
    fn with(&self, seconds: u32, other: &Self, more: u32) -> Self {
        if self.0.len() != other.0.len() {
            let mine = !self.is_empty() && (seconds >= more || other.is_empty());
            return if mine { self.clone() } else { other.clone() };
        }
        let size = |p: &Self| {
            let sum: i32 = p.0.iter().map(|v| i32::from(*v) * i32::from(*v)).sum();
            (sum as f32).sqrt().max(1.0)
        };
        let (a, b) = (
            seconds.max(1) as f32 / size(self),
            more.max(1) as f32 / size(other),
        );
        let both = self.0.iter().zip(&other.0);
        let both: Vec<_> = both
            .map(|(x, y)| f32::from(*x) * a + f32::from(*y) * b)
            .collect();
        Self::new(&both)
    }
}

impl Serialize for Print {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        let mut text = String::new();
        if !self.is_empty() {
            text.push_str(MODEL);
            self.0
                .iter()
                .for_each(|v| text.push_str(&format!("{:02x}", *v as u8)));
        }
        to.serialize_str(&text)
    }
}

impl<'de> Deserialize<'de> for Print {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        let text = String::deserialize(from)?;
        // One of another model is no fault, only of no use here.
        let Some(numbers) = text.strip_prefix(MODEL) else {
            return Ok(Self::default());
        };
        let pairs = numbers.as_bytes().chunks(2);
        let read = |pair: &[u8]| {
            let pair = std::str::from_utf8(pair).ok()?;
            u8::from_str_radix(pair, 16).ok().map(|v| v as i8)
        };
        let values: Option<Vec<i8>> = pairs.map(read).collect();
        values
            .map(Self)
            .ok_or_else(|| D::Error::custom("not a voice print"))
    }
}

/// Who gave a voice its name.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NamedBy {
    /// It has no name, only "Speaker 1" or the name of its source.
    #[default]
    Nobody,
    /// Spyglass recognised it.
    Spyglass,
    User,
}

/// Somebody who speaks in a recording.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Voice {
    /// As in the lines. Empty: the only voice, without a name.
    pub name: String,
    pub seconds: u32,
    pub named_by: NamedBy,
    pub print: Print,
}

impl Voice {
    /// Whether it is long enough to be recognised or remembered.
    pub fn is_clear(&self) -> bool {
        self.seconds >= SHORTEST_SECONDS && !self.print.is_empty()
    }

    pub fn join(&mut self, other: &Self) {
        self.print = self.print.with(self.seconds, &other.print, other.seconds);
        self.seconds += other.seconds;
        if other.named_by == NamedBy::User {
            self.named_by = NamedBy::User;
        }
    }
}

/// Gives a speaker another name in all lines, also in the corrected ones: a name is no correction of
/// the text. Two with the same name become one. Returns the voice as it is now.
pub fn rename(result: &mut Reading, from: &str, to: &str) -> Option<Voice> {
    let to = to.trim();
    let is_there = Shown::segments_of(result).any(|s| s.speaker == from);
    if to.is_empty() || !(is_there || result.voices.iter().any(|v| v.name == from)) {
        return None;
    }
    for segment in Shown::segments_of(result).filter(|s| s.speaker == from) {
        to.clone_into(&mut segment.speaker);
    }
    // Somebody whom the user put in a line has no voice here.
    let at = result.voices.iter().position(|v| v.name == from);
    let mut voice = at.map(|at| result.voices.remove(at)).unwrap_or_default();
    to.clone_into(&mut voice.name);
    voice.named_by = NamedBy::User;
    let Some(same) = result.voices.iter_mut().find(|v| v.name == to) else {
        let at = at.unwrap_or(result.voices.len());
        result.voices.insert(at, voice.clone());
        return Some(voice);
    };
    same.join(&voice);
    Some(same.clone())
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Learned {
    /// The id of the result that it was heard in.
    from: String,
    seconds: u32,
    print: Print,
}

/// Somebody whose voice Spyglass knows.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Person {
    pub name: String,
    prints: Vec<Learned>,
}

impl Person {
    /// From how many recordings the voice is known.
    pub fn recordings(&self) -> usize {
        self.prints.len()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct People {
    version: u32,
    /// In the order of their names.
    pub people: Vec<Person>,
}

impl Default for People {
    fn default() -> Self {
        Self {
            version: 1,
            people: Vec::new(),
        }
    }
}

impl People {
    /// The name of whoever this is, when it is clear enough.
    pub fn recognise(&self, voice: &Voice) -> Option<&str> {
        if !voice.is_clear() {
            return None;
        }
        let best = |p: &Person| {
            let each = p.prints.iter().map(|l| l.print.like(&voice.print));
            each.fold(0.0f32, f32::max)
        };
        let mut all: Vec<_> = self
            .people
            .iter()
            .map(|p| (best(p), p.name.as_str()))
            .collect();
        all.sort_by(|a, b| b.0.total_cmp(&a.0));
        let (likeness, name) = *all.first()?;
        let next = all.get(1).map_or(0.0, |second| second.0);
        (likeness >= KNOWN && likeness - next >= LEAD).then_some(name)
    }

    /// Takes back what was learned from this voice in this result, under whatever name.
    fn unlearn(&mut self, from: &str, voice: &Voice) {
        for person in &mut self.people {
            let same = |l: &Learned| l.from == from && l.print.like(&voice.print) > 0.95;
            person.prints.retain(|l| !same(l));
        }
        self.people.retain(|p| !p.prints.is_empty());
    }

    fn learn(&mut self, from: &str, voice: &Voice) {
        self.unlearn(from, voice);
        if !voice.is_clear() || voice.name.is_empty() {
            return;
        }
        let new = Learned {
            from: from.to_owned(),
            seconds: voice.seconds,
            print: voice.print.clone(),
        };
        let person = match self.people.iter().position(|p| p.name == voice.name) {
            Some(at) => &mut self.people[at],
            None => {
                self.people.push(Person {
                    name: voice.name.clone(),
                    prints: Vec::new(),
                });
                self.people.sort_by_key(|p| p.name.to_lowercase());
                let at = self.people.iter().position(|p| p.name == voice.name);
                &mut self.people[at.unwrap_or_default()]
            }
        };
        person.prints.push(new);
        if person.prints.len() > MOST_PRINTS {
            // The newest one always stays: it is what the user just said.
            let others = person.prints.iter().take(MOST_PRINTS).enumerate();
            let shortest = others.min_by_key(|(_, l)| l.seconds).map(|(at, _)| at);
            person.prints.remove(shortest.unwrap_or(0));
        }
    }

    fn rename(&mut self, from: &str, to: &str) {
        let Some(at) = self.people.iter().position(|p| p.name == from) else {
            return;
        };
        let mut person = self.people.remove(at);
        to.clone_into(&mut person.name);
        if let Some(same) = self.people.iter_mut().find(|p| p.name == to) {
            same.prints.append(&mut person.prints);
            same.prints.sort_by_key(|l| std::cmp::Reverse(l.seconds));
            same.prints.truncate(MOST_PRINTS);
        } else {
            self.people.push(person);
            self.people.sort_by_key(|p| p.name.to_lowercase());
        }
    }
}

/// `voices.json`. The studio writes it, `spyglass-ai` reads it.
#[derive(Clone, Debug)]
pub struct VoiceStore {
    folder: PathBuf,
}

impl VoiceStore {
    /// `ai` is `Paths::ai`.
    pub fn new(ai: impl Into<PathBuf>) -> Self {
        Self { folder: ai.into() }
    }

    fn file(&self) -> PathBuf {
        self.folder.join("voices.json")
    }

    pub fn read(&self) -> io::Result<People> {
        match fs::read(self.file()) {
            Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(People::default()),
            Err(e) => Err(e),
        }
    }

    /// Remembers this voice under its name, or takes it back when the user does not want that.
    pub fn learn(&self, result: &str, voice: &Voice, remember: bool) -> io::Result<()> {
        self.change(|people| match remember {
            true => people.learn(result, voice),
            false => people.unlearn(result, voice),
        })
    }

    pub fn rename(&self, from: &str, to: &str) -> io::Result<()> {
        let to = to.trim();
        if to.is_empty() || to == from {
            return Ok(());
        }
        self.change(|people| people.rename(from, to))
    }

    pub fn forget(&self, name: &str) -> io::Result<()> {
        self.change(|people| people.people.retain(|p| p.name != name))
    }

    /// Also when the file cannot be read.
    pub fn forget_all(&self) -> io::Result<()> {
        let _lock = self.lock()?;
        remove(&self.file())
    }

    fn change(&self, change: impl FnOnce(&mut People)) -> io::Result<()> {
        let _lock = self.lock()?;
        let before = self.read()?;
        let mut people = before.clone();
        change(&mut people);
        if people == before {
            return Ok(());
        }
        if people.people.is_empty() {
            return remove(&self.file());
        }
        files::write_atomic(&self.file(), &serde_json::to_vec_pretty(&people)?)
    }

    fn lock(&self) -> io::Result<File> {
        fs::create_dir_all(&self.folder)?;
        let lock = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(self.folder.join("voices.lock"))?;
        lock.lock()?;
        Ok(lock)
    }
}

fn remove(file: &Path) -> io::Result<()> {
    match fs::remove_file(file) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests;
