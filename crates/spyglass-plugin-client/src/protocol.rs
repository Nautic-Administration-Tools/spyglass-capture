//! The messages between Spyglass and `spyglass-plugin-worker`, over stdin and stdout.
//!
//! A frame is a 32-bit little-endian payload length, one byte for the kind, and the payload.
//! Both sides refuse unknown kinds, wrong lengths, left-over bytes and values out of range.
//! After such an error the stream cannot be trusted, so the connection ends.
//!
//! ```text
//! client: Hello                                  worker: Hello
//! client: Check, module blocks                   worker: Done or Failed
//! client: Run, module blocks, pixel blocks       worker: Progress..., then Done, pixel blocks
//!                                                        or Failed
//! client: Cancel, at any moment after Run        worker: Failed (or Done, when it was too late)
//! ```
use std::{
    io::{self, Read, Write},
    time::Duration,
};

/// Raise this for every change to the frames.
pub const VERSION: u16 = 1;
const MAGIC: [u8; 4] = *b"SPGW";

/// The longest payload. Larger data travels in several blocks.
pub const MAX_BLOCK: usize = 1 << 20;
pub const MAX_MODULE: usize = 16 << 20;
/// The same limits as the image decoder.
pub const MAX_SIDE: u32 = 65_535;
pub const MAX_PIXELS: u64 = 150_000_000;
/// No request can ask for more memory than this.
pub const MAX_MEMORY: u32 = 256 << 20;
pub const MAX_ITEMS: usize = 256;
pub const MAX_NAME: usize = 128;
pub const MAX_TEXT: usize = 64 << 10;
pub const MAX_DETAIL: usize = 1024;

