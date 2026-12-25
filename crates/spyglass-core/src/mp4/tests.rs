use super::*;
use std::{fs, io::Cursor};

impl Store for Cursor<Vec<u8>> {
    fn cut(&mut self, length: u64) -> io::Result<()> {
        self.get_mut().truncate(length as usize);
        Ok(())
    }
    fn sync(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn full(out: &mut Vec<u8>, name: &Name, kind: u32, numbers: &[u32]) {
    write_box(out, name, |out| {
        put(out, kind);
        numbers.iter().for_each(|n| put(out, *n));
    });
}

fn trak(out: &mut Vec<u8>, number: u32, scale: u32) {
    write_box(out, b"trak", |out| {
        full(out, b"tkhd", 7, &[0, 0, number, 0, 0, 1, 2, 3]);
        write_box(out, b"mdia", |out| {
            full(out, b"mdhd", 0, &[0, 0, scale, 0, 5]);
            full(out, b"hdlr", 0, &[0]);
            write_box(out, b"minf", |out| {
                write_box(out, b"stbl", |out| {
                    full(out, b"stsd", 0, &[1, 8, number]);
                    full(out, b"stts", 0, &[0]);
                });
            });
        });
    });
}

/// Two tracks: pictures with 1000 units a second, and sound with 48000.
fn beginning() -> Vec<u8> {
    let mut out = Vec::new();
    write_box(&mut out, b"ftyp", |out| out.extend(b"isom"));
    write_box(&mut out, b"moov", |out| {
        full(out, b"mvhd", 0, &[0, 0, 1000, 0, 9]);
        trak(out, 1, 1000);
        trak(out, 2, 48_000);
        write_box(out, b"mvex", |out| {
            full(out, b"trex", 0, &[1, 1, 40, 0, 0]);
            full(out, b"trex", 0, &[2, 1, 1024, 3, 0]);
        });
    });
    out
}

/// Two pictures of 5 and 7 bytes, the first one a start, and two sounds of 3 bytes.
fn add_fragment(out: &mut Vec<u8>, time: u32) {
    let at = out.len() as u64;
    // Boxes: moof 8, two trafs of 8 + tfhd 24 or 16 + tfdt 16 + trun.
    let data = (8 + (8 + 24 + 16 + 40) + (8 + 16 + 20) + 8) as u32;
    write_box(out, b"moof", |out| {
        write_box(out, b"traf", |out| {
            write_box(out, b"tfhd", |out| {
                put(out, 1);
                put(out, 1);
                out.extend(at.to_be_bytes());
            });
            full(out, b"tfdt", 0, &[time]);
            let another = [2, data, 0, 5, 20, 7, 10];
            full(
                out,
                b"trun",
                0x100_0000 | 0x1 | 0x4 | 0x200 | 0x800,
                &another,
            );
        });
        write_box(out, b"traf", |out| {
            full(out, b"tfhd", 0x2_0000, &[2]);
            full(out, b"trun", 1, &[2, data + 12]);
        });
    });
    assert_eq!(out.len() as u64 - at + 8, u64::from(data));
    write_box(out, b"mdat", |out| out.extend(b"PICT1PICTUR2so1so2"));
}

fn sample() -> Vec<u8> {
    let mut out = beginning();
    add_fragment(&mut out, 0);
    // The pictures begin again 20 ms late.
    add_fragment(&mut out, 100);
    out
}

fn settled(bytes: &[u8]) -> (io::Result<u64>, Vec<u8>) {
    let mut file = Cursor::new(bytes.to_vec());
    let done = settle_in(&mut file, bytes.len() as u64);
    (done, file.into_inner())
}

fn table(file: &[u8], track: usize, name: &Name) -> Vec<u32> {
    let boxes = inner(file).unwrap();
    let moov = inner(one(&boxes, b"moov").unwrap()).unwrap();
    let traks: Vec<_> = moov.iter().filter(|b| &b.0 == b"trak").collect();
    let trak = inner(traks[track].1).unwrap();
    let media = inner(one(&trak, b"mdia").unwrap()).unwrap();
    let information = inner(one(&media, b"minf").unwrap()).unwrap();
    let tables = inner(one(&information, b"stbl").unwrap()).unwrap();
    let mut content = Bytes(one(&tables, name).unwrap());
    std::iter::from_fn(|| content.u32().ok()).skip(1).collect()
}

#[test]
fn a_fragmented_file_gets_one_index_for_all_of_it() {
    let before = sample();
    let (ms, after) = settled(&before);
    // Four pictures of 40 ms and a gap of 20 ms.
    assert_eq!(ms.unwrap(), 180);
    assert_eq!(table(&after, 0, b"stts"), [3, 1, 40, 1, 60, 2, 40]);
    assert_eq!(table(&after, 0, b"ctts"), [4, 1, 20, 1, 10, 1, 20, 1, 10]);
    assert_eq!(table(&after, 0, b"stsz"), [0, 4, 5, 7, 5, 7]);
    assert_eq!(table(&after, 0, b"stsc"), [1, 1, 2, 1]);
    assert_eq!(table(&after, 1, b"stts"), [1, 4, 1024]);
    assert_eq!(table(&after, 1, b"stsz"), [0, 4, 3, 3, 3, 3]);
    let pictures = table(&after, 0, b"stco");
    let sounds = table(&after, 1, b"stco");
    for (at, text) in [
        (pictures[1], &b"PICT1PICTUR2"[..]),
        (pictures[2], b"PICT1PICTUR2"),
        (sounds[1], b"so1so2"),
        (sounds[2], b"so1so2"),
    ] {
        assert_eq!(&after[at as usize..][..text.len()], text);
    }
    // Only names of boxes changed in what was there.
    let changed = before.iter().zip(&after).filter(|(a, b)| a != b).count();
    assert!(after.len() > before.len() && changed <= 3 * 4);
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("a.mp4");
    fs::write(&file, &before).unwrap();
    assert_eq!(settle(&file).unwrap(), 180);
    assert_eq!(fs::read(&file).unwrap(), after);
    // Once more changes nothing.
    let (again, same) = settled(&after);
    assert_eq!((again.unwrap(), same), (180, after));
}

#[test]
fn a_cut_off_file_keeps_what_was_written() {
    let whole = sample();
    let first = {
        let mut out = beginning();
        add_fragment(&mut out, 0);
        out.len()
    };
    // In the last sound of the second fragment.
    let (ms, after) = settled(&whole[..whole.len() - 1]);
    assert_eq!(ms.unwrap(), 180);
    assert_eq!(table(&after, 1, b"stsz"), [0, 3, 3, 3, 3]);
    // In the header of the second fragment, which is of no use then.
    let (ms, after) = settled(&whole[..first + 30]);
    assert_eq!(ms.unwrap(), 80);
    assert_eq!(table(&after, 0, b"stsz"), [0, 2, 5, 7]);
    let nothing = beginning();
    let (ms, after) = settled(&nothing);
    assert!(ms.is_err());
    assert_eq!(after, nothing, "an error changes nothing");
}

#[test]
fn a_damaged_file_never_stops_the_program_or_loses_its_content() {
    let whole = sample();
    for length in 0..whole.len() {
        let (done, after) = settled(&whole[..length]);
        if done.is_err() {
            assert_eq!(after, &whole[..length]);
        }
    }
    let mut seed = 7u32;
    for _ in 0..60_000 {
        let mut bytes = whole.clone();
        for _ in 0..3 {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let at = (seed >> 8) as usize % bytes.len();
            bytes[at] = [0, 1, 0x7f, 0xff][(seed & 3) as usize];
        }
        let (done, after) = settled(&bytes);
        if done.is_err() {
            assert_eq!(after, bytes);
        }
    }
}
