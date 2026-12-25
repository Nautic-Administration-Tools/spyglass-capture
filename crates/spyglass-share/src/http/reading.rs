//! Finds the link and the other texts in the reply of a server.
use super::{Answer, HttpDestination, ARRIVED};
use crate::template::{Reply, RequestValues, Template};
use spyglass_core::{job::JobContext, registry::Problem};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    time::{Duration, Instant},
};

/// For the patterns of the author. Ordinary ones need less than a millisecond.
const READING: Duration = Duration::from_secs(10);

/// The texts that a manifest asks for.
pub(super) struct Found {
    pub link: Option<String>,
    pub delete_link: Option<String>,
    pub error: Option<String>,
}

impl HttpDestination {
    /// Reads the reply on its own thread, because a pattern of the author can be slow.
    pub(super) fn read(
        &self,
        answer: Answer,
        values: &RequestValues,
        job: &JobContext,
    ) -> Result<Found, Problem> {
        let host = &self.spec.server.host;
        let reply = Arc::new(Reply {
            body: answer.body,
            headers: answer.headers,
            url: answer.url.into(),
            file_name: values.file_name.to_string(),
            settings: values.settings.clone(),
            stop: AtomicBool::new(false),
        });
        let response = self.spec.response.clone();
        let (send, receive) = mpsc::channel();
        let content = reply.clone();
        std::thread::spawn(move || {
            let read = |t: &Option<Template>| t.as_ref().and_then(|t| content.read(t));
            let _ = send.send(Found {
                link: content.read(&response.link),
                delete_link: read(&response.delete_link),
                error: read(&response.error),
            });
        });
        let deadline = Instant::now() + self.options.reply_timeout.min(READING);
        loop {
            match receive.recv_timeout(Duration::from_millis(20)) {
                Ok(found) => return Ok(found),
                Err(_) if job.cancelled() => {
                    reply.stop.store(true, Ordering::Relaxed);
                    return Err(Problem::new(
                        format!("Sharing was cancelled{ARRIVED}"),
                        format!("{host}: cancelled"),
                    ));
                }
                Err(mpsc::RecvTimeoutError::Timeout) if Instant::now() < deadline => {}
                Err(_) => {
                    reply.stop.store(true, Ordering::Relaxed);
                    return Err(Problem::new(
                        format!("The reply from {host} could not be read{ARRIVED}"),
                        format!("{host}: a pattern took too long"),
                    ));
                }
            }
        }
    }
}
