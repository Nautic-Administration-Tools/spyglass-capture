//! The child that turns speech into text. It keeps one model in memory, answers one `Ask` after the
//! other, and ends when its input closes.
mod cut;
mod engine;
mod sentences;
mod voices;

use crate::live::{Live, Step, Trouble};
use anyhow::Result;
use cut::{Cutter, Piece, RATE};
use engine::{Engine, Silences, Speakers};
pub use sentences::Line;
use serde::{Deserialize, Serialize};
use spyglass_core::ai::SpeechModel;
use spyglass_platform::sound::SoundFile;
use std::{
    io::{BufRead, Write},
    path::PathBuf,
};
pub use voices::Heard as HeardVoice;
use voices::{Listener, Timeline};

/// To say who speaks.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AskSpeakers {
    pub folder: PathBuf,
    /// `None`: find out.
    pub count: Option<usize>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Ask {
    pub engine: PathBuf,
    pub silences: PathBuf,
    pub model: SpeechModel,
    pub model_folder: PathBuf,
    /// Two letters, or empty to find it.
    pub language: String,
    pub threads: usize,
    /// The files to write out, with the name of who speaks. One without a name is the usual case.
    pub tracks: Vec<(PathBuf, String)>,
    /// `None`: nobody wants to know who speaks.
    pub speakers: Option<AskSpeakers>,
}

/// All that was heard in one recording.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Told {
    pub lines: Vec<Line>,
    pub voices: Vec<HeardVoice>,
    /// Why nobody can say who speaks. The words are there.
    pub no_voices: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "said")]
enum Said {
    Loaded,
    Listening { part: u64, whole: u64 },
    Voices { voices: Vec<HeardVoice> },
    NoVoices { message: String },
    Progress { part: u64, whole: u64 },
    Lines { lines: Vec<Line> },
    Failed { message: String },
    Done,
}

/// The child itself.
pub fn serve() -> Result<()> {
    let mut out = std::io::stdout().lock();
    let mut say = |said: Said| -> Result<()> {
        serde_json::to_writer(&mut out, &said)?;
        out.write_all(b"\n")?;
        Ok(out.flush()?)
    };
    let mut ready: Option<(Ask, Engine)> = None;
    for line in std::io::stdin().lock().lines() {
        let ask: Ask = serde_json::from_str(&line?)?;
        let same = |old: &Ask| {
            (old.model, &old.language, old.threads) == (ask.model, &ask.language, ask.threads)
        };
        if !ready.as_ref().is_some_and(|(old, _)| same(old)) {
            // The old one goes first: two do not fit in a small memory.
            ready = None;
            match Engine::load(&ask) {
                Ok(engine) => ready = Some((ask.clone(), engine)),
                Err(error) => {
                    say(Said::Failed { message: error })?;
                    continue;
                }
            }
        }
        say(Said::Loaded)?;
        let Some((_, engine)) = &ready else { continue };
        match transcribe(&ask, engine, &mut say) {
            Ok(()) => say(Said::Done)?,
            Err(error) => say(Said::Failed {
                message: error.to_string(),
            })?,
        }
    }
    Ok(())
}

fn transcribe(ask: &Ask, engine: &Engine, say: &mut dyn FnMut(Said) -> Result<()>) -> Result<()> {
    let plain = |e: String| anyhow::anyhow!(e);
    let open = |path: &PathBuf| SoundFile::open(path, RATE, 1).map_err(plain);
    // Asked first, so that the progress runs over all files together.
    let mut lengths = Vec::new();
    for (path, _) in &ask.tracks {
        lengths.push(open(path)?.length_ms().max(1));
    }
    let whole: u64 = lengths.iter().sum();
    let mut who = None;
    if let Some(speakers) = &ask.speakers {
        match listen(ask, speakers, whole, say)? {
            Ok(timeline) => {
                let voices = timeline.voices.clone();
                say(Said::Voices { voices })?;
                who = Some(timeline);
            }
            // The words matter more than who said them.
            Err(message) => say(Said::NoVoices { message })?,
        }
    }
    let mut before = 0;
    for (track, ((path, speaker), length)) in ask.tracks.iter().zip(&lengths).enumerate() {
        let mut sound = open(path)?;
        let mut silences = Silences::load(&ask.engine, &ask.silences).map_err(plain)?;
        let mut cutter = Cutter::default();
        let mut write = |pieces: Vec<Piece>| -> Result<()> {
            for piece in pieces {
                let from_ms = piece.start * 1000 / u64::from(RATE);
                let until = from_ms + piece.samples.len() as u64 * 1000 / u64::from(RATE);
                let heard = hear_all(engine, &piece).map_err(plain)?;
                let who = who.as_ref().map(|timeline| (timeline, track));
                let mut lines = sentences::split(&heard, from_ms, until, who);
                lines
                    .iter_mut()
                    .for_each(|l| l.segment.speaker.clone_from(speaker));
                if !lines.is_empty() {
                    say(Said::Lines { lines })?;
                }
                say(Said::Progress {
                    part: before + until.min(*length),
                    whole,
                })?;
            }
            Ok(())
        };
        while let Some(samples) = sound.read().map_err(plain)? {
            let speech = silences.feed(&samples);
            write(cutter.feed(&samples, &speech))?;
        }
        let speech = silences.finish();
        write(cutter.finish(&speech))?;
        before += length;
        say(Said::Progress {
            part: before,
            whole,
        })?;
    }
    Ok(())
}

