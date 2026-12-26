//! The words of a recording and who says them.
use super::{language::language_of, speakers, threads, Engines, New, Room};
use crate::{
    child::Child,
    live::{Live, Step},
    speech,
};
use spyglass_core::ai::{Job, Part, Reading, VoiceStore, Want};
use spyglass_platform::work::Share;

impl Room<'_> {
    pub(super) fn transcribe(
        &self,
        job: &Job,
        earlier: Option<&Reading>,
        engines: &mut Engines,
        live: &mut Live,
        new: &mut New,
    ) -> Step<()> {
        let ai = self.paths.ai();
        let model = job.work.speech_model.unwrap_or(self.settings.speech_model);
        let [engine, silences, weights] = Part::of_speech(model);
        let language = job
            .work
            .language
            .as_ref()
            .unwrap_or(&self.settings.language);
        let mut tracks: Vec<_> = job
            .work
            .sources
            .iter()
            .filter(|(path, _)| path.is_file())
            .map(|(path, source)| (path.clone(), source.label().to_owned()))
            .collect();
        if tracks.len() < 2 {
            tracks = vec![(job.work.file.clone(), String::new())];
        }
        let ask = speech::Ask {
            engine: engine.folder(&ai),
            silences: silences.folder(&ai),
            model,
            model_folder: weights.folder(&ai),
            language: if model.takes_language() {
                language.clone()
            } else {
                String::new()
            },
            threads: threads(engines.speed),
            tracks,
            // What starts by itself goes on without it when it is not there.
            speakers: (self.settings.tell_speakers && Part::Speakers.is_ready(&ai)).then(|| {
                speech::AskSpeakers {
                    folder: Part::Speakers.folder(&ai),
                    count: job.work.speakers.map(usize::from),
                }
            }),
        };
        engines.vision = None;
        let mut child = match engines.speech.take() {
            Some(child) => child,
            None => Child::start("speech", Share::from(engines.speed))?,
        };
        // It is put back only when all went well: after a problem it starts again.
        let mut told = speech::hear(&mut child, &ask, live)?;
        engines.speech = Some(child);
        new.shown.language = match ask.language.is_empty() {
            true => {
                let words: Vec<_> = told.lines.iter().map(|l| &l.segment.text[..]).collect();
                language_of(&words.join("\n")).to_owned()
            }
            false => ask.language,
        };
        if let Some(why) = told.no_voices.take() {
            new.checks
                .push(format!("The speakers could not be told apart: {why}"));
        }
        let listened = !told.voices.is_empty();
        let store = VoiceStore::new(&ai);
        let people = self.settings.remember_voices.then(|| store.read());
        // A list that cannot be read costs the names, not the transcript. Settings say what is wrong.
        let people = people.and_then(Result::ok);
        let earlier = earlier.map_or(&[][..], |r| &r.voices[..]);
        (new.shown.segments, new.voices) = speakers::name(told, earlier, people.as_ref());
        if new.shown.segments.is_empty() {
            new.checks
                .push("No speech was found in this recording".into());
        }
        new.wants.push(Want::Transcript);
        new.made.engines.push(weights.about().name.into());
        if listened {
            new.made.engines.push(Part::Speakers.about().name.into());
        }
        Ok(())
    }
}
