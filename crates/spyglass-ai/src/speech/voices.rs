//! Joins the voices of all blocks and tracks, and says who speaks at a moment. No engine here.
use super::{cut::RATE, engine::Speakers};
use serde::{Deserialize, Serialize};

const SECOND: usize = RATE as usize;
/// Long enough to compare voices in, and short enough for the memory.
const BLOCK: usize = 120 * SECOND;
/// What is left at the end is never a block too short to tell anything about.
const LAST: usize = 20 * SECOND;
/// More of one voice makes the print no better.
const ENOUGH: usize = 45 * SECOND;
/// How alike two voices must be to be one person. In meetings made of public recordings, with up to
/// six people and a noisy microphone, 0.45 and 0.5 found the right number each time.
const SAME: f32 = 0.47;
/// Shorter ones are not compared with each other. They go to the one they are most like.
const TOO_SHORT: f32 = 2.0;

/// A voice in one turn, or in one block.
struct Local {
    turns: Vec<(u64, u64)>,
    track: usize,
    seconds: f32,
    /// Of length one, or empty when there was too little to hear.
    print: Vec<f32>,
}

/// Collects a track in blocks.
#[derive(Default)]
pub struct Listener {
    locals: Vec<Local>,
    track: usize,
    waiting: Vec<f32>,
    /// Samples of this track before what waits.
    before: usize,
}

/// A voice of the whole recording.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Heard {
    pub seconds: u32,
    pub print: Vec<f32>,
}

/// Who speaks when, in milliseconds, for each track in the order of time.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Timeline {
    pub voices: Vec<Heard>,
    tracks: Vec<Vec<(u64, u64, usize)>>,
}

impl Listener {
    /// Takes in what follows. Says how many milliseconds of this track are done.
    pub fn feed(&mut self, engine: &Speakers, samples: &[f32]) -> Result<u64, String> {
        self.waiting.extend_from_slice(samples);
        while self.waiting.len() >= BLOCK + LAST {
            let rest = self.waiting.split_off(BLOCK);
            let block = std::mem::replace(&mut self.waiting, rest);
            self.block(engine, &block)?;
        }
        Ok(ms(self.before))
    }

    /// The track ends here. The next samples are those of another one.
    pub fn next_track(&mut self, engine: &Speakers) -> Result<(), String> {
        let last = std::mem::take(&mut self.waiting);
        if last.len() > SECOND / 2 {
            self.block(engine, &last)?;
        }
        self.before = 0;
        self.track += 1;
        Ok(())
    }

    fn block(&mut self, engine: &Speakers, samples: &[f32]) -> Result<(), String> {
        // Exact silence has no voices, and the model was not made for it.
        if samples.iter().any(|s| s.abs() > 0.0005) {
            let (before, track) = (self.before, self.track);
            let turns = engine.turns(samples)?.into_iter().map(|turn| {
                let sound = &samples[turn.clone()];
                let mut print = Vec::new();
                if sound.len() > SECOND / 2 {
                    print = unit(engine.print(&sound[..sound.len().min(ENOUGH)]));
                }
                Local {
                    turns: vec![(ms(before + turn.start), ms(before + turn.end))],
                    track,
                    seconds: sound.len() as f32 / SECOND as f32,
                    print,
                }
            });
            // First within the block, so that a day of talking is compared as fast as an hour.
            self.locals.extend(gather(turns.collect()));
        }
        self.before += samples.len();
        Ok(())
    }

    /// `count` is how many people there are, when the user knows.
    pub fn finish(self, count: Option<usize>) -> Timeline {
        let (labels, voices) = join(&self.locals, count);
        let mut tracks = vec![Vec::new(); self.track];
        for (local, label) in self.locals.iter().zip(labels) {
            let Some(label) = label else { continue };
            tracks[local.track].extend(local.turns.iter().map(|(from, to)| (*from, *to, label)));
        }
        tracks.iter_mut().for_each(|t| t.sort_unstable());
        Timeline { voices, tracks }
    }
}

fn ms(samples: usize) -> u64 {
    samples as u64 * 1000 / u64::from(RATE)
}

