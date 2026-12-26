//! Turns the words of a model into sentences with times, for reading along and for subtitles.
use super::engine::Heard;
use spyglass_core::ai::Segment;

/// A subtitle that stays longer is hard to follow.
const LONGEST_MS: u64 = 12_000;
const PAUSE_MS: u64 = 1_200;

pub fn split(heard: &Heard, from_ms: u64, to_ms: u64) -> Vec<Segment> {
    let words = match heard.words.is_empty() {
        true => spread(&heard.text, from_ms, to_ms),
        false => heard
            .words
            .iter()
            .map(|(ms, text)| (from_ms + ms, text.clone()))
            .collect(),
    };
    let mut all: Vec<Segment> = Vec::new();
    let mut open: Option<Segment> = None;
    let mut last = from_ms;
    for (ms, text) in words {
        let starts_word = text.starts_with(' ');
        if let Some(now) = &open {
            let ended = now.text.trim_end().ends_with(['.', '?', '!', '…']);
            let long = ms - now.from_ms > LONGEST_MS && !ended;
            let comma = now.text.trim_end().ends_with([',', ';', ':']);
            let much_too_long = ms - now.from_ms > LONGEST_MS * 3 / 2;
            // Spread words tell nothing about pauses.
            let pause = !heard.words.is_empty() && ms.saturating_sub(last) > PAUSE_MS;
            if starts_word && (ended || pause || (long && comma) || much_too_long) {
                all.extend(open.take());
            }
        }
        let now = open.get_or_insert_with(|| Segment {
            from_ms: ms,
            ..Default::default()
        });
        now.text.push_str(&text);
        now.to_ms = ms;
        last = ms;
    }
    all.extend(open);
    // A sentence ends where the next one starts, but not after a long pause.
    let starts: Vec<_> = all
        .iter()
        .skip(1)
        .map(|s| s.from_ms)
        .chain([to_ms])
        .collect();
    for (segment, next) in all.iter_mut().zip(starts) {
        segment.to_ms = next.min(segment.to_ms + PAUSE_MS).max(segment.from_ms + 1);
        segment.text = segment.text.trim().to_owned();
    }
    all.retain(|s| s.text.chars().any(char::is_alphanumeric));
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
pub fn together(mut all: Vec<Segment>) -> Vec<Segment> {
    all.sort_by_key(|s| s.from_ms);
    let words = |s: &Segment| -> Vec<String> {
        let plain = |w: &str| {
            w.to_lowercase()
                .chars()
                .filter(|c| c.is_alphanumeric())
                .collect()
        };
        s.text.split_whitespace().map(plain).collect()
    };
    let mut kept: Vec<Segment> = Vec::new();
    for segment in all {
        let mine = words(&segment);
        let echo = |other: &&mut Segment| {
            let near = other.from_ms.abs_diff(segment.from_ms) < 2_000;
            if !near || other.speaker == segment.speaker || mine.len() < 3 {
                return false;
            }
            let theirs = words(other);
            let same = mine.iter().filter(|w| theirs.contains(w)).count();
            same * 5 >= mine.len() * 4 && mine.len().abs_diff(theirs.len()) * 3 <= theirs.len()
        };
        let is_microphone = |s: &Segment| s.speaker.to_lowercase().contains("microphone");
        match kept.iter_mut().rev().take(6).find(echo) {
            Some(other) if is_microphone(other) => *other = segment,
            Some(_) => {}
            None => kept.push(segment),
        }
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;

    fn heard(words: &[(u64, &str)]) -> Heard {
        Heard {
            text: String::new(),
            words: words.iter().map(|(ms, t)| (*ms, (*t).to_owned())).collect(),
        }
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
        let all = split(&heard(&words), 10_000, 16_000);
        let texts: Vec<_> = all.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(texts, ["Berth 4.5 is free.", "Thanks", "Bye"]);
        assert_eq!((all[0].from_ms, all[0].to_ms), (10_000, 11_000));
        assert!(all[1].to_ms < 13_000 && all[2].to_ms <= 16_000);
        assert!(split(&heard(&[(0, " .")]), 0, 100).is_empty());
    }

    #[test]
    fn without_times_the_words_are_spread_over_the_piece() {
        let only = Heard {
            text: "One two three. Four five six.".into(),
            words: Vec::new(),
        };
        let all = split(&only, 0, 10_000);
        assert_eq!(all.len(), 2);
        assert!((4_000..6_000).contains(&all[1].from_ms), "{:?}", all[1]);
    }

    #[test]
    fn the_echo_in_a_microphone_is_left_out() {
        let said = |from_ms, speaker: &str, text: &str| Segment {
            from_ms,
            to_ms: from_ms + 1000,
            speaker: speaker.into(),
            text: text.into(),
        };
        let all = together(vec![
            said(5_000, "My microphone", "Yes, we can do that."),
            said(900, "My microphone", "can you send the plan today"),
            said(1_000, "Teams", "Can you send the plan today?"),
            said(5_100, "Teams", "Good."),
        ]);
        let who: Vec<_> = all.iter().map(|s| s.speaker.as_str()).collect();
        assert_eq!(who, ["Teams", "My microphone", "Teams"]);
        assert_eq!(all[0].text, "Can you send the plan today?");
    }
}
