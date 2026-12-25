//! Completes a fragmented MP4 or M4A in place. A fragmented file survives a crash, because every
//! fragment describes itself, but it has no index and no length. `settle` writes one index for all
//! of it at the end and then turns the first index off. Nothing is copied, so hours of video take
//! no longer than seconds of it.
use std::{
    collections::BTreeMap,
    fs::{File, OpenOptions},
    io::{self, BufReader, ErrorKind, Read, Seek, SeekFrom, Write},
    path::Path,
};

/// More than any index or fragment header of a real recording.
const LARGEST_HEADER: u64 = 256 << 20;

/// In one fragment. A real one holds a few seconds.
const MOST_SAMPLES: u32 = 1 << 20;
/// Longer than any recording, in the units of a track. It keeps sums from running over.
const LONGEST: u64 = 1 << 48;

fn wrong(why: &str) -> io::Error {
    io::Error::new(ErrorKind::InvalidData, why)
}

type Name = [u8; 4];

/// One box of the file itself.
struct Outer {
    name: Name,
    at: u64,
    /// Length of its header, 8 or 16.
    header: u64,
    size: u64,
    /// Only of `moov` and `moof`.
    content: Vec<u8>,
}

/// Reads numbers and never past the end.
struct Bytes<'a>(&'a [u8]);

impl<'a> Bytes<'a> {
    fn take(&mut self, count: usize) -> io::Result<&'a [u8]> {
        let (head, rest) = (self.0.split_at_checked(count)).ok_or_else(|| wrong("It is cut"))?;
        self.0 = rest;
        Ok(head)
    }
    fn u32(&mut self) -> io::Result<u32> {
        let bytes = self.take(4)?;
        Ok(u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }
    fn u64(&mut self) -> io::Result<u64> {
        Ok(u64::from(self.u32()?) << 32 | u64::from(self.u32()?))
    }
    /// 64 bits in version 1 of a box, else 32.
    fn time(&mut self, version: u8) -> io::Result<u64> {
        match version {
            0 => Ok(self.u32()?.into()),
            _ => self.u64(),
        }
    }
    /// Version and flags.
    fn kind(&mut self) -> io::Result<(u8, u32)> {
        let both = self.u32()?;
        Ok(((both >> 24) as u8, both & 0xff_ffff))
    }
}

/// The boxes inside one, each with its content.
fn inner(content: &[u8]) -> io::Result<Vec<(Name, &[u8])>> {
    let (mut found, mut rest) = (Vec::new(), Bytes(content));
    while rest.0.len() >= 8 {
        let size = rest.u32()? as usize;
        let name = rest.take(4)?;
        let length = size
            .checked_sub(8)
            .ok_or_else(|| wrong("A box is too small"))?;
        let content = rest.take(length)?;
        found.push(([name[0], name[1], name[2], name[3]], content));
    }
    Ok(found)
}

fn one<'a>(boxes: &[(Name, &'a [u8])], name: &Name) -> io::Result<&'a [u8]> {
    let found = boxes.iter().find(|b| &b.0 == name);
    found.map(|b| b.1).ok_or_else(|| wrong("A part is missing"))
}

fn write_box(out: &mut Vec<u8>, name: &Name, fill: impl FnOnce(&mut Vec<u8>)) {
    let start = out.len();
    out.extend([0; 4]);
    out.extend(name);
    fill(out);
    let size = (out.len() - start) as u32;
    out[start..start + 4].copy_from_slice(&size.to_be_bytes());
}

fn put(out: &mut Vec<u8>, number: u32) {
    out.extend(number.to_be_bytes());
}

/// Equal values in a row, as MP4 tables store them.
#[derive(Default)]
struct Runs(Vec<(u32, u32)>);

impl Runs {
    fn add(&mut self, value: u32) {
        match self.0.last_mut() {
            Some((count, last)) if *last == value => *count += 1,
            _ => self.0.push((1, value)),
        }
    }
    fn write(&self, out: &mut Vec<u8>) {
        put(out, self.0.len() as u32);
        for (count, value) in &self.0 {
            put(out, *count);
            put(out, *value);
        }
    }
}

/// Everything the fragments say about one track.
#[derive(Default)]
struct Track {
    durations: Runs,
    total: u64,
    /// Where the track begins on the timeline, in its own units.
    begins: u64,
    /// Difference between the time of a picture and its place in the file.
    offsets: Runs,
    sizes: Vec<u32>,
    /// Numbers of the pictures where a player can start, from 1.
    starts: Vec<u32>,
    /// Place in the file and number of samples.
    chunks: Vec<(u64, u32)>,
    /// Which description the samples have. One recording never changes it.
    default: Defaults,
}

