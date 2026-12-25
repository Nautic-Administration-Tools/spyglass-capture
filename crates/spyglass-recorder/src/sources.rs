//! The chosen sound sources while they are open. A source never stops a recording: what fails or
//! is missing is tried again, and a default device is followed when it changes.
use spyglass_core::audio::AudioSource;
use spyglass_platform::recording::{Flow, Packet, Program, Sound, SoundSystem, Watch, SECOND};
use std::{collections::HashSet, rc::Rc};

/// How often a device is looked at, and how often the programs are for an app that is missing.
const DEVICE_LOOK: i64 = SECOND;
const APP_LOOK: i64 = 2 * SECOND;
/// An app whose end is watched needs the list only to find a second copy of it.
const WATCHED_LOOK: i64 = 10 * SECOND;
/// More packets than this in one go would mean that a device never runs dry.
const MOST_PACKETS: usize = 2_000;

#[derive(Clone, PartialEq, Eq)]
enum Key {
    Device(String),
    Process(u32),
}

struct Open {
    key: Key,
    /// Its number for the mixer.
    slot: usize,
    sound: Box<dyn Sound>,
    /// For the process of an app, when the system can tell its end.
    watch: Option<Box<dyn Watch>>,
}

struct Channel {
    source: AudioSource,
    open: Vec<Open>,
    next_look: i64,
    /// The program runs, but its sound could not be opened.
    refused: bool,
    peak: u16,
}

pub struct Sources {
    system: Rc<dyn SoundSystem>,
    channels: Vec<Channel>,
    used: Vec<bool>,
    /// Every read goes into this one.
    packet: Packet,
}

impl Sources {
    /// Opens what it can at once.
    pub fn new(system: Rc<dyn SoundSystem>, list: &[AudioSource], now: i64) -> Self {
        let channels = list
            .iter()
            .map(|source| Channel {
                source: source.clone(),
                open: Vec::new(),
                next_look: now,
                refused: false,
                peak: 0,
            })
            .collect();
        let mut sources = Self {
            system,
            channels,
            used: Vec::new(),
            packet: Packet::default(),
        };
        sources.look(now);
        sources
    }

    pub fn len(&self) -> usize {
        self.channels.len()
    }

    pub fn is_empty(&self) -> bool {
        self.channels.is_empty()
    }

    pub fn source(&self, i: usize) -> &AudioSource {
        &self.channels[i].source
    }

    /// Opens, closes and follows. Each source is looked at only when it is due.
    pub fn look(&mut self, now: i64) {
        let mut programs: Option<Vec<Program>> = None;
        for channel in &mut self.channels {
            let before = channel.open.len();
            let used = &mut self.used;
            channel.open.retain(|o| {
                let ended = o.watch.as_ref().is_some_and(|w| w.ended());
                if ended {
                    used[o.slot] = false;
                }
                !ended
            });
            if channel.open.len() < before {
                channel.next_look = now;
            }
            if now < channel.next_look {
                continue;
            }
            let system = &*self.system;
            let used = &mut self.used;
            let app = matches!(channel.source, AudioSource::App { .. });
            channel.next_look = now + if app { APP_LOOK } else { DEVICE_LOOK };
            let (flow, wanted) = match &channel.source {
                AudioSource::DefaultSpeakers => {
                    (Flow::Speakers, system.default_device(Flow::Speakers))
                }
                AudioSource::DefaultMicrophone => {
                    (Flow::Microphone, system.default_device(Flow::Microphone))
                }
                AudioSource::Speakers { id, .. } => (Flow::Speakers, Some(id.clone())),
                AudioSource::Microphone { id, .. } => (Flow::Microphone, Some(id.clone())),
                AudioSource::App { program, .. } => {
                    let all = programs.get_or_insert_with(|| system.programs().unwrap_or_default());
                    follow_app(channel, system, used, &roots(all, program));
                    let watched = channel.open.iter().all(|o| o.watch.is_some());
                    if watched && !channel.open.is_empty() && !channel.refused {
                        channel.next_look = now + WATCHED_LOOK;
                    }
                    continue;
                }
            };
            let Some(id) = wanted else {
                close(&mut channel.open, used, |_| false);
                continue;
            };
            let key = Key::Device(id.clone());
            if channel.open.iter().any(|o| o.key == key) {
                continue;
            }
            // The old one stays until the new one works.
            match system.open_device(flow, &id) {
                Ok(sound) => {
                    close(&mut channel.open, used, |_| false);
                    let slot = take_slot(used);
                    channel.open.push(Open {
                        key,
                        slot,
                        sound,
                        watch: None,
                    });
                }
                Err(e) => eprintln!("A sound device could not be opened: {e:#}"),
            }
        }
    }

