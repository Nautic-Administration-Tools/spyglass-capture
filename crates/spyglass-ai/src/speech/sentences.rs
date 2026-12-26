//! Turns the words of a model into sentences with times, for reading along and for subtitles.
use super::{engine::Heard, voices::Timeline};
use serde::{Deserialize, Serialize};
use spyglass_core::ai::Segment;

mod changes;

/// A sentence, with the voice that says it when somebody listened for that.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Line {
    pub segment: Segment,
    pub voice: Option<usize>,
}

/// A subtitle that stays longer is hard to follow.
const LONGEST_MS: u64 = 12_000;
const PAUSE_MS: u64 = 1_200;

/// `who` is what is known of the voices, and the number of the track.
pub fn split(
    heard: &Heard,
    from_ms: u64,
    to_ms: u64,
    who: Option<(&Timeline, usize)>,
) -> Vec<Line> {
    let words = match heard.words.is_empty() {
        true => spread(&heard.text, from_ms, to_ms),
        false => heard
            .words
            .iter()
            .map(|(ms, text)| (from_ms + ms, text.clone()))
            .collect(),
    };
    let timed = !heard.words.is_empty();
    // Spread words are not where they were said, so a sentence is not cut there.
    let voices = match who.filter(|_| timed) {
        Some((timeline, track)) => changes::voices(&words, timeline, track),
        None => vec![None; words.len()],
    };
    let mut all: Vec<Line> = Vec::new();
    let mut open: Option<Line> = None;
    let mut last = from_ms;
    for ((ms, text), voice) in words.into_iter().zip(voices) {
        let starts_word = text.starts_with(' ');
        if let Some(Line {
            segment: now,
            voice: speaks,
        }) = &open
        {
            let ended = now.text.trim_end().ends_with(['.', '?', '!', '…']);
            let long = ms - now.from_ms > LONGEST_MS && !ended;
            let comma = now.text.trim_end().ends_with([',', ';', ':']);
            let much_too_long = ms - now.from_ms > LONGEST_MS * 3 / 2;
            // Spread words tell nothing about pauses.
            let pause = timed && ms.saturating_sub(last) > PAUSE_MS;
            let other = *speaks != voice;
            if starts_word && (ended || pause || other || (long && comma) || much_too_long) {
                all.extend(open.take());
            }
        }
        let line = open.get_or_insert_with(|| Line {
            segment: Segment {
                from_ms: ms,
                ..Default::default()
            },
            voice,
        });
        let now = &mut line.segment;
        now.text.push_str(&text);
        now.to_ms = ms;
        last = ms;
    }
    all.extend(open);
    // A sentence ends where the next one starts, but not after a long pause.
    let starts: Vec<_> = all
        .iter()
        .skip(1)
        .map(|l| l.segment.from_ms)
        .chain([to_ms])
        .collect();
    for (Line { segment, voice }, next) in all.iter_mut().zip(starts) {
        segment.to_ms = next.min(segment.to_ms + PAUSE_MS).max(segment.from_ms + 1);
        segment.text = segment.text.trim().to_owned();
        if let Some((timeline, track)) = who.filter(|_| voice.is_none()) {
            *voice = timeline.most(track, segment.from_ms, segment.to_ms);
        }
    }
    all.retain(|l| l.segment.text.chars().any(char::is_alphanumeric));
    all
}

/// For a model that tells no times: words take as long as they are.
fn spread(text: &str, from_ms: u64, to_ms: u64) -> Vec<(u64, String)> {
    let whole = text.chars().count().max(1) as u64;
    let mut before = 0;
    let word = |w: &str| {
        let at = from_ms + (to_ms - from_ms) * before / whole;
        before += w.chars().count() as u64 + 1;
        (at, format!(" {w}"))
    };
    text.split_whitespace().map(word).collect()
}