#[derive(Clone, Copy, Default)]
struct Defaults {
    duration: u32,
    size: u32,
    flags: u32,
}

/// "This one depends on others."
const NOT_A_START: u32 = 0x1_0000;

impl Track {
    /// The time of the next fragment is known, and the one before may have left a gap.
    fn starts_at(&mut self, time: u64) {
        if self.sizes.is_empty() {
            self.begins = time;
            return;
        }
        let gap = time.saturating_sub(self.begins + self.total);
        let Some((count, last)) = self.durations.0.last_mut().filter(|_| gap > 0) else {
            return;
        };
        let longer = last.saturating_add(u32::try_from(gap).unwrap_or(u32::MAX));
        *count -= 1;
        if *count == 0 {
            self.durations.0.pop();
        }
        self.durations.add(longer);
        self.total += gap;
    }

    fn table(&self, description: &[u8], out: &mut Vec<u8>) {
        write_box(out, b"stbl", |out| {
            write_box(out, b"stsd", |out| out.extend(description));
            write_box(out, b"stts", |out| {
                put(out, 0);
                self.durations.write(out);
            });
            if self.offsets.0.iter().any(|(_, offset)| *offset != 0) {
                write_box(out, b"ctts", |out| {
                    // Version 1: the offsets have a sign.
                    put(out, 1 << 24);
                    self.offsets.write(out);
                });
            }
            // Without this table, every sample is a start.
            if self.starts.len() < self.sizes.len() {
                write_box(out, b"stss", |out| {
                    put(out, 0);
                    put(out, self.starts.len() as u32);
                    self.starts.iter().for_each(|n| put(out, *n));
                });
            }
            write_box(out, b"stsc", |out| {
                let mut changes: Vec<(u32, u32)> = Vec::new();
                for (i, (_, count)) in self.chunks.iter().enumerate() {
                    if changes.last().is_none_or(|(_, last)| last != count) {
                        changes.push((i as u32 + 1, *count));
                    }
                }
                put(out, 0);
                put(out, changes.len() as u32);
                for (first, count) in changes {
                    put(out, first);
                    put(out, count);
                    put(out, 1);
                }
            });
            write_box(out, b"stsz", |out| {
                put(out, 0);
                put(out, 0);
                put(out, self.sizes.len() as u32);
                self.sizes.iter().for_each(|size| put(out, *size));
            });
            let far = self.chunks.last().is_some_and(|c| c.0 > u32::MAX.into());
            write_box(out, if far { b"co64" } else { b"stco" }, |out| {
                put(out, 0);
                put(out, self.chunks.len() as u32);
                for (at, _) in &self.chunks {
                    match far {
                        true => out.extend(at.to_be_bytes()),
                        false => put(out, *at as u32),
                    }
                }
            });
        });
    }
}

/// Takes the samples of one fragment. `at` is the place of the fragment in the file, and `end` is
/// where the file ends: samples past it were never written.
fn fragment(
    content: &[u8],
    at: u64,
    end: u64,
    tracks: &mut BTreeMap<u32, Track>,
) -> io::Result<()> {
    for (name, traf) in inner(content)? {
        if &name != b"traf" {
            continue;
        }
        let parts = inner(traf)?;
        let mut head = Bytes(one(&parts, b"tfhd")?);
        let (_, flags) = head.kind()?;
        let track = tracks.get_mut(&head.u32()?);
        let track = track.ok_or_else(|| wrong("A fragment has no track"))?;
        let mut default = track.default;
        let base = match flags & 1 {
            0 => at,
            _ => head.u64()?,
        };
        if flags & 2 != 0 && head.u32()? != 1 {
            return Err(wrong("The format changes on the way"));
        }
        for (flag, value) in [
            (0x08, &mut default.duration),
            (0x10, &mut default.size),
            (0x20, &mut default.flags),
        ] {
            if flags & flag != 0 {
                *value = head.u32()?;
            }
        }
        if let Ok(time) = one(&parts, b"tfdt") {
            let mut time = Bytes(time);
            let (version, _) = time.kind()?;
            let time = time.time(version)?;
            if time > LONGEST {
                return Err(wrong("A time is too late"));
            }
            track.starts_at(time);
        }
        let mut place = base;
        for (_, run) in parts.iter().filter(|p| &p.0 == b"trun") {
            place = samples(run, base, place, end, default, track)?;
        }
    }
    Ok(())
}

