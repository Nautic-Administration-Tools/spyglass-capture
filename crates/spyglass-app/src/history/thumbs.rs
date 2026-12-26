//! Small pictures for the grid, made on other threads and kept in a limited number.
use crate::{picture, services::Services};
use eframe::egui::{Context, TextureHandle};
use spyglass_core::{
    history::{Entry, Kind},
    Bitmap,
};
use std::{
    collections::HashMap,
    io::ErrorKind,
    panic::{catch_unwind, AssertUnwindSafe},
    path::{Path, PathBuf},
    sync::{mpsc, Arc, Condvar, Mutex, PoisonError},
};

/// At most 320 x 200 pixels of 4 bytes each: 40 MB for the whole cache.
const KEEP: usize = 160;
const SIZE: (u32, u32) = (320, 200);
const THREADS: usize = 2;

#[derive(Clone)]
pub enum Thumb {
    Loading,
    Ready(TextureHandle),
    /// Ready, with changes from the editor. The file itself is still the original.
    Edited(TextureHandle),
    /// The file is not where it was.
    Missing,
    /// Not a picture, or damaged.
    NoPicture,
}

enum Made {
    /// True with changes from the editor.
    Picture(Bitmap, bool),
    Missing,
    NoPicture,
}

/// The capture, its file, and the round of `Thumbs`.
type Ask = (i64, PathBuf, u64);

#[derive(Default)]
struct Wanted {
    /// The last one is made first.
    list: Vec<Ask>,
    busy: Vec<i64>,
    stop: bool,
}

#[derive(Default)]
struct Desk {
    wanted: Mutex<Wanted>,
    bell: Condvar,
}

pub struct Thumbs {
    desk: Arc<Desk>,
    made: mpsc::Receiver<(Ask, Made)>,
    kept: HashMap<i64, Kept>,
    asked: Vec<Ask>,
    pass: u64,
    /// Goes up when the edits changed. What was asked before that is out of date.
    round: u64,
}

struct Kept {
    thumb: Thumb,
    /// Its file. The user can show where a capture is now.
    path: PathBuf,
    used: u64,
}

impl Thumbs {
    pub fn start(ctx: &Context, services: &Arc<Services>) -> Self {
        let desk = Arc::new(Desk::default());
        let (send, made) = mpsc::channel();
        for _ in 0..THREADS {
            let (desk, send, services) = (desk.clone(), send.clone(), services.clone());
            let (ctx, window) = (ctx.clone(), ctx.viewport_id());
            std::thread::spawn(move || {
                while let Some(ask) = desk.next() {
                    // A damaged file must not stop the pictures of all the others.
                    let made = catch_unwind(AssertUnwindSafe(|| make(&services, &ask.1)));
                    let made = made.unwrap_or(Made::NoPicture);
                    desk.done(ask.0);
                    if send.send((ask, made)).is_err() {
                        return;
                    }
                    ctx.request_repaint_of(window);
                }
            });
        }
        Self {
            desk,
            made,
            kept: HashMap::new(),
            asked: Vec::new(),
            pass: 0,
            round: 0,
        }
    }

    /// Call it before drawing.
    pub fn begin(&mut self, ctx: &Context) {
        self.pass += 1;
        while let Ok(((id, path, round), made)) = self.made.try_recv() {
            if round != self.round {
                continue;
            }
            let thumb = match made {
                Made::Picture(image, edited) => {
                    let texture = picture::texture(ctx, &format!("capture {id}"), &image);
                    match edited {
                        true => Thumb::Edited(texture),
                        false => Thumb::Ready(texture),
                    }
                }
                Made::Missing => Thumb::Missing,
                Made::NoPicture => Thumb::NoPicture,
            };
            let used = self.pass;
            self.kept.insert(id, Kept { thumb, path, used });
        }
    }

    /// The picture of a capture. A transcript has no file, so nothing is looked for.
    pub fn of(&mut self, entry: &Entry) -> Thumb {
        match entry.kind {
            Kind::Transcript => Thumb::NoPicture,
            _ => self.get(entry.id, &entry.path),
        }
    }