/// In the order of speaking. A microphone also hears the speakers of the computer, so the same words
/// at the same time are kept once: from the source that is not the microphone's echo.
pub fn together(all: Vec<Line>) -> Vec<Line> {
    let is_microphone = |s: &Segment| s.speaker.to_lowercase().contains("microphone");
    // The same voice at the same time in another source needs no comparing of words.
    let is_echo = |line: &Line| {
        let mine = &line.segment;
        let same = all.iter().filter(|l| l.voice == line.voice);
        let shared = same.map(|l| &l.segment).filter(|s| !is_microphone(s));
        let shared = shared.map(|s| {
            let end = s.to_ms.min(mine.to_ms);
            end.saturating_sub(s.from_ms.max(mine.from_ms))
        });
        let long = mine.to_ms.saturating_sub(mine.from_ms);
        line.voice.is_some() && is_microphone(mine) && shared.sum::<u64>() * 2 > long
    };
    let echoes: Vec<_> = all.iter().map(is_echo).collect();
    let mut all: Vec<_> = all
        .into_iter()
        .zip(echoes)
        .filter_map(|(line, echo)| (!echo).then_some(line))
        .collect();
    all.sort_by_key(|l| l.segment.from_ms);
    let words = |s: &Segment| -> Vec<String> {
        let plain = |w: &str| {
            w.to_lowercase()
                .chars()
                .filter(|c| c.is_alphanumeric())
                .collect()
        };
        s.text.split_whitespace().map(plain).collect()
    };
    let mut kept: Vec<Line> = Vec::new();
    for line in all {
        let segment = &line.segment;
        let mine = words(segment);
        let echo = |other: &&mut Line| {
            let other = &other.segment;
            let near = other.from_ms.abs_diff(segment.from_ms) < 2_000;
            if !near || other.speaker == segment.speaker || mine.len() < 3 {
                return false;
            }
            let theirs = words(other);
            let same = mine.iter().filter(|w| theirs.contains(w)).count();
            same * 5 >= mine.len() * 4 && mine.len().abs_diff(theirs.len()) * 3 <= theirs.len()
        };
        match kept.iter_mut().rev().take(6).find(echo) {
            Some(other) if is_microphone(&other.segment) => *other = line,
            Some(_) => {}
            None => kept.push(line),
        }
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::{super::voices::timeline, *};

    fn heard(words: &[(u64, &str)]) -> Heard {
        Heard {
            text: String::new(),
            words: words.iter().map(|(ms, t)| (*ms, (*t).to_owned())).collect(),
        }
    }

    fn plain(lines: Vec<Line>) -> Vec<Segment> {
        lines.into_iter().map(|l| l.segment).collect()
    }

    #[test]
    fn another_voice_starts_another_line() {
        let words = [
            (0, " Is"),
            (300, " berth"),
            (600, " four"),
            (900, " free"),
            // The model hears no question mark when somebody else goes on at once.
            (1_200, " No"),
            (1_500, " it"),
            (1_800, " is"),
            (2_100, " taken"),
            (2_400, "."),
        ];
        let who = timeline(&[(0, 1_150, 0), (1_150, 2_600, 1)]);
        let all = split(&heard(&words), 0, 2_600, Some((&who, 0)));
        let texts: Vec<_> = all
            .iter()
            .map(|l| (l.voice, l.segment.text.as_str()))
            .collect();
        assert_eq!(
            texts,
            [
                (Some(0), "Is berth four free"),
                (Some(1), "No it is taken.")
            ]
        );
        // Without times each sentence has the voice that speaks most of it.
        let only = Heard {
            text: "Is it free? No, it is taken now.".into(),
            words: Vec::new(),
        };
        let all = split(&only, 0, 2_600, Some((&who, 0)));
        let voices: Vec<_> = all.iter().map(|l| l.voice).collect();
        assert_eq!(voices, [Some(0), Some(1)]);
    }

    #[test]
    fn sentences_and_pauses_end_a_segment_and_numbers_do_not() {
        let words = [
            (0, " Berth"),
            (300, " 4"),
            (400, ".5"),
            (600, " is"),
            (800, " free"),
            (900, "."),
            (1000, " Thanks"),
            (4000, " Bye"),
        ];
        let all = plain(split(&heard(&words), 10_000, 16_000, None));
        let texts: Vec<_> = all.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(texts, ["Berth 4.5 is free.", "Thanks", "Bye"]);
        assert_eq!((all[0].from_ms, all[0].to_ms), (10_000, 11_000));
        assert!(all[1].to_ms < 13_000 && all[2].to_ms <= 16_000);
        assert!(split(&heard(&[(0, " .")]), 0, 100, None).is_empty());
    }

    #[test]
    fn without_times_the_words_are_spread_over_the_piece() {
        let only = Heard {
            text: "One two three. Four five six.".into(),
            words: Vec::new(),
        };
        let all = plain(split(&only, 0, 10_000, None));
        assert_eq!(all.len(), 2);
        assert!((4_000..6_000).contains(&all[1].from_ms), "{:?}", all[1]);
    }

    #[test]
    fn the_echo_in_a_microphone_is_left_out() {
        let said = |from_ms, speaker: &str, text: &str| Line {
            segment: Segment {
                from_ms,
                to_ms: from_ms + 1000,
                speaker: speaker.into(),
                text: text.into(),
            },
            voice: None,
        };
        let all = plain(together(vec![
            said(5_000, "My microphone", "Yes, we can do that."),
            said(900, "My microphone", "can you send the plan today"),
            said(1_000, "Teams", "Can you send the plan today?"),
            said(5_100, "Teams", "Good."),
        ]));
        let who: Vec<_> = all.iter().map(|s| s.speaker.as_str()).collect();
        assert_eq!(who, ["Teams", "My microphone", "Teams"]);
        assert_eq!(all[0].text, "Can you send the plan today?");
    }

    #[test]
    fn a_voice_that_is_also_in_another_source_is_an_echo() {
        let said = |from_ms, speaker: &str, text: &str, voice| Line {
            segment: Segment {
                from_ms,
                to_ms: from_ms + 1000,
                speaker: speaker.into(),
                text: text.into(),
            },
            voice: Some(voice),
        };
        let all = plain(together(vec![
            said(900, "My microphone", "Fly, John.", 1),
            said(1_000, "Teams", "Fly, John?", 1),
            // Two people at once, and the same person when Teams is silent.
            said(1_100, "My microphone", "Wait.", 0),
            said(9_000, "My microphone", "Hello.", 1),
        ]));
        let texts: Vec<_> = all.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(texts, ["Fly, John?", "Wait.", "Hello."]);
    }
}