/// Goes through all tracks for the voices alone. The inner error is about the voices only.
fn listen(
    ask: &Ask,
    speakers: &AskSpeakers,
    whole: u64,
    say: &mut dyn FnMut(Said) -> Result<()>,
) -> Result<std::result::Result<Timeline, String>> {
    let engine = match Speakers::load(&ask.engine, &speakers.folder, ask.threads) {
        Ok(engine) => engine,
        Err(e) => return Ok(Err(e)),
    };
    let mut listener = Listener::default();
    let mut before = 0;
    for (path, _) in &ask.tracks {
        let mut sound = SoundFile::open(path, RATE, 1).map_err(|e| anyhow::anyhow!(e))?;
        let mut told = 0;
        while let Some(samples) = sound.read().map_err(|e| anyhow::anyhow!(e))? {
            let done = match listener.feed(&engine, &samples) {
                Ok(ms) => ms,
                Err(e) => return Ok(Err(e)),
            };
            if done > told {
                told = done;
                let part = before + done;
                say(Said::Listening { part, whole })?;
            }
        }
        if let Err(e) = listener.next_track(&engine) {
            return Ok(Err(e));
        }
        before += sound.length_ms();
        let part = before;
        say(Said::Listening { part, whole })?;
    }
    Ok(Ok(listener.finish(speakers.count)))
}

/// A model can fall silent in the middle of a piece, for example when somebody goes on in another
/// language. Where there is speech without words, it listens once more to that part alone.
fn hear_all(engine: &Engine, piece: &Piece) -> Result<engine::Heard, String> {
    let mut heard = engine.hear(&piece.samples)?;
    if heard.words.is_empty() && !heard.text.is_empty() {
        // This model tells no times, so nobody knows what is missing.
        return Ok(heard);
    }
    let samples_of = |ms: u64| (ms * u64::from(RATE) / 1000) as usize;
    for (from, to) in holes(&heard.words, &piece.speech) {
        let part = samples_of(from)..samples_of(to).min(piece.samples.len());
        if part.len() == piece.samples.len() || part.is_empty() {
            continue;
        }
        let again = engine.hear(&piece.samples[part])?;
        heard
            .words
            .extend(again.words.into_iter().map(|(ms, word)| (from + ms, word)));
    }
    heard.words.sort_by_key(|(ms, _)| *ms);
    Ok(heard)
}

/// Stretches with seconds of speech and no words, in milliseconds.
fn holes(words: &[(u64, String)], speech: &[(u64, u64)]) -> Vec<(u64, u64)> {
    const LONG: u64 = 3_000;
    const EDGE: u64 = 300;
    let end = speech.last().map_or(0, |s| s.1);
    let mut found = Vec::new();
    let mut last = 0;
    for at in words.iter().map(|w| w.0).chain([end]) {
        let spoken: u64 = speech
            .iter()
            .map(|(from, to)| (*to).min(at).saturating_sub((*from).max(last)))
            .sum();
        if at > last && spoken > LONG {
            // Not the word before it, and a little of what follows.
            found.push((if last == 0 { 0 } else { last + EDGE }, at));
        }
        last = last.max(at);
    }
    found
}

/// Lets the child write out one recording. `child` stays loaded for the next one.
pub fn hear(child: &mut crate::child::Child, ask: &Ask, live: &mut Live) -> Step<Told> {
    child.send(ask)?;
    live.tell("Loading the speech model", 0, 0);
    let mut told = Told::default();
    loop {
        match child.next(live)? {
            None => return Err(Trouble::say("The speech engine stopped unexpectedly")),
            Some(Said::Loaded) => {
                live.status.loaded = Some((ask.model.label().into(), child.memory()));
                live.tell("Transcribing", 0, 0);
            }
            Some(Said::Listening { part, whole }) => {
                live.tell("Finding out who speaks", part, whole)
            }
            Some(Said::Voices { voices }) => told.voices = voices,
            Some(Said::NoVoices { message }) => told.no_voices = Some(message),
            Some(Said::Progress { part, whole }) => live.tell("Transcribing", part, whole),
            Some(Said::Lines { lines }) => told.lines.extend(lines),
            Some(Said::Failed { message }) => return Err(Trouble::Failed(message)),
            Some(Said::Done) => break,
        }
    }
    told.lines = sentences::together(told.lines);
    Ok(told)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speech_without_words_is_heard_again() {
        let words = |times: &[u64]| {
            times
                .iter()
                .map(|t| (*t, " a".to_owned()))
                .collect::<Vec<_>>()
        };
        let talk = [(0, 9_000), (15_000, 20_000)];
        assert_eq!(
            holes(&words(&[500, 2_000, 8_000, 16_000, 18_500]), &talk),
            [(2_300, 8_000)]
        );
        // A pause is no hole.
        assert!(holes(&words(&[1_000, 3_500, 6_200, 8_900, 15_100, 17_700]), &talk).is_empty());
        assert_eq!(
            holes(&words(&[1_000, 3_000, 5_000, 7_000, 8_800]), &talk),
            [(9_100, 20_000)]
        );
        assert_eq!(holes(&[], &talk), [(0, 20_000)]);
        assert!(holes(&[], &[]).is_empty());
    }
}
