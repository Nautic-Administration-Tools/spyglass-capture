//! Handwriting on a page that is read quickly. Windows reads the print, and the vision model only the
//! pieces that Windows left out, which takes seconds and not minutes.
use super::{threads, Engines, Look, Room};
use crate::{
    ask,
    live::{Live, Step, Trouble},
    read::Note,
    vision::Vision,
};
use spyglass_core::ai::{output::markdown, Page, Part};
use spyglass_platform::work::Share;

const DOUBT: &str = "The handwriting may hold mistakes";
/// A whole archive of forms is work for careful reading.
const MOST: usize = 60;

impl Room<'_> {
    pub(super) fn has_vision(&self) -> bool {
        let ai = self.paths.ai();
        Part::OF_VISION.iter().all(|p| p.is_ready(&ai))
    }

    /// Starts the model when it is not there.
    pub(super) fn vision<'e>(
        &self,
        engines: &'e mut Engines,
        live: &mut Live,
    ) -> Step<&'e mut Vision> {
        engines.speech = None;
        if engines.vision.is_none() {
            let (ai, card) = (self.paths.ai(), self.settings.use_graphics_card);
            let (share, threads) = (Share::from(engines.speed), threads(engines.speed));
            engines.vision = Some(Vision::start(&ai, card, share, threads, live)?);
        }
        engines.vision.as_mut().ok_or(Trouble::Cancelled)
    }

    /// Adds the handwriting to its page. When that is not possible, the page keeps the remark that
    /// something was not read. True when the model did something.
    pub(super) fn read_notes(
        &self,
        task: &Look,
        pages: &mut [Page],
        notes: Vec<Vec<Note>>,
        engines: &mut Engines,
        live: &mut Live,
    ) -> Step<bool> {
        let whole = notes.iter().map(Vec::len).sum::<usize>().min(MOST);
        let by_itself = !task.job.work.by_hand();
        if whole == 0 || !(engines.has_vision() || crate::work::fits_vision(by_itself)) {
            return Ok(false);
        }
        let reader = match self.vision(engines, live) {
            Ok(reader) => reader,
            Err(Trouble::Cancelled) => return Err(Trouble::Cancelled),
            Err(problem) => {
                eprintln!("{problem}");
                return Ok(false);
            }
        };
        let mut done = 0;
        for (page, notes) in pages.iter_mut().zip(notes) {
            let (mut above, mut below) = (Vec::new(), Vec::new());
            for note in notes.into_iter().take(MOST - done) {
                live.tell("Reading handwriting", done as u64, whole as u64);
                done += 1;
                match ask::read_note(reader, note.picture, live) {
                    Ok(text) if text.is_empty() => {}
                    Ok(text) if note.above => above.extend(markdown::read(&text)),
                    Ok(text) => below.extend(markdown::read(&text)),
                    Err(Trouble::Cancelled) => return Err(Trouble::Cancelled),
                    // The print of the page is there, and the remark stays.
                    Err(problem) => eprintln!("{problem}"),
                }
            }
            if !(above.is_empty() && below.is_empty()) {
                above.append(&mut page.blocks);
                above.append(&mut below);
                (page.blocks, page.check) = (above, Some(DOUBT.into()));
            }
        }
        Ok(true)
    }
}