    pub fn get(&mut self, id: i64, path: &Path) -> Thumb {
        if let Some(kept) = self.kept.get_mut(&id).filter(|kept| kept.path == path) {
            kept.used = self.pass;
            return kept.thumb.clone();
        }
        self.kept.remove(&id);
        self.asked.push((id, path.to_path_buf(), self.round));
        Thumb::Loading
    }

    /// Without asking for it.
    pub fn known(&self, id: i64) -> Option<&Thumb> {
        self.kept.get(&id).map(|kept| &kept.thumb)
    }

    /// Call it after drawing. Pictures that scrolled away are no longer made.
    pub fn end(&mut self) {
        let mut wanted = self.desk.lock();
        self.asked.reverse();
        let busy = &wanted.busy;
        self.asked.retain(|(id, ..)| !busy.contains(id));
        wanted.list = std::mem::take(&mut self.asked);
        let any = !wanted.list.is_empty();
        drop(wanted);
        if any {
            self.desk.bell.notify_all();
        }
        if self.kept.len() > KEEP {
            let mut ages: Vec<_> = self.kept.values().map(|kept| kept.used).collect();
            ages.sort_unstable();
            let oldest = ages[ages.len() - KEEP];
            let now = self.pass;
            self.kept
                .retain(|_, kept| kept.used == now || kept.used > oldest);
        }
    }

    /// For another look at files that were away.
    pub fn look_again(&mut self) {
        self.kept
            .retain(|_, kept| matches!(kept.thumb, Thumb::Ready(_) | Thumb::Edited(_)));
    }

    pub fn forget_all(&mut self) {
        self.kept.clear();
        self.round += 1;
    }
}

impl Drop for Thumbs {
    fn drop(&mut self) {
        self.desk.lock().stop = true;
        self.desk.bell.notify_all();
    }
}

impl Desk {
    fn lock(&self) -> std::sync::MutexGuard<'_, Wanted> {
        self.wanted.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn next(&self) -> Option<Ask> {
        let mut wanted = self.lock();
        loop {
            if wanted.stop {
                return None;
            }
            if let Some(item) = wanted.list.pop() {
                wanted.busy.push(item.0);
                return Some(item);
            }
            wanted = self
                .bell
                .wait(wanted)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }

    fn done(&self, id: i64) {
        self.lock().busy.retain(|busy| *busy != id);
    }
}

/// A video, a sound recording or a document.
fn is_media(path: &Path) -> bool {
    let extension = path.extension();
    extension.is_some_and(|e| {
        ["mp4", "m4a", "pdf"]
            .iter()
            .any(|known| e.eq_ignore_ascii_case(known))
    })
}

/// The capture with its edits, so the list shows what Copy would copy.
fn make(services: &Services, path: &Path) -> Made {
    // These are large, and they are not decoded.
    if is_media(path) {
        return match path.exists() {
            true => Made::NoPicture,
            false => Made::Missing,
        };
    }
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == ErrorKind::NotFound => return Made::Missing,
        // A drive that is not connected gives other errors.
        Err(_) if !path.exists() => return Made::Missing,
        Err(_) => return Made::NoPicture,
    };
    let Ok(original) = spyglass_render::decode(&bytes) else {
        return Made::NoPicture;
    };
    drop(bytes);
    let (picture, edited) = match services.library.open(path) {
        Ok(edit) => {
            let drawn = picture::Finished::draw(&original, &edit.document, path);
            (drawn.image, !picture::is_untouched(&edit.document))
        }
        // What was hidden may be in it, and Copy refuses it as well.
        Err(_) => return Made::NoPicture,
    };
    Made::Picture(picture::shrink(&picture, SIZE.0, SIZE.1), edited)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{hidden, planner, World};

