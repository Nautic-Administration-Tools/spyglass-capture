//! For the window where the user chooses: what there is, and how loud the chosen sources are.
//! Writes no file.
use super::{Every, Tell, LEVELS};
use crate::{listing::Listing, sources::Sources, Devices};
use anyhow::Result;
use spyglass_core::recording::{Report, Request};
use spyglass_platform::recording::SECOND;
use std::sync::mpsc::{Receiver, RecvTimeoutError};

/// Gives the request that starts a recording, or `None` when it is time to end.
pub(crate) fn choose(
    asked: Vec<spyglass_core::audio::AudioSource>,
    requests: &Receiver<Request>,
    tell: &mut Tell,
    devices: &mut dyn Devices,
) -> Result<Option<Request>> {
    let system = devices.sounds()?;
    let clock = devices.clock();
    let mut listing = Listing::default();
    // The devices are there at once. The apps take longer and follow.
    let mut found = listing.devices(&*system);
    tell(&Report::Sources {
        found: found.clone(),
    });
    let mut sources = Sources::new(system.clone(), &asked, clock.now());
    let all = listing.found(&*system);
    if all != found {
        found = all;
        tell(&Report::Sources {
            found: found.clone(),
        });
    }
    let mut look = Every::new(&clock, 2 * SECOND);
    let mut levels = Every::new(&clock, LEVELS);
    loop {
        match requests.recv_timeout(levels.left()) {
            Ok(Request::Listen { sources: asked }) => {
                sources = Sources::new(system.clone(), &asked, clock.now());
            }
            Ok(next @ (Request::Start(_) | Request::StartAudio(_))) => return Ok(Some(next)),
            Ok(Request::Stop | Request::Discard) | Err(RecvTimeoutError::Disconnected) => {
                return Ok(None)
            }
            Ok(Request::Pause | Request::Resume | Request::Cameras)
            | Ok(Request::Go)
            | Err(RecvTimeoutError::Timeout) => {}
        }
        let now = clock.now();
        sources.look(now);
        sources.read(now, |_, _, _| {});
        if levels.due() {
            tell(&Report::Levels {
                levels: sources.levels(),
            });
        }
        if look.due() {
            let newest = listing.found(&*system);
            if newest != found {
                found = newest;
                tell(&Report::Sources {
                    found: found.clone(),
                });
            }
        }
    }
}