/// Returns where the run ends in the file.
fn samples(
    run: &[u8],
    base: u64,
    follows: u64,
    end: u64,
    default: Defaults,
    track: &mut Track,
) -> io::Result<u64> {
    let mut run = Bytes(run);
    let (_, flags) = run.kind()?;
    let count = run.u32()?;
    if count > MOST_SAMPLES {
        return Err(wrong("A fragment is too long"));
    }
    let mut place = match flags & 1 {
        0 => follows,
        _ => (base.checked_add_signed(i64::from(run.u32()? as i32)))
            .ok_or_else(|| wrong("A fragment points outside the file"))?,
    };
    let mut first = match flags & 4 {
        0 => None,
        _ => Some(run.u32()?),
    };
    let (start, mut taken) = (place, 0);
    for _ in 0..count {
        let mut value = |flag, default| match flags & flag {
            0 => Ok(default),
            _ => run.u32(),
        };
        let duration = value(0x100, default.duration)?;
        let size = value(0x200, default.size)?;
        let about = value(0x400, default.flags)?;
        let offset = value(0x800, 0)?;
        let about = first.take().unwrap_or(about);
        if place.saturating_add(size.into()) > end {
            break;
        }
        place += u64::from(size);
        taken += 1;
        track.durations.add(duration);
        track.total += u64::from(duration);
        track.offsets.add(offset);
        track.sizes.push(size);
        if about & NOT_A_START == 0 {
            track.starts.push(track.sizes.len() as u32);
        }
    }
    if taken > 0 {
        track.chunks.push((start, taken));
    }
    Ok(place)
}

/// The content of a header with times (`mvhd`, `tkhd`, `mdhd`), with another duration. `between` is
/// what stands between the two times and the duration. Always 64 bits, so no length is too long.
fn header(old: &[u8], between: usize, duration: u64) -> io::Result<Vec<u8>> {
    let mut old = Bytes(old);
    let (version, flags) = old.kind()?;
    let times = [old.time(version)?, old.time(version)?];
    let middle = old.take(between)?;
    old.time(version)?;
    let mut out = Vec::new();
    put(&mut out, 1 << 24 | flags);
    times.iter().for_each(|t| out.extend(t.to_be_bytes()));
    out.extend(middle);
    out.extend(duration.to_be_bytes());
    out.extend(old.0);
    Ok(out)
}

/// The units a second of `mvhd` or `mdhd`.
fn scale(content: &[u8]) -> io::Result<u32> {
    let mut content = Bytes(content);
    let (version, _) = content.kind()?;
    content.time(version)?;
    content.time(version)?;
    match content.u32()? {
        0 => Err(wrong("It has no clock")),
        scale => Ok(scale),
    }
}

fn number_of(trak: &[(Name, &[u8])]) -> io::Result<u32> {
    let mut head = Bytes(one(trak, b"tkhd")?);
    let (version, _) = head.kind()?;
    head.time(version)?;
    head.time(version)?;
    head.u32()
}

fn convert(time: u64, from: u32, to: u32) -> u64 {
    (u128::from(time) * u128::from(to) / u128::from(from)) as u64
}

/// The index of the finished file, and its length in milliseconds.
fn index(old: &[u8], tracks: &BTreeMap<u32, Track>) -> io::Result<(Vec<u8>, u64)> {
    let parts = inner(old)?;
    let movie = one(&parts, b"mvhd")?;
    let units = scale(movie)?;
    let mut longest = 0;
    let mut body = Vec::new();
    for (name, content) in &parts {
        match name {
            b"mvhd" | b"mvex" => {}
            b"trak" => {
                let trak = inner(content)?;
                let Some(track) = tracks.get(&number_of(&trak)?) else {
                    continue;
                };
                // A player may refuse a track without anything in it.
                if track.sizes.is_empty() {
                    continue;
                }
                longest = longest.max(write_track(&mut body, &trak, track, units)?);
            }
            other => write_box(&mut body, other, |out| out.extend(*content)),
        }
    }
    if longest == 0 {
        return Err(wrong("Nothing was recorded"));
    }
    let movie = header(movie, 4, longest)?;
    let mut out = Vec::new();
    write_box(&mut out, b"moov", |out| {
        write_box(out, b"mvhd", |out| out.extend(movie));
        out.extend(body);
    });
    Ok((out, convert(longest, units, 1000)))
}