/// Puts the turns of one voice together. Those that are too short to compare stay on their own.
fn gather(turns: Vec<Local>) -> Vec<Local> {
    let groups = groups(&turns, None);
    let mut of: Vec<Option<usize>> = vec![None; turns.len()];
    let mut all: Vec<Local> = Vec::new();
    for group in groups {
        group.members.iter().for_each(|i| of[*i] = Some(all.len()));
        all.push(Local {
            turns: Vec::new(),
            track: turns[group.members[0]].track,
            seconds: 0.0,
            print: group.print,
        });
    }
    for (mut turn, of) in turns.into_iter().zip(of) {
        match of {
            Some(at) => {
                all[at].turns.append(&mut turn.turns);
                all[at].seconds += turn.seconds;
            }
            None => all.push(turn),
        }
    }
    all
}

fn unit(mut print: Vec<f32>) -> Vec<f32> {
    let size = print.iter().map(|v| v * v).sum::<f32>().sqrt();
    if !size.is_normal() {
        return Vec::new();
    }
    print.iter_mut().for_each(|v| *v /= size);
    print
}

fn like(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(a, b)| a * b).sum()
}

struct Group {
    members: Vec<usize>,
    /// The prints of the members, each as heavy as it is long.
    sum: Vec<f32>,
    print: Vec<f32>,
}

fn group(locals: &[Local], i: usize) -> Group {
    let weight = locals[i].seconds.min(30.0);
    Group {
        members: vec![i],
        print: locals[i].print.clone(),
        sum: locals[i].print.iter().map(|v| v * weight).collect(),
    }
}

/// Puts the most alike voices together until none are alike enough, or until there are `count`.
fn groups(locals: &[Local], count: Option<usize>) -> Vec<Group> {
    let clear = |l: &Local| !l.print.is_empty() && l.seconds >= TOO_SHORT;
    let mut groups: Vec<_> = (0..locals.len())
        .filter(|i| clear(&locals[*i]))
        .map(|i| group(locals, i))
        .collect();
    let most = count.map(|n| n.max(1));
    while groups.len() > most.unwrap_or(1) {
        let mut best = (f32::MIN, 0, 0);
        for a in 0..groups.len() {
            for b in a + 1..groups.len() {
                let alike = like(&groups[a].print, &groups[b].print);
                if alike > best.0 {
                    best = (alike, a, b);
                }
            }
        }
        // A number that the user gave is followed also when the voices are not much alike.
        if best.0 < SAME && most.is_none() {
            break;
        }
        let gone = groups.remove(best.2);
        let kept = &mut groups[best.1];
        kept.members.extend(gone.members);
        kept.sum
            .iter_mut()
            .zip(&gone.sum)
            .for_each(|(a, b)| *a += b);
        kept.print = unit(kept.sum.clone());
    }
    groups
}

/// Returns the voice of each, and all voices.
fn join(locals: &[Local], count: Option<usize>) -> (Vec<Option<usize>>, Vec<Heard>) {
    let mut groups = groups(locals, count);
    if groups.is_empty() {
        // Only short remarks: one of them is better than nothing to compare the others with.
        let heard = (0..locals.len()).filter(|i| !locals[*i].print.is_empty());
        let longest = heard.max_by(|a, b| locals[*a].seconds.total_cmp(&locals[*b].seconds));
        groups.extend(longest.map(|i| group(locals, i)));
    }
    let mut labels = vec![None; locals.len()];
    for (label, group) in groups.iter().enumerate() {
        group.members.iter().for_each(|i| labels[*i] = Some(label));
    }
    for (i, local) in locals.iter().enumerate() {
        if labels[i].is_none() && !local.print.is_empty() {
            let alike = |g: &Group| like(&g.print, &local.print);
            let best =
                (0..groups.len()).max_by(|a, b| alike(&groups[*a]).total_cmp(&alike(&groups[*b])));
            labels[i] = best;
        }
    }
    let mut seconds = vec![0.0; groups.len()];
    for (local, label) in locals.iter().zip(&labels) {
        if let Some(label) = label {
            seconds[*label] += local.seconds;
        }
    }
    let voices = groups.into_iter().zip(seconds).map(|(g, seconds)| Heard {
        seconds: seconds.round() as u32,
        print: g.print,
    });
    (labels, voices.collect())
}

impl Timeline {
    /// Who speaks at this moment. Somebody who was speaking goes on when two speak at once.
    pub fn at(&self, track: usize, ms: u64, before: Option<usize>) -> Option<usize> {
        /// A word can start a little before the turn that it belongs to.
        const NEAR: u64 = 1_000;
        let turns = self.tracks.get(track)?;
        let here = || turns.iter().filter(|t| t.0 <= ms && ms < t.1);
        if let Some(turn) = here().find(|t| Some(t.2) == before).or(here().next_back()) {
            return Some(turn.2);
        }
        let away = |t: &&(u64, u64, usize)| {
            if ms < t.0 {
                t.0 - ms
            } else {
                ms - t.1
            }
        };
        let near = turns.iter().min_by_key(away)?;
        (away(&near) <= NEAR).then_some(near.2)
    }

