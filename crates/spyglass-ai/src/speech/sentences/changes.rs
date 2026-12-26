//! Between which words another voice goes on. The two models do not agree to the word, so a change
//! moves to the end of a sentence that is near, and a voice of a moment is no change.
use super::super::voices::Timeline;
use std::ops::Range;

/// In whole words.
const NEAR: usize = 3;
const FEWEST: usize = 2;
const SHORTEST_MS: u64 = 800;
/// The model gives the start of a word, sometimes a little early.
const INSIDE_MS: u64 = 80;

struct Run {
    words: Range<usize>,
    voice: Option<usize>,
}

/// The voice of each part. `parts` are parts of words with their time; one that starts a word starts
/// with a space.
pub fn voices(parts: &[(u64, String)], timeline: &Timeline, track: usize) -> Vec<Option<usize>> {
    let mut starts: Vec<usize> = (0..parts.len())
        .filter(|i| *i == 0 || parts[*i].1.starts_with(' '))
        .collect();
    let count = starts.len();
    starts.push(parts.len());
    let ends_sentence = |word: usize| {
        let last = &parts[starts[word]..starts[word + 1]];
        let mut last = last.iter().rev().map(|p| p.1.trim());
        last.find(|p| !p.is_empty())
            .is_some_and(|p| p.ends_with(['.', '?', '!', '…']))
    };
    let time = |word: usize| parts[starts[word].min(parts.len() - 1)].0;

    let mut runs: Vec<Run> = Vec::new();
    for word in 0..count {
        let before = runs.last().and_then(|r| r.voice);
        let voice = timeline
            .at(track, time(word) + INSIDE_MS, before)
            .or(before);
        add(&mut runs, word..word + 1, voice);
    }
    // Words before the first turn belong to it.
    if runs.len() > 1 && runs[0].voice.is_none() {
        let first = runs.remove(0);
        runs[0].words.start = first.words.start;
    }
    for i in 1..runs.len() {
        let at = runs[i].words.start;
        let least = runs[i - 1].words.start.max(at.saturating_sub(NEAR)).max(1);
        let most = runs[i].words.end.min(at + NEAR);
        let ends = (least..=most).filter(|word| *word < count && ends_sentence(word - 1));
        if let Some(better) = ends.min_by_key(|word| word.abs_diff(at)) {
            runs[i - 1].words.end = better;
            runs[i].words.start = better;
        }
    }
    let mut clear: Vec<Run> = Vec::new();
    for run in runs.into_iter().filter(|r| !r.words.is_empty()) {
        let Range { start, end } = run.words;
        let until = if end < count { time(end) } else { u64::MAX };
        let long = run.words.len() >= FEWEST && until - time(start) >= SHORTEST_MS;
        // "Yes." is short, but it is a whole answer.
        let whole = (start == 0 || ends_sentence(start - 1)) && ends_sentence(end - 1);
        let voice = match clear.last() {
            Some(last) if !long && !whole => last.voice,
            _ => run.voice,
        };
        add(&mut clear, run.words, voice);
    }
    // A moment at the very start goes to the voice after it.
    if clear.len() > 1 {
        let first = &clear[0].words;
        let short = first.len() < FEWEST || time(first.end) - time(first.start) < SHORTEST_MS;
        if short && !ends_sentence(first.end - 1) {
            let first = clear.remove(0);
            clear[0].words.start = first.words.start;
        }
    }
    let mut all = Vec::with_capacity(parts.len());
    for run in clear {
        all.resize(starts[run.words.end], run.voice);
    }
    all
}

fn add(runs: &mut Vec<Run>, words: Range<usize>, voice: Option<usize>) {
    match runs.last_mut() {
        Some(last) if last.voice == voice => last.words.end = words.end,
        _ => runs.push(Run { words, voice }),
    }
}

#[cfg(test)]
mod tests {
    use super::{super::super::voices::timeline, *};

    /// One word each 300 ms, as "word:voice", after what the change should be.
    fn told(text: &str, turns: &[(u64, u64, usize)]) -> String {
        let parts: Vec<_> = text
            .split(' ')
            .enumerate()
            .map(|(i, w)| (i as u64 * 300, format!(" {w}")))
            .collect();
        let all = voices(&parts, &timeline(turns), 0);
        assert_eq!(all.len(), parts.len());
        let mut out = String::new();
        let mut last = None;
        for ((_, word), voice) in parts.iter().zip(all) {
            if voice != last {
                out.push_str(&format!(" [{}]", voice.map_or(-1, |v| v as i32)));
                last = voice;
            }
            out.push_str(word);
        }
        out.trim().to_owned()
    }

    #[test]
    fn a_change_moves_to_the_end_of_the_sentence_that_is_near() {
        // The other voice seems to start one word early, and one word late.
        for change in [1_100, 1_700] {
            assert_eq!(
                told(
                    "We take berth four then. Is there water at that berth?",
                    &[(0, change, 0), (change, 9_000, 1)]
                ),
                "[0] We take berth four then. [1] Is there water at that berth?"
            );
        }
    }

    #[test]
    fn a_moment_of_another_voice_changes_nothing_but_an_answer_does() {
        let turns = [(0, 1_200, 0), (1_200, 1_500, 1), (1_500, 9_000, 0)];
        assert_eq!(
            told("so we go to berth four on Friday then", &turns),
            "[0] so we go to berth four on Friday then"
        );
        assert_eq!(
            told("Can we go there? Yes. Good, then we go.", &turns),
            "[0] Can we go there? [1] Yes. [0] Good, then we go."
        );
    }

    #[test]
    fn words_outside_the_turns_stay_with_their_neighbours() {
        assert_eq!(
            told("a b c d e f g h i j", &[(1_500, 2_000, 1)]),
            "[1] a b c d e f g h i j"
        );
        assert_eq!(told("a b", &[]), "a b");
        assert!(voices(&[], &timeline(&[]), 0).is_empty());
    }

    #[test]
    fn a_word_is_never_cut() {
        let parts: Vec<_> = [" Rot", "ter", "dam", " is", " big", " and", " wet"]
            .iter()
            .enumerate()
            .map(|(i, w)| (i as u64 * 400, (*w).to_owned()))
            .collect();
        let who = timeline(&[(0, 500, 0), (500, 5_000, 1)]);
        let all = voices(&parts, &who, 0);
        assert_eq!(all[0], all[2]);
    }
}
