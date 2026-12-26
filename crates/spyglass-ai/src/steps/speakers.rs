//! Gives the voices of a recording their names: those that the user gave before, those of people
//! that Spyglass knows, and "Speaker 1" for the rest.
use crate::speech::Told;
use spyglass_core::ai::{voices::Print, NamedBy, People, Segment, Voice};

/// The same voice in the same recording is much more alike than in another one.
const SAME_RECORDING: f32 = 0.7;

/// `earlier` are the voices of the last transcript of this recording. `people` is `None` when
/// Spyglass must not remember voices.
pub fn name(told: Told, earlier: &[Voice], people: Option<&People>) -> (Vec<Segment>, Vec<Voice>) {
    let Told {
        mut lines, voices, ..
    } = told;
    // Those that say something, in the order of starting.
    let mut order: Vec<usize> = Vec::new();
    for voice in lines.iter().filter_map(|l| l.voice) {
        if !order.contains(&voice) {
            order.push(voice);
        }
    }
    let mut named: Vec<Voice> = Vec::new();
    // For each voice of the engine, its place in `named`.
    let mut places = vec![None; voices.len()];
    let mut number = 0;
    for id in &order {
        let Some(heard) = voices.get(*id) else {
            continue;
        };
        let mut voice = Voice {
            seconds: heard.seconds,
            print: Print::new(&heard.print),
            ..Default::default()
        };
        let known = given(&voice, earlier)
            .map(|name| (name, NamedBy::User))
            .or_else(|| Some((people?.recognise(&voice)?, NamedBy::Spyglass)));
        if let Some((name, by)) = known {
            (voice.name, voice.named_by) = (name.to_owned(), by);
        } else if let Some(source) = source_of(*id, &lines) {
            voice.name = source;
        } else if order.len() > 1 {
            number += 1;
            voice.name = format!("Speaker {number}");
        }
        // One person whose voice was taken for two.
        let same = named.iter().position(|v| v.name == voice.name);
        places[*id] = Some(match same {
            Some(at) => {
                named[at].join(&voice);
                at
            }
            None => {
                named.push(voice);
                named.len() - 1
            }
        });
    }
    for line in &mut lines {
        if let Some(place) = line.voice.and_then(|v| *places.get(v)?) {
            line.segment.speaker.clone_from(&named[place].name);
        }
    }
    (lines.into_iter().map(|l| l.segment).collect(), named)
}

/// The name that the user gave to this voice.
fn given<'a>(voice: &Voice, earlier: &'a [Voice]) -> Option<&'a str> {
    let given = earlier.iter().filter(|v| v.named_by == NamedBy::User);
    let alike = given.map(|v| (v.print.like(&voice.print), v.name.as_str()));
    let best = alike.max_by(|a, b| a.0.total_cmp(&b.0))?;
    (best.0 >= SAME_RECORDING).then_some(best.1)
}

/// The name of the source when nobody else is heard there and this voice nowhere else, such as
/// "My microphone".
fn source_of(voice: usize, lines: &[crate::speech::Line]) -> Option<String> {
    let mine = lines.iter().find(|l| l.voice == Some(voice))?;
    let source = &mine.segment.speaker;
    let alone = lines
        .iter()
        .filter(|l| l.voice.is_some())
        .all(|l| (l.voice == Some(voice)) == (l.segment.speaker == *source));
    (alone && !source.is_empty()).then(|| source.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::speech::{HeardVoice, Line};
    use spyglass_core::ai::VoiceStore;

    fn told(lines: &[(&str, usize)]) -> Told {
        let line = |(source, voice): &(&str, usize)| Line {
            segment: Segment {
                speaker: (*source).into(),
                text: "Words.".into(),
                ..Default::default()
            },
            voice: Some(*voice),
        };
        let voice = |n: usize| {
            let mut print = vec![0.0; 4];
            print[n] = 1.0;
            HeardVoice { seconds: 20, print }
        };
        Told {
            lines: lines.iter().map(line).collect(),
            voices: (0..4).map(voice).collect(),
            no_voices: None,
        }
    }

    fn who(done: &(Vec<Segment>, Vec<Voice>)) -> Vec<&str> {
        done.0.iter().map(|s| s.speaker.as_str()).collect()
    }

    #[test]
    fn the_rest_is_counted_in_the_order_of_starting() {
        let done = name(told(&[("", 2), ("", 0), ("", 2)]), &[], None);
        assert_eq!(who(&done), ["Speaker 1", "Speaker 2", "Speaker 1"]);
        // A voice that says nothing is nobody.
        assert_eq!(done.1.len(), 2);
        // One voice needs no label, but it can get a name.
        let done = name(told(&[("", 1), ("", 1)]), &[], None);
        assert_eq!((who(&done), done.1.len()), (vec!["", ""], 1));
    }

    #[test]
    fn a_source_with_one_voice_keeps_its_name() {
        let mic = "My microphone";
        let done = name(told(&[(mic, 0), ("Teams", 1), ("Teams", 2)]), &[], None);
        assert_eq!(who(&done), [mic, "Speaker 1", "Speaker 2"]);
        let done = name(told(&[(mic, 0), ("Teams", 1)]), &[], None);
        assert_eq!(who(&done), [mic, "Teams"]);
        // Two people at one microphone.
        let done = name(told(&[(mic, 0), (mic, 1), ("Teams", 1)]), &[], None);
        assert_eq!(who(&done), ["Speaker 1", "Speaker 2", "Speaker 2"]);
    }

    #[test]
    fn names_come_from_the_user_first_and_then_from_known_voices() {
        let folder = tempfile::tempdir().unwrap();
        let store = VoiceStore::new(folder.path());
        let (_, mut voices) = name(told(&[("", 0), ("", 1), ("", 2)]), &[], None);
        voices[0].name = "Anna".into();
        voices[1].name = "Bram".into();
        voices.iter_mut().for_each(|v| v.named_by = NamedBy::User);
        store.learn("r", &voices[0], true).unwrap();
        store.learn("r", &voices[1], true).unwrap();
        let people = store.read().unwrap();
        let talk = [("", 0), ("", 1), ("", 3)];
        let done = name(told(&talk), &[], Some(&people));
        assert_eq!(who(&done), ["Anna", "Bram", "Speaker 1"]);
        assert_eq!(done.1[0].named_by, NamedBy::Spyglass);
        // In this recording the user said something else.
        voices[0].name = "Chris".into();
        let done = name(told(&talk), &voices[..1], Some(&people));
        assert_eq!(who(&done), ["Chris", "Bram", "Speaker 1"]);
        assert_eq!(done.1[0].named_by, NamedBy::User);
        // The same name twice is one person.
        voices[1].name = "Chris".into();
        let done = name(told(&talk), &voices[..2], None);
        assert_eq!(
            (who(&done), done.1[0].seconds),
            (vec!["Chris", "Chris", "Speaker 1"], 40)
        );
    }
}
