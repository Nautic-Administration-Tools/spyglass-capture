//! Saves a copy in a folder of the user's choice. It never replaces an existing file.
use crate::text::safe_file_name;
use spyglass_core::{
    job::JobContext,
    registry::{
        Descriptor, Destination, Disclosure, Export, Origin, Problem, SettingKind, SettingSpec,
        Shared, Value, Values,
    },
};
use std::{
    fs::{File, OpenOptions},
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
};

pub const FOLDER_ID: &str = "builtin.folder";
/// The setting that holds the full path of the folder.
pub const FOLDER_SETTING: &str = "folder";

pub struct FolderDestination {
    descriptor: Descriptor,
}

impl Default for FolderDestination {
    fn default() -> Self {
        let settings = vec![SettingSpec {
            id: FOLDER_SETTING.into(),
            label: "Folder".into(),
            kind: SettingKind::Text {
                default: String::new(),
            },
        }];
        Self {
            descriptor: Descriptor {
                id: FOLDER_ID.into(),
                label: "Folder".into(),
                settings,
                origin: Origin::BuiltIn,
            },
        }
    }
}

fn folder(values: &Values) -> Option<&str> {
    match values.get(FOLDER_SETTING) {
        Some(Value::Text(path)) if !path.trim().is_empty() => Some(path.trim()),
        _ => None,
    }
}

/// `\\server\share`. A drive letter for a network folder cannot be recognised here.
fn is_network(path: &str) -> bool {
    let path = path.replace('/', "\\");
    match path.strip_prefix(r"\\?\").or(path.strip_prefix(r"\\.\")) {
        Some(rest) => rest.to_ascii_uppercase().starts_with("UNC\\"),
        None => cfg!(windows) && path.starts_with(r"\\"),
    }
}

impl Destination for FolderDestination {
    fn descriptor(&self) -> &Descriptor {
        &self.descriptor
    }

    fn accepts(&self, _: &str) -> bool {
        true
    }

    fn disclosure(&self, values: &Values) -> Disclosure {
        let path = folder(values).unwrap_or_default();
        Disclosure {
            target: path.into(),
            audience: "Anyone who can open this folder can see the file".into(),
            leaves_computer: is_network(path),
        }
    }

    fn send(&self, item: &Export, values: &Values, job: &JobContext) -> Result<Shared, Problem> {
        let path = folder(values)
            .ok_or_else(|| Problem::new("Choose a folder first", "folder setting is empty"))?;
        let folder = Path::new(path);
        if !folder.is_absolute() {
            return Err(Problem::new(
                "Choose a folder with its full path",
                "relative folder",
            ));
        }
        if !folder.is_dir() {
            return Err(Problem::new(
                format!("The folder {path} was not found"),
                "no such folder",
            ));
        }
        let (mut file, target) = create(folder, &safe_file_name(&item.file_name))?;
        if let Err(problem) = write(&mut file, &item.bytes, job) {
            drop(file);
            // Ours: create() made it a moment ago.
            let _ = std::fs::remove_file(&target);
            return Err(problem);
        }
        Ok(Shared {
            link: Some(target.to_string_lossy().into_owned()),
            delete_link: None,
        })
    }
}

fn failed(error: std::io::Error) -> Problem {
    let message = match error.kind() {
        ErrorKind::PermissionDenied => "You are not allowed to save in this folder",
        ErrorKind::StorageFull | ErrorKind::QuotaExceeded => "There is no space left in the folder",
        _ => "The file could not be saved in the folder",
    };
    Problem::new(message, format!("folder: {error}"))
}

/// `create_new` decides and creates in one step, so another program cannot get in between.
fn create(folder: &Path, name: &str) -> Result<(File, PathBuf), Problem> {
    let (stem, extension) = match name.rfind('.') {
        Some(at) if at > 0 => name.split_at(at),
        _ => (name, ""),
    };
    for number in 1..10_000 {
        let target = folder.join(match number {
            1 => name.to_string(),
            _ => format!("{stem} ({number}){extension}"),
        });
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&target)
        {
            Ok(file) => return Ok((file, target)),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
            // Windows reports this for a folder with the same name.
            Err(e) if e.kind() == ErrorKind::PermissionDenied && target.exists() => {}
            Err(e) => return Err(failed(e)),
        }
    }
    Err(Problem::new(
        "The folder has too many files with this name",
        "no free file name",
    ))
}

fn write(file: &mut File, bytes: &[u8], job: &JobContext) -> Result<(), Problem> {
    let mut written = 0;
    for chunk in bytes.chunks(1 << 20) {
        if job.cancelled() {
            return Err(Problem::new("Sharing was cancelled", "cancelled"));
        }
        file.write_all(chunk).map_err(failed)?;
        written += chunk.len();
        job.progress((written * 99 / bytes.len()) as u8);
    }
    if job.cancelled() {
        return Err(Problem::new("Sharing was cancelled", "cancelled"));
    }
    file.sync_all().map_err(failed)?;
    job.progress(100);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn export(name: &str, bytes: &[u8]) -> Export {
        Export {
            file_name: name.into(),
            media_type: "image/png".into(),
            bytes: bytes.into(),
        }
    }
    fn values(path: &Path) -> Values {
        [(
            FOLDER_SETTING.to_string(),
            Value::Text(path.to_string_lossy().into()),
        )]
        .into()
    }

    #[test]
    fn never_replaces_a_file() {
        let folder = tempfile::tempdir().unwrap();
        let values = values(folder.path());
        for (index, expected) in ["shot.png", "shot (2).png", "shot (3).png"]
            .iter()
            .enumerate()
        {
            let item = export("../shot.png", &[index as u8]);
            let shared = FolderDestination::default()
                .send(&item, &values, &JobContext::default())
                .unwrap();
            assert_eq!(
                Path::new(&shared.link.unwrap()),
                folder.path().join(expected)
            );
        }
        assert_eq!(std::fs::read(folder.path().join("shot.png")).unwrap(), [0]);
        assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 3);
    }

    #[test]
    fn a_cancelled_copy_leaves_nothing() {
        let folder = tempfile::tempdir().unwrap();
        let job = JobContext::default();
        job.cancel();
        let result =
            FolderDestination::default().send(&export("a.png", b"x"), &values(folder.path()), &job);
        assert_eq!(result.unwrap_err().message, "Sharing was cancelled");
        assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 0);
    }

    #[test]
    fn explains_a_wrong_folder() {
        let job = JobContext::default();
        let send = |v: &Values| {
            FolderDestination::default()
                .send(&export("a", b""), v, &job)
                .unwrap_err()
                .message
        };
        assert_eq!(send(&Values::new()), "Choose a folder first");
        assert_eq!(
            send(&values(Path::new("a/b"))),
            "Choose a folder with its full path"
        );
        let folder = tempfile::tempdir().unwrap();
        assert!(send(&values(&folder.path().join("gone"))).contains("was not found"));
    }

    #[test]
    #[cfg(windows)]
    fn a_network_folder_leaves_the_computer() {
        for (path, leaves) in [
            (r"C:\shots", false),
            (r"\\?\C:\shots", false),
            (r"\\server\shots", true),
            ("//server/shots", true),
            (r"\\?\UNC\server\shots", true),
        ] {
            let disclosure = FolderDestination::default().disclosure(&values(Path::new(path)));
            assert_eq!(
                (disclosure.leaves_computer, disclosure.target.as_str()),
                (leaves, path)
            );
        }
    }
}
