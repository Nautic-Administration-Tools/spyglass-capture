//! One piece of background work of a window.
use eframe::egui::Context;
use spyglass_core::{
    job::{Job, JobContext},
    registry::Problem,
};
use std::time::Instant;

/// Holds at most one job. Starting another one cancels the first.
pub struct Work<T>(Option<(Job<Result<T, Problem>>, Instant)>);

impl<T> Default for Work<T> {
    fn default() -> Self {
        Self(None)
    }
}

impl<T: Send + 'static> Work<T> {
    pub fn start(
        &mut self,
        ctx: &Context,
        work: impl FnOnce(&JobContext) -> Result<T, Problem> + Send + 'static,
    ) {
        // Named here, because the job ends on a thread that belongs to no window.
        let (ctx, window) = (ctx.clone(), ctx.viewport_id());
        let wake = move || ctx.request_repaint_of(window);
        let job = Job::start(JobContext::default(), wake, work);
        self.0 = Some((job, Instant::now()));
    }

    /// The result, once.
    pub fn take(&mut self) -> Option<Result<T, Problem>> {
        let (job, _) = self.0.as_ref()?;
        let result = match job.poll() {
            Ok(None) => return None,
            Ok(Some(result)) => result,
            Err(why) => Err(Problem::new(
                "Something went wrong in Spyglass. Your captures are safe. Try again.",
                why,
            )),
        };
        self.0 = None;
        Some(result)
    }
}

impl<T: Send + 'static> Work<T> {
    /// Leaves the result where it is until the window can use it.
    pub fn take_if(&mut self, ready: bool) -> Option<Result<T, Problem>> {
        ready.then(|| self.take()).flatten()
    }
}

impl<T> Work<T> {
    pub fn is_running(&self) -> bool {
        self.0.is_some()
    }
    pub fn percent(&self) -> u8 {
        self.0.as_ref().map_or(0, |(job, _)| job.percent())
    }
    pub fn seconds(&self) -> f32 {
        let started = self.0.as_ref().map(|(_, started)| started.elapsed());
        started.map_or(0.0, |time| time.as_secs_f32())
    }
    /// Asks the work to stop. Its result still arrives.
    pub fn cancel(&self) {
        if let Some((job, _)) = &self.0 {
            job.cancel();
        }
    }
    pub fn forget(&mut self) {
        self.0 = None;
    }
}