#[derive(Clone, Debug, PartialEq)]
pub enum Setting {
    /// Also a toggle (0 or 1) and a colour (0xRRGGBBAA).
    Number(f64),
    Text(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    pub id: u32,
    pub module: u32,
    pub effect: String,
    pub width: u32,
    pub height: u32,
    /// The effect accepts separate calls for separate rows.
    pub parallel: bool,
    pub time_limit: Duration,
    pub memory_limit: u32,
    pub settings: Vec<(String, Setting)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Check {
    pub id: u32,
    pub module: u32,
    pub effects: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Reason {
    Cancelled = 1,
    TimeLimit,
    Memory,
    /// The effect did something invalid or reported a problem.
    Crashed,
    /// Not a module that Spyglass runs, such as one with a foreign import.
    Refused,
    /// Made for a later plugin interface.
    NeedsNewer,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Frame {
    Hello {
        version: u16,
        idle: Duration,
    },
    Check(Check),
    Run(Run),
    Block(Vec<u8>),
    Cancel {
        id: u32,
    },
    Progress {
        id: u32,
        percent: u8,
    },
    Done {
        id: u32,
    },
    Failed {
        id: u32,
        reason: Reason,
        detail: String,
    },
}

fn invalid(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, format!("invalid frame: {what}"))
}

impl Frame {
    fn encode(&self) -> io::Result<(u8, Vec<u8>)> {
        let mut out = Out(Vec::new());
        let kind = match self {
            Self::Hello { version, idle } => {
                out.0.extend(MAGIC);
                out.0.extend(version.to_le_bytes());
                out.millis(*idle);
                1
            }
            Self::Check(check) => {
                out.u32(check.id);
                out.u32(check.module);
                out.count(check.effects.len())?;
                for effect in &check.effects {
                    out.text(effect, MAX_NAME)?;
                }
                2
            }
            Self::Run(run) => {
                out.u32(run.id);
                out.u32(run.module);
                out.text(&run.effect, MAX_NAME)?;
                out.u32(run.width);
                out.u32(run.height);
                out.0.push(run.parallel as u8);
                out.millis(run.time_limit);
                out.u32(run.memory_limit);
                out.count(run.settings.len())?;
                for (id, value) in &run.settings {
                    out.text(id, MAX_NAME)?;
                    match value {
                        Setting::Number(number) => {
                            out.0.push(0);
                            out.0.extend(number.to_le_bytes());
                        }
                        Setting::Text(text) => {
                            out.0.push(1);
                            out.text(text, MAX_TEXT)?;
                        }
                    }
                }
                3
            }
            Self::Block(bytes) => {
                out.0.extend(bytes);
                4
            }
            Self::Cancel { id } => {
                out.u32(*id);
                5
            }
            Self::Progress { id, percent } => {
                out.u32(*id);
                out.0.push(*percent);
                6
            }
            Self::Done { id } => {
                out.u32(*id);
                7
            }
            Self::Failed { id, reason, detail } => {
                out.u32(*id);
                out.0.push(*reason as u8);
                out.text(shorten(detail), MAX_DETAIL)?;
                8
            }
        };
        Ok((kind, out.0))
    }

    fn decode(kind: u8, payload: Vec<u8>) -> io::Result<Self> {
        if kind == 4 {
            return match payload.is_empty() {
                true => Err(invalid("empty block")),
                false => Ok(Self::Block(payload)),
            };
        }
        let mut input = In(&payload);
        let frame = match kind {
            1 => {
                if input.take(4)? != MAGIC {
                    return Err(invalid("not a Spyglass worker"));
                }
                let version = u16::from_le_bytes(input.array()?);
                Self::Hello {
                    version,
                    idle: input.millis()?,
                }
            }
            2 => {
                let (id, module) = (input.u32()?, input.module()?);
                let count = input.count()?;
                let effects = (0..count).map(|_| input.name()).collect::<Result<_, _>>()?;
                Self::Check(Check {
                    id,
                    module,
                    effects,
                })
            }
            3 => Self::Run(input.run()?),
            5 => Self::Cancel { id: input.u32()? },
            6 => {
                let (id, percent) = (input.u32()?, input.u8()?);
                if percent > 100 {
                    return Err(invalid("percentage"));
                }
                Self::Progress { id, percent }
            }
            7 => Self::Done { id: input.u32()? },
            8 => Self::Failed {
                id: input.u32()?,
                reason: match input.u8()? {
                    1 => Reason::Cancelled,
                    2 => Reason::TimeLimit,
                    3 => Reason::Memory,
                    4 => Reason::Crashed,
                    5 => Reason::Refused,
                    6 => Reason::NeedsNewer,
                    _ => return Err(invalid("reason")),
                },
                detail: input.text(MAX_DETAIL)?,
            },
            _ => return Err(invalid("unknown kind")),
        };
        match input.0.is_empty() {
            true => Ok(frame),
            false => Err(invalid("left-over bytes")),
        }
    }

    pub fn write(&self, to: &mut impl Write) -> io::Result<()> {
        let (kind, payload) = self.encode()?;
        write_raw(to, kind, &payload)?;
        to.flush()
    }

    /// `Ok(None)` when the stream ended between two frames.
    pub fn read(from: &mut impl Read) -> io::Result<Option<Self>> {
        let mut head = [0; 5];
        loop {
            match from.read(&mut head[..1]) {
                Ok(0) => return Ok(None),
                Ok(_) => break,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
        from.read_exact(&mut head[1..])?;
        let length = u32::from_le_bytes([head[0], head[1], head[2], head[3]]) as usize;
        // Checked before the memory is reserved.
        if length > MAX_BLOCK {
            return Err(invalid("too long"));
        }
        let mut payload = vec![0; length];
        from.read_exact(&mut payload)?;
        Self::decode(head[4], payload).map(Some)
    }
}

fn write_raw(to: &mut impl Write, kind: u8, payload: &[u8]) -> io::Result<()> {
    if payload.len() > MAX_BLOCK {
        return Err(invalid("too long"));
    }
    let mut head = [0; 5];
    head[..4].copy_from_slice(&(payload.len() as u32).to_le_bytes());
    head[4] = kind;
    to.write_all(&head)?;
    to.write_all(payload)
}

/// Writes one block without copying it first. `bytes` holds at most `MAX_BLOCK`.
pub fn write_block(to: &mut impl Write, bytes: &[u8]) -> io::Result<()> {
    write_raw(to, 4, bytes)?;
    to.flush()
}

/// Adds a block to data of a known total length. True when the data is complete.
pub fn collect(data: &mut Vec<u8>, block: &[u8], total: usize) -> io::Result<bool> {
    if block.len() > total - data.len() {
        return Err(invalid("more data than announced"));
    }
    data.extend_from_slice(block);
    Ok(data.len() == total)
}

pub fn image_size(width: u32, height: u32) -> Option<usize> {
    let fits = width.min(height) > 0
        && width.max(height) <= MAX_SIDE
        && width as u64 * height as u64 <= MAX_PIXELS;
    fits.then(|| width as usize * height as usize * 4)
}

fn shorten(text: &str) -> &str {
    let mut end = text.len().min(MAX_DETAIL);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

struct Out(Vec<u8>);

impl Out {
    fn u32(&mut self, value: u32) {
        self.0.extend(value.to_le_bytes());
    }
    fn millis(&mut self, value: Duration) {
        self.u32(value.as_millis().clamp(1, u32::MAX as u128) as u32);
    }
    fn count(&mut self, count: usize) -> io::Result<()> {
        if count > MAX_ITEMS {
            return Err(invalid("too many items"));
        }
        self.u32(count as u32);
        Ok(())
    }
    fn text(&mut self, text: &str, limit: usize) -> io::Result<()> {
        if text.len() > limit {
            return Err(invalid("text too long"));
        }
        self.u32(text.len() as u32);
        self.0.extend(text.as_bytes());
        Ok(())
    }
}

struct In<'a>(&'a [u8]);

impl<'a> In<'a> {
    fn take(&mut self, count: usize) -> io::Result<&'a [u8]> {
        if count > self.0.len() {
            return Err(invalid("too short"));
        }
        let (part, rest) = self.0.split_at(count);
        self.0 = rest;
        Ok(part)
    }
    fn array<const N: usize>(&mut self) -> io::Result<[u8; N]> {
        let part = self.take(N)?;
        part.try_into().map_err(|_| invalid("too short"))
    }
    fn u8(&mut self) -> io::Result<u8> {
        Ok(self.array::<1>()?[0])
    }
    fn u32(&mut self) -> io::Result<u32> {
        Ok(u32::from_le_bytes(self.array()?))
    }
    fn millis(&mut self) -> io::Result<Duration> {
        match self.u32()? {
            0 => Err(invalid("no time")),
            value => Ok(Duration::from_millis(value as u64)),
        }
    }
    fn count(&mut self) -> io::Result<usize> {
        let count = self.u32()? as usize;
        match count <= MAX_ITEMS {
            true => Ok(count),
            false => Err(invalid("too many items")),
        }
    }
    fn module(&mut self) -> io::Result<u32> {
        let size = self.u32()?;
        match (1..=MAX_MODULE).contains(&(size as usize)) {
            true => Ok(size),
            false => Err(invalid("module size")),
        }
    }
    fn text(&mut self, limit: usize) -> io::Result<String> {
        let length = self.u32()? as usize;
        if length > limit {
            return Err(invalid("text too long"));
        }
        let text = std::str::from_utf8(self.take(length)?);
        Ok(text.map_err(|_| invalid("text"))?.to_owned())
    }
    fn name(&mut self) -> io::Result<String> {
        self.text(MAX_NAME)
    }
    fn flag(&mut self) -> io::Result<bool> {
        match self.u8()? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(invalid("flag")),
        }
    }
    fn run(&mut self) -> io::Result<Run> {
        let run = Run {
            id: self.u32()?,
            module: self.module()?,
            effect: self.name()?,
            width: self.u32()?,
            height: self.u32()?,
            parallel: self.flag()?,
            time_limit: self.millis()?,
            memory_limit: self.u32()?,
            settings: (0..self.count()?)
                .map(|_| {
                    let id = self.name()?;
                    let value = match self.flag()? {
                        false => Setting::Number(f64::from_le_bytes(self.array()?)),
                        true => Setting::Text(self.text(MAX_TEXT)?),
                    };
                    Ok((id, value))
                })
                .collect::<io::Result<_>>()?,
        };
        if image_size(run.width, run.height).is_none() {
            return Err(invalid("image size"));
        }
        if run.memory_limit > MAX_MEMORY {
            return Err(invalid("memory limit"));
        }
        if run
            .settings
            .iter()
            .any(|(_, v)| matches!(v, Setting::Number(n) if !n.is_finite()))
        {
            return Err(invalid("number"));
        }
        Ok(run)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run() -> Run {
        Run {
            id: 7,
            module: 8,
            effect: "warm".into(),
            width: 3,
            height: 2,
            parallel: true,
            time_limit: Duration::from_secs(15),
            memory_limit: MAX_MEMORY,
            settings: vec![
                ("strength".into(), Setting::Number(40.5)),
                ("note".into(), Setting::Text("é".into())),
            ],
        }
    }
    fn all() -> Vec<Frame> {
        vec![
            Frame::Hello {
                version: VERSION,
                idle: Duration::from_secs(60),
            },
            Frame::Check(Check {
                id: 1,
                module: 9,
                effects: vec!["a".into(), "b".into()],
            }),
            Frame::Run(run()),
            Frame::Block(vec![1, 2, 3]),
            Frame::Cancel { id: 7 },
            Frame::Progress {
                id: 7,
                percent: 100,
            },
            Frame::Done { id: 7 },
            Frame::Failed {
                id: 7,
                reason: Reason::Memory,
                detail: "limit".into(),
            },
        ]
    }
    fn bytes(frame: &Frame) -> Vec<u8> {
        let mut out = Vec::new();
        frame.write(&mut out).unwrap();
        out
    }

    #[test]
    fn frames_survive_the_journey() {
        let stream: Vec<u8> = all().iter().flat_map(bytes).collect();
        let mut input = &stream[..];
        for frame in all() {
            assert_eq!(Frame::read(&mut input).unwrap(), Some(frame));
        }
        assert_eq!(Frame::read(&mut input).unwrap(), None);
    }

    #[test]
    fn every_cut_and_every_extra_byte_is_refused() {
        for frame in all() {
            let whole = bytes(&frame);
            for cut in 1..whole.len() {
                assert!(Frame::read(&mut &whole[..cut]).is_err(), "{frame:?} {cut}");
            }
            if matches!(frame, Frame::Block(_)) {
                continue;
            }
            for length in 0..whole.len() - 5 {
                let mut short = whole[..5 + length].to_vec();
                short[..4].copy_from_slice(&(length as u32).to_le_bytes());
                assert!(Frame::read(&mut &short[..]).is_err(), "{frame:?} {length}");
            }
            let mut long = whole.clone();
            long.push(0);
            long[..4].copy_from_slice(&((whole.len() - 4) as u32).to_le_bytes());
            assert!(Frame::read(&mut &long[..]).is_err(), "{frame:?}");
        }
    }

    #[test]
    fn changed_bytes_never_panic() {
        for frame in all() {
            let whole = bytes(&frame);
            for i in 0..whole.len() {
                for value in [0, 1, 0x7f, 0x80, 0xff] {
                    let mut changed = whole.clone();
                    changed[i] = value;
                    let _ = Frame::read(&mut &changed[..]);
                }
            }
        }
    }

    #[test]
    fn oversized_and_unknown_frames_are_refused() {
        // Only the header exists: the length must be refused before the payload is read.
        let error = Frame::read(&mut &[0xff, 0xff, 0xff, 0xff, 4][..]).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert!(Frame::read(&mut &[0, 0, 0, 0, 99][..]).is_err());
        assert!(Frame::read(&mut &[0, 0, 0, 0, 4][..]).is_err());
        assert!(write_block(&mut Vec::new(), &vec![0; MAX_BLOCK + 1]).is_err());
        assert!(collect(&mut vec![0; 3], &[1, 2], 4).is_err());
        assert!(collect(&mut vec![0; 3], &[1], 4).unwrap());
    }

    #[test]
    fn values_out_of_range_are_refused() {
        let changes: [fn(&mut Run); 6] = [
            |r| r.width = 0,
            |r| r.height = MAX_SIDE + 1,
            |r| (r.width, r.height) = (60_000, 60_000),
            |r| r.memory_limit = MAX_MEMORY + 1,
            |r| r.module = MAX_MODULE as u32 + 1,
            |r| r.settings[0].1 = Setting::Number(f64::NAN),
        ];
        for change in changes {
            let mut run = run();
            change(&mut run);
            assert!(Frame::read(&mut &bytes(&Frame::Run(run))[..]).is_err());
        }
    }

    #[test]
    fn a_long_detail_is_cut_between_characters() {
        let frame = Frame::Failed {
            id: 1,
            reason: Reason::Crashed,
            detail: "é".repeat(MAX_DETAIL) + "x",
        };
        assert!(Frame::read(&mut &bytes(&frame)[..]).is_ok());
    }
}