    /// Who speaks most between two moments, or else the one nearest to it.
    pub fn most(&self, track: usize, from: u64, to: u64) -> Option<usize> {
        let turns = self.tracks.get(track)?;
        let mut each = vec![0; self.voices.len()];
        for (start, end, voice) in turns {
            each[*voice] += (*end).min(to).saturating_sub((*start).max(from));
        }
        let best = (0..each.len()).max_by_key(|v| (each[*v], std::cmp::Reverse(*v)))?;
        if each[best] > 0 {
            return Some(best);
        }
        let away = |t: &&(u64, u64, usize)| t.0.saturating_sub(to) + from.saturating_sub(t.1);
        turns.iter().min_by_key(away).map(|t| t.2)
    }
}

#[cfg(test)]
pub(super) fn timeline(turns: &[(u64, u64, usize)]) -> Timeline {
    let count = turns.iter().map(|t| t.2 + 1).max().unwrap_or(0);
    Timeline {
        voices: vec![Heard::default(); count],
        tracks: vec![turns.to_vec()],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn local(track: usize, from: u64, seconds: f32, print: &[f32]) -> Local {
        Local {
            turns: vec![(from, from + (seconds * 1000.0) as u64)],
            track,
            seconds,
            print: unit(print.to_vec()),
        }
    }

    #[test]
    fn voices_of_blocks_and_tracks_become_people() {
        let locals = [
            local(0, 0, 40.0, &[1.0, 0.1, 0.0]),
            local(0, 40_000, 30.0, &[0.0, 1.0, 0.1]),
            local(0, 120_000, 20.0, &[0.9, 0.3, 0.1]),
            // Too short to be somebody of its own.
            local(1, 0, 1.0, &[0.2, 0.3, 0.9]),
            local(1, 5_000, 0.3, &[]),
            local(1, 9_000, 10.0, &[0.1, 0.9, 0.0]),
        ];
        let (labels, voices) = join(&locals, None);
        assert_eq!(labels, [Some(0), Some(1), Some(0), Some(1), None, Some(1)]);
        let seconds: Vec<_> = voices.iter().map(|v| v.seconds).collect();
        assert_eq!(seconds, [60, 41]);
        assert_eq!(join(&locals, Some(1)).1.len(), 1);
        // There are no more people than voices that can be compared.
        assert_eq!(join(&locals, Some(9)).1.len(), 4);
        assert!(join(&[], Some(2)).1.is_empty());
    }

    #[test]
    fn short_remarks_alone_are_one_voice() {
        let locals = [
            local(0, 0, 1.0, &[1.0, 0.0]),
            local(0, 2_000, 1.5, &[0.0, 1.0]),
        ];
        assert_eq!(join(&locals, None).0, [Some(0), Some(0)]);
    }

    #[test]
    fn a_moment_has_one_voice() {
        let line = timeline(&[(0, 4_000, 0), (3_000, 6_000, 1), (10_000, 12_000, 0)]);
        assert_eq!(line.at(0, 3_500, Some(0)), Some(0));
        assert_eq!(line.at(0, 3_500, None), Some(1));
        assert_eq!(line.at(0, 6_300, Some(1)), Some(1));
        assert_eq!(line.at(0, 8_000, Some(1)), None);
        assert_eq!(line.at(1, 0, None), None);
        assert_eq!(line.most(0, 2_000, 5_500), Some(1));
        assert_eq!(line.most(0, 9_000, 9_500), Some(0));
        assert_eq!(Timeline::default().most(0, 0, 1), None);
    }

    #[test]
    fn turns_of_one_voice_in_a_block_are_put_together() {
        let all = gather(vec![
            local(0, 0, 4.0, &[1.0, 0.1]),
            local(0, 4_000, 1.0, &[0.9, 0.2]),
            local(0, 5_000, 5.0, &[0.1, 1.0]),
            local(0, 10_000, 3.0, &[1.0, 0.2]),
        ]);
        let turns: Vec<_> = all.iter().map(|l| (l.turns.len(), l.seconds)).collect();
        assert_eq!(turns, [(2, 7.0), (1, 5.0), (1, 1.0)]);
        assert!(gather(Vec::new()).is_empty());
    }
}
