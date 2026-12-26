use super::*;
use crate::ai::{Format, ResultStore, Segment};

/// A voice that points in its own direction, with a little of the next one.
fn voice(name: &str, direction: usize, other: f32, seconds: u32) -> Voice {
    let mut values = [0.0; 8];
    values[direction] = 1.0;
    values[(direction + 1) % 8] = other;
    Voice {
        name: name.into(),
        seconds,
        named_by: NamedBy::Nobody,
        print: Print::new(&values),
    }
}

fn line(speaker: &str, text: &str) -> Segment {
    Segment {
        speaker: speaker.into(),
        text: text.into(),
        ..Default::default()
    }
}

#[test]
fn a_print_survives_the_disk_and_one_of_another_model_is_of_no_use() {
    let print = Print::new(&[0.5, -0.25, 0.0, 0.1]);
    let text = serde_json::to_string(&print).unwrap();
    assert_eq!(text, "\"wespeaker-resnet34-lm:7fc00019\"");
    assert_eq!(serde_json::from_str::<Print>(&text).unwrap(), print);
    assert!((print.like(&print) - 1.0).abs() < 0.001);
    assert!(serde_json::from_str::<Print>("\"other:7f\"")
        .unwrap()
        .is_empty());
    assert!(serde_json::from_str::<Print>("\"wespeaker-resnet34-lm:zz\"").is_err());
    assert!(Print::new(&[0.0; 4]).is_empty() && Print::new(&[]).is_empty());
    assert_eq!(Print::default().like(&print), 0.0);
}

#[test]
fn a_name_goes_to_all_lines_and_the_same_name_makes_one_speaker() {
    let mut result = Reading::default();
    result.found.segments = vec![
        line("Speaker 1", "Hello."),
        line("Speaker 2", "Hi."),
        line("Speaker 3", "Bye."),
    ];
    let mut mine = result.found.clone();
    mine.segments[0].text = "Hello!".into();
    result.corrected = Some(mine);
    result.voices = vec![
        voice("Speaker 1", 0, 0.0, 20),
        voice("Speaker 2", 1, 0.0, 10),
        voice("Speaker 3", 0, 0.1, 10),
    ];
    let named = rename(&mut result, "Speaker 1", " Anna ").unwrap();
    assert_eq!(
        (named.name.as_str(), named.named_by),
        ("Anna", NamedBy::User)
    );
    assert_eq!(result.found.segments[0].speaker, "Anna");
    assert_eq!(result.shown().segments[0], line("Anna", "Hello!"));
    assert_eq!(result.voices[0].name, "Anna");

    let both = rename(&mut result, "Speaker 3", "Anna").unwrap();
    assert_eq!((both.seconds, result.voices.len()), (30, 2));
    assert!(both.print.like(&voice("", 0, 0.0, 1).print) > 0.99);
    assert_eq!(result.shown().segments[2].speaker, "Anna");
    assert!(rename(&mut result, "Speaker 9", "Bram").is_none());
    assert!(rename(&mut result, "Speaker 2", "  ").is_none());
    // Somebody whom the user put in a line, without a voice.
    result.corrected.as_mut().unwrap().segments[1].speaker = "Speaker 4".into();
    let new = rename(&mut result, "Speaker 4", "Chris").unwrap();
    assert!(!new.is_clear() && result.voices.len() == 3);
}

#[test]
fn a_voice_is_known_again_only_when_it_is_clear() {
    let folder = tempfile::tempdir().unwrap();
    let store = VoiceStore::new(folder.path());
    store.learn("r1", &voice("Bram", 2, 0.0, 30), true).unwrap();
    store.learn("r1", &voice("anna", 0, 0.0, 30), true).unwrap();
    store.learn("r1", &voice("Short", 4, 0.0, 2), true).unwrap();
    let people = store.read().unwrap();
    let names: Vec<_> = people.people.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["anna", "Bram"]);
    assert_eq!(people.recognise(&voice("", 0, 0.3, 20)), Some("anna"));
    assert_eq!(people.recognise(&voice("", 5, 0.0, 20)), None);
    assert_eq!(people.recognise(&voice("", 0, 0.0, 2)), None);
    // As much like the one as like the other.
    let between = Print::new(&[1.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
    let between = Voice {
        seconds: 20,
        print: between,
        ..Default::default()
    };
    assert_eq!(people.recognise(&between), None);
}

#[test]
fn a_corrected_name_takes_its_voice_along_and_everything_can_be_forgotten() {
    let folder = tempfile::tempdir().unwrap();
    let store = VoiceStore::new(folder.path());
    let names = || {
        let people = store.read().unwrap().people;
        let each = people.iter().map(|p| (p.name.clone(), p.recordings()));
        each.collect::<Vec<_>>()
    };
    store.learn("r1", &voice("Anna", 0, 0.0, 30), true).unwrap();
    store.learn("r1", &voice("Bram", 0, 0.0, 30), true).unwrap();
    assert_eq!(names(), [("Bram".into(), 1)]);
    store.learn("r2", &voice("Bram", 0, 0.1, 30), true).unwrap();
    store
        .learn("r3", &voice("Chris", 3, 0.0, 30), true)
        .unwrap();
    assert_eq!(names(), [("Bram".into(), 2), ("Chris".into(), 1)]);
    store.rename("Chris", "Bram").unwrap();
    assert_eq!(names(), [("Bram".into(), 3)]);
    store
        .learn("r3", &voice("Bram", 3, 0.0, 30), false)
        .unwrap();
    assert_eq!(names(), [("Bram".into(), 2)]);
    for n in 0..20 {
        let from = format!("more {n}");
        store.learn(&from, &voice("Bram", 0, 0.0, 9), true).unwrap();
    }
    assert_eq!(names(), [("Bram".into(), MOST_PRINTS)]);
    store.forget("Bram").unwrap();
    assert!(names().is_empty() && !folder.path().join("voices.json").exists());

    // A damaged file is never replaced without a word, but it can be thrown away.
    fs::write(folder.path().join("voices.json"), "{").unwrap();
    assert!(store.learn("r1", &voice("Anna", 0, 0.0, 30), true).is_err());
    store.forget_all().unwrap();
    assert!(names().is_empty());
}

#[test]
fn a_print_is_in_the_result_but_never_in_a_file_for_others() {
    let folder = tempfile::tempdir().unwrap();
    let store = ResultStore::new(folder.path());
    let new = store.add(Path::new("C:/call.m4a")).unwrap();
    let result = store
        .change(&new.id, |r| {
            r.found.segments = vec![line("Anna", "Hello.")];
            r.voices = vec![voice("Anna", 0, 0.0, 20)];
        })
        .unwrap();
    assert_eq!(store.get(&new.id).unwrap(), result);
    for format in Format::ALL {
        let text = format.write(&result);
        assert!(text.contains("Anna") && !text.contains("wespeaker"));
    }
}
