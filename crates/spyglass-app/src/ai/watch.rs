//! Looks at files now and then on a thread of its own, and wakes the window only when something
//! changed. So a window shows progress without drawing all the time.
use eframe::egui::Context;
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    time::Duration,
};

pub(crate) struct Watch<T> {
    news: mpsc::Receiver<T>,
    latest: Option<T>,
    stop: Arc<AtomicBool>,
    thread: std::thread::Thread,
}

impl<T: Clone + PartialEq + Send + 'static> Watch<T> {
    pub fn start(
        ctx: &Context,
        every: Duration,
        mut read: impl FnMut() -> T + Send + 'static,
    ) -> Self {
        let (send, news) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let (ctx, window, stopped) = (ctx.clone(), ctx.viewport_id(), stop.clone());
        let thread = std::thread::spawn(move || {
            let mut last = None;
            while !stopped.load(Ordering::Relaxed) {
                let now = read();
                if last.as_ref() != Some(&now) {
                    last = Some(now.clone());
                    if send.send(now).is_err() {
                        return;
                    }
                    ctx.request_repaint_of(window);
                }
                std::thread::park_timeout(every);
            }
        });
        Self {
            news,
            latest: None,
            stop,
            thread: thread.thread().clone(),
        }
    }

    /// What was seen last. `None` before the first look.
    pub fn latest(&mut self) -> Option<&T> {
        while let Ok(value) = self.news.try_recv() {
            self.latest = Some(value);
        }
        self.latest.as_ref()
    }

    /// Looks again at once, after the window changed a file itself.
    pub fn again(&self) {
        self.thread.unpark();
    }
}

impl<T> Drop for Watch<T> {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.thread.unpark();
    }
}