/// Returns the end of the track, in the units of the whole file.
fn write_track(
    out: &mut Vec<u8>,
    trak: &[(Name, &[u8])],
    track: &Track,
    units: u32,
) -> io::Result<u64> {
    let media = inner(one(trak, b"mdia")?)?;
    let clock = one(&media, b"mdhd")?;
    let own = scale(clock)?;
    let late = convert(track.begins, own, units);
    let length = convert(track.total, own, units);
    let clock = header(clock, 4, track.total)?;
    let head = header(one(trak, b"tkhd")?, 8, late + length)?;
    let information = inner(one(&media, b"minf")?)?;
    let description = one(&inner(one(&information, b"stbl")?)?, b"stsd")?;
    // When pictures are stored in another order, the first one is shown at its offset.
    let first = track.offsets.0.first().map_or(0, |(_, offset)| *offset);
    let copy = |out: &mut Vec<u8>, boxes: &[(Name, &[u8])], without: &Name| {
        for (name, content) in boxes.iter().filter(|b| &b.0 != without) {
            write_box(out, name, |out| out.extend(*content));
        }
    };
    write_box(out, b"trak", |out| {
        write_box(out, b"tkhd", |out| out.extend(head));
        if late > 0 || first > 0 {
            write_box(out, b"edts", |out| edits(out, late, length, first));
        }
        write_box(out, b"mdia", |out| {
            write_box(out, b"mdhd", |out| out.extend(clock));
            if let Ok(handler) = one(&media, b"hdlr") {
                write_box(out, b"hdlr", |out| out.extend(handler));
            }
            write_box(out, b"minf", |out| {
                copy(out, &information, b"stbl");
                track.table(description, out);
            });
        });
    });
    Ok(late + length)
}

/// An edit list: nothing for `late`, then the track from its first picture on.
fn edits(out: &mut Vec<u8>, late: u64, length: u64, first: u32) {
    write_box(out, b"elst", |out| {
        put(out, 1 << 24);
        put(out, if late > 0 { 2 } else { 1 });
        let mut edit = |length: u64, from: u64| {
            out.extend(length.to_be_bytes());
            out.extend(from.to_be_bytes());
            put(out, 1 << 16);
        };
        if late > 0 {
            edit(late, u64::MAX);
        }
        edit(length, first.into());
    });
}

/// Goes through the file from front to back. Small steps stay inside the buffer, because an hour
/// of sound has more than ten thousand fragments.
struct Walk<F: Read + Seek> {
    file: BufReader<F>,
    at: u64,
}

impl<F: Read + Seek> Walk<F> {
    fn new(file: F) -> Self {
        Self {
            file: BufReader::with_capacity(64 << 10, file),
            at: 0,
        }
    }

    fn read(&mut self, at: u64, into: &mut [u8]) -> io::Result<()> {
        let step = at as i64 - self.at as i64;
        self.file.seek_relative(step)?;
        self.at = at;
        self.file.read_exact(into)?;
        self.at += into.len() as u64;
        Ok(())
    }
}

/// The boxes of the file, with the content of those that describe it. The last one may be cut off.
fn outer(file: &mut Walk<impl Read + Seek>, end: u64) -> io::Result<Vec<Outer>> {
    let (mut found, mut at) = (Vec::new(), 0);
    while at + 8 <= end {
        let mut start = [0; 16];
        let known = if at + 16 <= end { 16 } else { 8 };
        file.read(at, &mut start[..known])?;
        let mut start = Bytes(&start[..known]);
        let short = start.u32()?;
        let name = start.take(4)?;
        let name = [name[0], name[1], name[2], name[3]];
        let (header, size) = match short {
            // It goes on to the end, so it must get a real size.
            0 => (8, end - at + 1),
            1 => (16, start.u64()?),
            size => (8, size.into()),
        };
        if size < header {
            return Err(wrong("A box is too small"));
        }
        let next = at.checked_add(size);
        let next = next.ok_or_else(|| wrong("A box is too large"))?;
        let mut content = Vec::new();
        if matches!(&name, b"moov" | b"moof") && next <= end {
            if size > LARGEST_HEADER {
                return Err(wrong("An index is too large"));
            }
            content.resize((size - header) as usize, 0);
            file.read(at + header, &mut content)?;
        }
        found.push(Outer {
            name,
            at,
            header,
            size,
            content,
        });
        at = next;
    }
    Ok(found)
}

