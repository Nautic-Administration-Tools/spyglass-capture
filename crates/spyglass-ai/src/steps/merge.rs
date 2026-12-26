//! A new reading and an earlier one. What the user corrected always wins, and the rest is renewed.
use super::New;
use spyglass_core::ai::{Reading, Segment, Shown, Want};

pub fn take(result: &mut Reading, new: &New) {
    let old = result.found.clone();
    let mut found = old.clone();
    let wants = |want| new.wants.contains(&want);
    if wants(Want::Text) {
        found.pages.clone_from(&new.shown.pages);
    }
    if wants(Want::Transcript) {
        found.segments.clone_from(&new.shown.segments);
        result.voices.clone_from(&new.voices);
    }
    if !new.shown.language.is_empty() {
        found.language.clone_from(&new.shown.language);
    }
    if wants(Want::Describe) {
        let from = new.shown.clone();
        (found.title, found.category, found.application) =
            (from.title, from.category, from.application);
        (found.description, found.tags) = (from.description, from.tags);
    }
    if new.has_fields {
        found.fields.clone_from(&new.shown.fields);
    }
    if let Some(mine) = &mut result.corrected {
        renew(mine, &old, &found);
        if !new.voices.is_empty() {
            speakers(&mut mine.segments, &old.segments, &found.segments);
        }
    }
    if found != old {
        result.reviewed = false;
    }
    // Remarks belong to the parts that were read now. Those of other parts are in the pages.
    result.checks.clone_from(&new.checks);
    for engine in &new.made.engines {
        if !result.made.engines.contains(engine) {
            result.made.engines.push(engine.clone());
        }
    }
    result.found = found;
}

/// Lines with corrections stay, but who says them is found again, except where the user chose it.
fn speakers(mine: &mut [Segment], old: &[Segment], found: &[Segment]) {
    let of = |all: &[Segment], line: &Segment| {
        let shared = |s: &Segment| {
            let end = s.to_ms.min(line.to_ms);
            end.saturating_sub(s.from_ms.max(line.from_ms))
        };
        let best = all.iter().max_by_key(|s| shared(s))?;
        (shared(best) > 0).then(|| best.speaker.clone())
    };
    for line in mine {
        if of(old, line).is_none_or(|speaker| speaker == line.speaker) {
            if let Some(speaker) = of(found, line) {
                line.speaker = speaker;
            }
        }
    }
}

/// Everything that the user left as it was follows the machine.
fn renew(mine: &mut Shown, old: &Shown, found: &Shown) {
    fn one<T: Clone + PartialEq>(mine: &mut T, old: &T, found: &T) {
        if mine == old {
            mine.clone_from(found);
        }
    }
    one(&mut mine.title, &old.title, &found.title);
    one(&mut mine.category, &old.category, &found.category);
    one(&mut mine.application, &old.application, &found.application);
    one(&mut mine.description, &old.description, &found.description);
    one(&mut mine.tags, &old.tags, &found.tags);
    one(&mut mine.language, &old.language, &found.language);
    one(&mut mine.pages, &old.pages, &found.pages);
    one(&mut mine.segments, &old.segments, &found.segments);
    one(&mut mine.fields, &old.fields, &found.fields);
}

#[cfg(test)]
mod tests {
    use super::*;
    use spyglass_core::ai::Page;

    #[test]
    fn corrected_lines_get_the_speakers_of_a_new_transcript() {
        let line = |from_ms, speaker: &str, text: &str| Segment {
            from_ms,
            to_ms: from_ms + 1_000,
            speaker: speaker.into(),
            text: text.into(),
        };
        let mut result = Reading::default();
        result.found.segments = vec![
            line(0, "", "Berth for."),
            line(1_000, "", "Yes."),
            line(2_000, "", "Bye."),
        ];
        let mut mine = result.found.clone();
        mine.segments[0].text = "Berth four.".into();
        mine.segments[2].speaker = "Anna".into();
        result.corrected = Some(mine);
        let mut new = New {
            wants: vec![Want::Transcript],
            voices: vec![Default::default()],
            ..Default::default()
        };
        new.shown.segments = vec![
            line(100, "Speaker 1", "Berth for."),
            line(1_100, "Speaker 2", "Yes. Bye."),
        ];
        new.shown.segments[1].to_ms = 3_000;
        take(&mut result, &new);
        let shown = result.shown().segments.iter();
        let shown: Vec<_> = shown.map(|s| (&s.speaker[..], &s.text[..])).collect();
        assert_eq!(
            shown,
            [
                ("Speaker 1", "Berth four."),
                ("Speaker 2", "Yes."),
                ("Anna", "Bye.")
            ]
        );
        assert_eq!(result.voices.len(), 1);
    }

    #[test]
    fn corrections_stay_and_the_rest_is_renewed() {
        let mut result = Reading {
            reviewed: true,
            ..Default::default()
        };
        result.found.title = "Old".into();
        result.found.tags = vec!["a".into()];
        let mut mine = result.found.clone();
        mine.tags = vec!["mine".into()];
        result.corrected = Some(mine);
        let mut new = New {
            wants: vec![Want::Describe, Want::Text],
            ..Default::default()
        };
        new.shown.title = "New".into();
        new.shown.tags = vec!["b".into()];
        new.shown.pages = vec![Page {
            number: 1,
            ..Default::default()
        }];
        take(&mut result, &new);
        let shown = result.shown();
        assert_eq!(
            (shown.title.as_str(), &shown.tags[0][..], shown.pages.len()),
            ("New", "mine", 1)
        );
        assert_eq!(result.found.tags, ["b"]);
        assert!(!result.reviewed);
        // The same again changes nothing, so a review stays.
        result.reviewed = true;
        take(&mut result, &new);
        assert!(result.reviewed);
    }
}