    #[test]
    fn the_cache_forgets_the_oldest_and_never_what_is_on_screen() {
        let world = World::new();
        let file = world.capture("one", &planner(0));
        let ctx = Context::default();
        let mut thumbs = Thumbs::start(&ctx, &world.services);
        for id in 0..KEEP as i64 + 40 {
            let kept = Kept {
                thumb: Thumb::NoPicture,
                path: file.clone(),
                used: id as u64,
            };
            thumbs.kept.insert(id, kept);
        }
        thumbs.pass = 1_000;
        thumbs.begin(&ctx);
        thumbs.get(3, &file);
        thumbs.end();
        assert!(thumbs.kept.len() <= KEEP + 1);
        assert!(thumbs.known(3).is_some() && thumbs.known(4).is_none());

        let wait = |thumbs: &mut Thumbs, id: i64, path: &Path| {
            for _ in 0..1000 {
                thumbs.begin(&ctx);
                let thumb = thumbs.get(id, path);
                thumbs.end();
                if !matches!(thumb, Thumb::Loading) {
                    return thumb;
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            panic!("no thumbnail");
        };
        let Thumb::Ready(texture) = wait(&mut thumbs, 9_001, &file) else {
            panic!("no picture");
        };
        assert_eq!(texture.resolution(), [320, 180]);
        let gone = file.with_file_name("gone.png");
        assert!(matches!(wait(&mut thumbs, 9_002, &gone), Thumb::Missing));
        std::fs::write(&gone, "no picture").unwrap();
        assert!(matches!(wait(&mut thumbs, 9_003, &gone), Thumb::NoPicture));
    }

    /// Draws until the thumbnail is there.
    fn made(thumbs: &mut Thumbs, ctx: &Context, id: i64, path: &Path) -> Thumb {
        for _ in 0..1000 {
            thumbs.begin(ctx);
            let thumb = thumbs.get(id, path);
            thumbs.end();
            if !matches!(thumb, Thumb::Loading) {
                return thumb;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("no thumbnail");
    }

    /// Waits until a thread made what was asked, without taking it.
    fn let_it_finish(thumbs: &Thumbs) {
        for _ in 0..1000 {
            std::thread::sleep(std::time::Duration::from_millis(5));
            let wanted = thumbs.desk.lock();
            if wanted.list.is_empty() && wanted.busy.is_empty() {
                return;
            }
        }
        panic!("the threads do not end");
    }

    /// The editor closes while a thread still draws the capture as it was before.
    #[test]
    fn a_picture_from_before_the_edits_is_not_kept() {
        let world = World::new();
        let file = world.capture("one", &planner(0));
        let ctx = Context::default();
        let mut thumbs = Thumbs::start(&ctx, &world.services);
        thumbs.begin(&ctx);
        thumbs.get(1, &file);
        thumbs.end();
        let_it_finish(&thumbs);
        let mut edit = world.services.library.open(&file).unwrap();
        edit.document = hidden();
        world.services.library.finish(&edit).unwrap();
        thumbs.forget_all();
        let thumb = made(&mut thumbs, &ctx, 1, &file);
        assert!(
            matches!(thumb, Thumb::Edited(_)),
            "it shows what was hidden"
        );
    }

    /// The list draws once more with the old path before it hears of the new one.
    #[test]
    fn a_capture_that_was_found_again_is_not_missing() {
        let world = World::new();
        let file = world.capture("one", &planner(0));
        let ctx = Context::default();
        let mut thumbs = Thumbs::start(&ctx, &world.services);
        let gone = file.with_file_name("gone.png");
        assert!(matches!(made(&mut thumbs, &ctx, 1, &gone), Thumb::Missing));
        assert!(matches!(made(&mut thumbs, &ctx, 1, &file), Thumb::Ready(_)));
    }

    /// Copy refuses such a capture, so the list must not show it as if nothing was hidden.
    #[test]
    fn unreadable_edits_give_no_picture() {
        let world = World::new();
        let file = world.capture("one", &planner(0));
        let mut edit = world.services.library.open(&file).unwrap();
        edit.document = hidden();
        world.services.library.finish(&edit).unwrap();
        std::fs::write(edit.file(), "{").unwrap();
        let ctx = Context::default();
        let mut thumbs = Thumbs::start(&ctx, &world.services);
        let thumb = made(&mut thumbs, &ctx, 1, &file);
        assert!(matches!(thumb, Thumb::NoPicture));
    }
}
