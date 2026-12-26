//! Gets the parts that the user agreed to. A download goes on where it stopped, and nothing is used
//! before its size and SHA-256 are right.
use crate::live::{Live, Step, Trouble};
use sha2::{Digest, Sha256};
use spyglass_core::ai::{
    parts::{About, Download},
    Part,
};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::Path,
    time::Duration,
};

/// Unpacked programs may not fill the disk.
const MAX_UNPACKED: u64 = 1 << 30;
/// Besides the download itself, for unpacking and for Windows.
const SPARE: u64 = 500 << 20;
/// A line that brings less than this before it breaks is as good as none.
const LITTLE: u64 = 1 << 20;

pub fn get(part: Part, ai: &Path, live: &mut Live) -> Step<()> {
    let about = part.about();
    let half = part.folder(ai).with_extension("partial");
    fs::create_dir_all(&half)?;
    let there: u64 = about
        .downloads
        .iter()
        .map(|d| size(&half.join(d.name)))
        .sum();
    let needed = part.bytes().saturating_sub(there) + SPARE;
    let free = spyglass_platform::work::free_disk(&half);
    if free < needed {
        let (needed, free) = (gigabytes(needed), gigabytes(free));
        let text = format!("Not enough disk space: {needed} GB needed, {free} GB free");
        return Err(Trouble::say(text));
    }
    let mut before = 0;
    for download in about.downloads {
        one(part, download, &half, before, ai, live)?;
        before += download.bytes;
    }
    for download in about.downloads.iter().filter(|d| d.archive) {
        let archive = half.join(download.name);
        unpack(&archive, &half)?;
        fs::remove_file(archive)?;
    }
    let folder = part.folder(ai);
    if folder.exists() {
        // Without its mark it is not complete, or this would not have been asked.
        fs::remove_dir_all(&folder)?;
    }
    spyglass_core::files::rename_with_retry(&half, &folder)?;
    write_licence(about, &folder)?;
    part.mark_ready(ai)?;
    Ok(())
}

fn gigabytes(bytes: u64) -> String {
    format!("{:.1}", bytes as f64 / 1e9)
}

fn size(path: &Path) -> u64 {
    fs::metadata(path).map_or(0, |m| m.len())
}

fn write_licence(about: &About, folder: &Path) -> io::Result<()> {
    let text = format!(
        "{}\nLicence: {}\nFrom: {}\n",
        about.name, about.licence, about.from
    );
    fs::write(folder.join("about.txt"), text)
}

