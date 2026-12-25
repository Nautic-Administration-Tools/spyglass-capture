//! Reads a `.spyglass-plugin` file. Sizes are counted while unpacking, never taken from the file.
use super::{problem, PackageLimits, MANIFEST, WASM};
use spyglass_core::registry::Problem;
use std::{collections::BTreeMap, fs::File, io::Read, path::Path};

/// Only these names exist in a package, so no path can lead elsewhere.
pub(super) const NAMES: &[&str] = &[MANIFEST, WASM, "icon.png", "LICENSE.txt"];

const ICON_SIDE: u32 = 1024;
const UNREADABLE: &str = "This is not a plugin package, or it is damaged";

pub(super) fn read(
    path: &Path,
    limits: &PackageLimits,
) -> Result<BTreeMap<String, Vec<u8>>, Problem> {
    let too_big = || Problem::new("The package is too large", "size limit of the package");
    let too_many = |count: String| {
        Problem::new(
            "The package contains too many files",
            format!("{count} files"),
        )
    };
    let file = File::open(path).map_err(|e| problem("The package cannot be opened", e))?;
    // In memory, so the file cannot change while it is checked.
    let mut bytes = Vec::new();
    file.take(limits.unpacked_bytes + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| problem("The package cannot be opened", e))?;
    if bytes.len() as u64 > limits.unpacked_bytes {
        return Err(too_big());
    }
    // The list of files alone could need far more memory than the package. Each entry starts with
    // these bytes. They can also occur by chance, so this allows more than the real limit.
    let entries = bytes.windows(4).filter(|w| w == b"PK\x01\x02");
    if entries.take(limits.files + 1000).count() == limits.files + 1000 {
        return Err(too_many("more than 1000".into()));
    }
    let unreadable = |e: zip::result::ZipError| problem(UNREADABLE, e);
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(unreadable)?;
    if archive.len() > limits.files {
        return Err(too_many(archive.len().to_string()));
    }
    let mut files = BTreeMap::new();
    let mut left = limits.unpacked_bytes;
    for index in 0..archive.len() {
        let entry = archive.by_index(index).map_err(unreadable)?;
        let name = String::from_utf8_lossy(entry.name_raw()).into_owned();
        let refuse = |why: &str| {
            let shown = crate::text::one_line(&name, 80);
            Problem::new(
                format!("The package was refused: \"{shown}\" {why}"),
                format!("{shown}: {why}"),
            )
        };
        if entry.is_symlink() || entry.unix_mode().is_some_and(|m| !matches!(m >> 12, 0 | 8)) {
            return Err(refuse("is a link or folder, not a file"));
        }
        if !NAMES.contains(&name.as_str()) {
            return Err(refuse("is not allowed in a package"));
        }
        if entry.encrypted() {
            return Err(refuse("is encrypted"));
        }
        let limit = match name.as_str() {
            MANIFEST => limits.manifest_bytes.min(left),
            "icon.png" => limits.icon_bytes.min(left),
            _ => left,
        };
        let mut content = Vec::new();
        entry
            .take(limit + 1)
            .read_to_end(&mut content)
            .map_err(|e| problem(UNREADABLE, e))?;
        if content.len() as u64 > limit {
            return Err(refuse("is too large"));
        }
        left -= content.len() as u64;
        if name == "icon.png" && !content.starts_with(b"\x89PNG\r\n\x1a\n") {
            return Err(refuse("is not a PNG image"));
        }
        // The size stands at a fixed place, and it says how much memory a decoder will need.
        let side = |at: usize| {
            content
                .get(at..at + 4)
                .map(|b| b.iter().fold(0, |n, b| n << 8 | *b as u32))
        };
        if name == "icon.png" && side(16).max(side(20)) > Some(ICON_SIDE) {
            return Err(refuse("is too large"));
        }
        if files.insert(name.clone(), content).is_some() {
            return Err(refuse("is in the package twice"));
        }
    }
    if !files.contains_key(MANIFEST) {
        return Err(Problem::new(
            "The package has no plugin.toml",
            "plugin.toml is missing",
        ));
    }
    Ok(files)
}