    /// Takes all waiting sound: `each` gets the number of the source, the one for the mixer, and
    /// the packet.
    pub fn read(&mut self, now: i64, mut each: impl FnMut(usize, usize, &Packet)) {
        let packet = &mut self.packet;
        for (i, channel) in self.channels.iter_mut().enumerate() {
            let (used, peak) = (&mut self.used, &mut channel.peak);
            let before = channel.open.len();
            channel.open.retain_mut(|open| {
                for _ in 0..MOST_PACKETS {
                    match open.sound.read_into(packet) {
                        Ok(true) => {
                            let loudest = packet.samples.iter().map(|s| s.unsigned_abs()).max();
                            *peak = (*peak).max(loudest.unwrap_or(0));
                            each(i, open.slot, packet);
                        }
                        Ok(false) => break,
                        Err(e) => {
                            eprintln!("A sound device stopped: {e:#}");
                            used[open.slot] = false;
                            return false;
                        }
                    }
                }
                true
            });
            if channel.open.len() < before {
                channel.next_look = channel.next_look.min(now + DEVICE_LOOK);
            }
        }
    }

    /// The loudest sample of each source since the last call, 0 to 100.
    pub fn levels(&mut self) -> Vec<u8> {
        self.channels
            .iter_mut()
            .map(|c| level(std::mem::take(&mut c.peak)))
            .collect()
    }

    /// What is missing now, in words for the user. Without a full stop.
    pub fn missing(&self) -> Option<String> {
        let (mut silent, mut waiting) = (Vec::new(), Vec::new());
        for channel in self.channels.iter().filter(|c| c.open.is_empty()) {
            let name = match &channel.source {
                AudioSource::DefaultSpeakers => "the sound of the computer",
                AudioSource::DefaultMicrophone => "your microphone",
                other => other.label(),
            };
            match channel.source {
                AudioSource::App { .. } if !channel.refused => waiting.push(name),
                _ => silent.push(name),
            }
        }
        let mut parts = Vec::new();
        if !silent.is_empty() {
            parts.push(format!("No sound from {}", list(&silent)));
        }
        if !waiting.is_empty() {
            parts.push(format!("Waiting for {} to start", list(&waiting)));
        }
        (!parts.is_empty()).then(|| parts.join(". "))
    }
}

fn list(names: &[&str]) -> String {
    match names {
        [first @ .., last] if !first.is_empty() => format!("{} and {last}", first.join(", ")),
        _ => names.concat(),
    }
}

/// A scale like decibels, so speech shows: -60 dB and less is 0, full is 100.
pub fn level(peak: u16) -> u8 {
    if peak == 0 {
        return 0;
    }
    let db = 20.0 * (f32::from(peak) / 32_768.0).log10();
    ((db + 60.0) / 60.0 * 100.0).round().clamp(0.0, 100.0) as u8
}

fn take_slot(used: &mut Vec<bool>) -> usize {
    let slot = used.iter().position(|u| !u).unwrap_or(used.len());
    if slot == used.len() {
        used.push(false);
    }
    used[slot] = true;
    slot
}

fn close(open: &mut Vec<Open>, used: &mut [bool], keep: impl Fn(&Key) -> bool) {
    open.retain(|o| {
        let keep = keep(&o.key);
        if !keep {
            used[o.slot] = false;
        }
        keep
    });
}

/// One stream for each tree of the program.
fn follow_app(
    channel: &mut Channel,
    system: &dyn SoundSystem,
    used: &mut Vec<bool>,
    roots: &[u32],
) {
    close(
        &mut channel.open,
        used,
        |key| matches!(key, Key::Process(p) if roots.contains(p)),
    );
    channel.refused = false;
    for &root in roots {
        let key = Key::Process(root);
        if channel.open.iter().any(|o| o.key == key) {
            continue;
        }
        match system.open_program(root) {
            Ok(sound) => {
                let slot = take_slot(used);
                channel.open.push(Open {
                    key,
                    slot,
                    sound,
                    watch: system.watch(root),
                });
            }
            Err(e) => {
                eprintln!("The sound of an app could not be opened: {e:#}");
                channel.refused = true;
            }
        }
    }
}

/// The processes of a program that have no process of the same program above them.
pub fn roots(all: &[Program], file: &str) -> Vec<u32> {
    let named = |p: &Program| p.file.eq_ignore_ascii_case(file);
    all.iter()
        .filter(|p| named(p))
        .filter(|p| {
            let (mut above, mut seen) = (p.parent, HashSet::from([p.process]));
            // A number can be reused, so the chain could go round.
            while seen.insert(above) {
                match all.iter().find(|q| q.process == above) {
                    Some(q) if named(q) => return false,
                    Some(q) => above = q.parent,
                    None => break,
                }
            }
            true
        })
        .map(|p| p.process)
        .collect()
}