fn one(
    part: Part,
    download: &Download,
    folder: &Path,
    before: u64,
    ai: &Path,
    live: &mut Live,
) -> Step<()> {
    let path = folder.join(download.name);
    let mut hash = Sha256::new();
    let mut have = match File::open(&path) {
        Ok(mut file) => io::copy(&mut file, &mut hash)?,
        Err(_) => 0,
    };
    if have > download.bytes {
        fs::remove_file(&path)?;
        (hash, have) = (Sha256::new(), 0);
    }
    let whole = part.bytes();
    let mut tries = 0;
    while have < download.bytes {
        let start = have;
        let result = receive(download, &path, &mut have, &mut hash, &mut |have| {
            live.download(Some((part, before + have, whole)));
            !live.must_stop() && part.is_agreed(ai)
        });
        match result {
            Err(Trouble::Cancelled) => return Err(Trouble::Cancelled),
            // A line that breaks now and then still brings something each time.
            _ if have > start + LITTLE => tries = 0,
            _ if tries < 3 => tries += 1,
            Err(error) => return Err(error),
            Ok(()) => return Err(Trouble::say("The download stops before its end")),
        }
        if have < download.bytes {
            std::thread::sleep(Duration::from_secs(1));
        }
    }
    if hex(&hash.finalize()) != download.sha256 {
        fs::remove_file(&path)?;
        let text = "The download is damaged or was changed on the way, so it was thrown away";
        return Err(Trouble::say(text));
    }
    Ok(())
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn receive(
    download: &Download,
    path: &Path,
    have: &mut u64,
    hash: &mut Sha256,
    go_on: &mut dyn FnMut(u64) -> bool,
) -> Step<()> {
    let no_answer = |e: ureq::Error| {
        Trouble::say(match e {
            ureq::Error::StatusCode(code) => {
                format!("The server of the download answered with error {code}")
            }
            _ => "The download server cannot be reached. Check the internet connection".into(),
        })
    };
    if !go_on(*have) {
        return Err(Trouble::Cancelled);
    }
    let mut request = crate::net::agent(download.url, 5).get(download.url);
    if *have > 0 {
        request = request.header("Range", format!("bytes={have}-"));
    }
    let mut answer = request.call().map_err(no_answer)?;
    let mut file = OpenOptions::new().create(true).append(true).open(path)?;
    if *have > 0 && answer.status() != 206 {
        // This server starts again from the beginning.
        file.set_len(0)?;
        (*hash, *have) = (Sha256::new(), 0);
    }
    let mut from = answer.body_mut().as_reader();
    let mut buffer = vec![0; 256 << 10];
    loop {
        let count = match from.read(&mut buffer) {
            Ok(0) => break,
            Ok(count) => count,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => return Err(Trouble::say("The connection broke off")),
        };
        if *have + count as u64 > download.bytes {
            return Err(Trouble::say("The download is larger than it should be"));
        }
        file.write_all(&buffer[..count])?;
        hash.update(&buffer[..count]);
        *have += count as u64;
        if !go_on(*have) {
            return Err(Trouble::Cancelled);
        }
    }
    file.sync_all()?;
    Ok(())
}

/// Takes only the programs, libraries and licences, all into one folder. A path in the archive is
/// never followed.
fn unpack(archive: &Path, folder: &Path) -> Step<()> {
    let damaged = |_| Trouble::say("The download cannot be unpacked");
    let name = archive
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let mut left = MAX_UNPACKED;
    let file = File::open(archive)?;
    if name.ends_with(".zip") {
        let mut zip = zip::ZipArchive::new(file).map_err(|e| damaged(io::Error::other(e)))?;
        for i in 0..zip.len() {
            let mut entry = zip.by_index(i).map_err(|e| damaged(io::Error::other(e)))?;
            let path = entry
                .name()
                .map_err(|e| damaged(io::Error::other(e)))?
                .into_owned();
            keep(&path, &mut entry, folder, &mut left)?;
        }
        return Ok(());
    }
    let reader: Box<dyn Read> = match name.ends_with(".bz2") {
        true => Box::new(bzip2_rs::DecoderReader::new(file)),
        false => Box::new(flate2::read::GzDecoder::new(file)),
    };
    let mut tar = tar::Archive::new(reader);
    for entry in tar.entries().map_err(damaged)? {
        let mut entry = entry.map_err(damaged)?;
        if entry.header().entry_type().is_file() {
            let path = entry
                .path()
                .map_err(damaged)?
                .to_string_lossy()
                .into_owned();
            keep(&path, &mut entry, folder, &mut left)?;
        }
    }
    Ok(())
}

fn keep(path: &str, from: &mut dyn Read, folder: &Path, left: &mut u64) -> Step<()> {
    let name = path.rsplit(['/', '\\']).next().unwrap_or_default();
    let lower = name.to_lowercase();
    let library = lower.ends_with(".dll") && !lower.ends_with("-cxx-api.dll");
    let useful = library || lower == "llama-server.exe" || lower.starts_with("license");
    let plain = name
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b));
    if !useful || !plain {
        return Ok(());
    }
    let mut to = File::create(folder.join(name))?;
    let written = io::copy(&mut from.take(*left + 1), &mut to)?;
    if written > *left {
        return Err(Trouble::say("The download is larger than it should be"));
    }
    *left -= written;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_programs_and_licences_are_unpacked_and_no_path_is_followed() {
        let folder = tempfile::tempdir().unwrap();
        let archive = folder.path().join("a.tar.gz");
        let packed =
            flate2::write::GzEncoder::new(File::create(&archive).unwrap(), Default::default());
        let mut tar = tar::Builder::new(packed);
        let names = [
            "x/bin/a.dll",
            "x/LICENSE",
            "x/tool.exe",
            "x/llama-server.exe",
            "readme.md",
        ];
        for name in names.into_iter().chain(["x/b:c.dll"]) {
            let mut header = tar::Header::new_gnu();
            header.set_size(3);
            header.set_mode(0o644);
            tar.append_data(&mut header, name, &b"abc"[..]).unwrap();
        }
        tar.into_inner().unwrap().finish().unwrap();
        let out = folder.path().join("out");
        fs::create_dir(&out).unwrap();
        unpack(&archive, &out).unwrap();
        let mut found: Vec<_> = fs::read_dir(&out)
            .unwrap()
            .map(|f| f.unwrap().file_name().into_string().unwrap())
            .collect();
        found.sort();
        assert_eq!(found, ["LICENSE", "a.dll", "llama-server.exe"]);
        fs::write(&archive, b"nothing").unwrap();
        assert!(unpack(&archive, &out).is_err());
    }
}