/// The file on disk, or bytes in memory for the tests.
trait Store: Read + Write + Seek {
    fn cut(&mut self, length: u64) -> io::Result<()>;
    fn sync(&mut self) -> io::Result<()>;
}

impl Store for File {
    fn cut(&mut self, length: u64) -> io::Result<()> {
        self.set_len(length)
    }
    fn sync(&mut self) -> io::Result<()> {
        self.sync_data()
    }
}

fn write_at(file: &mut impl Store, at: u64, bytes: &[u8]) -> io::Result<()> {
    file.seek(SeekFrom::Start(at))?;
    file.write_all(bytes)
}

/// Gives a finished or cut-off recording its index and its length, and returns that length in
/// milliseconds. Call it when nobody writes to the file any more. At every moment the file plays:
/// before the new index is complete the old one counts, and after that the new one. A file that has
/// an index already stays as it is. After an error the file plays as before.
pub fn settle(path: &Path) -> io::Result<u64> {
    let mut file = OpenOptions::new().read(true).write(true).open(path)?;
    let end = file.metadata()?.len();
    settle_in(&mut file, end)
}

fn settle_in(file: &mut impl Store, end: u64) -> io::Result<u64> {
    let mut parts = outer(&mut Walk::new(&mut *file), end)?;
    let old = parts.iter_mut().find(|p| &p.name == b"moov");
    let old = old.ok_or_else(|| wrong("It has no beginning"))?;
    let (old_at, moov) = (old.at, std::mem::take(&mut old.content));
    let boxes = inner(&moov)?;
    let Ok(extends) = one(&boxes, b"mvex") else {
        let movie = one(&boxes, b"mvhd")?;
        let mut head = Bytes(movie);
        let (version, _) = head.kind()?;
        head.take(if version == 0 { 12 } else { 20 })?;
        return Ok(convert(head.time(version)?, scale(movie)?, 1000));
    };
    // What is cut off: a fragment header is of no use, and sound or pictures count as far as they
    // are there.
    let cut = parts.pop_if(|last| last.at + last.size > end);
    let mut new_end = end;
    if let Some(cut) = &cut {
        if &cut.name != b"mdat" {
            new_end = cut.at;
        }
    } else if let Some(last) = parts.last() {
        // A few stray bytes that are no box.
        new_end = last.at + last.size;
    }

    let mut tracks = BTreeMap::new();
    for (_, trak) in boxes.iter().filter(|b| &b.0 == b"trak") {
        tracks.insert(number_of(&inner(trak)?)?, Track::default());
    }
    for (_, trex) in inner(extends)?.iter().filter(|b| &b.0 == b"trex") {
        let mut trex = Bytes(trex);
        trex.kind()?;
        let track = tracks.get_mut(&trex.u32()?);
        trex.u32()?;
        if let Some(track) = track {
            track.default = Defaults {
                duration: trex.u32()?,
                size: trex.u32()?,
                flags: trex.u32()?,
            };
        }
    }
    for part in parts.iter().filter(|p| &p.name == b"moof") {
        fragment(&part.content, part.at, new_end, &mut tracks)?;
    }
    let (new, ms) = index(&moov, &tracks)?;

    // Nothing of the file has changed until here.
    if let Some(cut) = cut.as_ref().filter(|c| &c.name == b"mdat") {
        // The new index must not count as a part of the sound and pictures before it.
        let size = new_end - cut.at;
        match cut.header {
            16 => write_at(file, cut.at + 8, &size.to_be_bytes())?,
            _ => {
                let size = u32::try_from(size).map_err(|_| wrong("A part is too large"))?;
                write_at(file, cut.at, &size.to_be_bytes())?;
            }
        }
    }
    file.cut(new_end)?;
    if let Err(e) = write_at(file, new_end, &new).and_then(|()| file.sync()) {
        let _ = file.cut(new_end);
        return Err(e);
    }
    // One write of four bytes hands over from the old index to the new one.
    write_at(file, old_at + 4, b"free")?;
    let used = |p: &&Outer| matches!(&p.name, b"moof" | b"mfra" | b"sidx" | b"styp");
    for part in parts.iter().filter(used) {
        write_at(file, part.at + 4, b"free")?;
    }
    file.sync()?;
    Ok(ms)
}

#[cfg(test)]
mod tests;
