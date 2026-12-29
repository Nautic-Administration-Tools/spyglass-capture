//! Where Spyglass keeps its data and where captures go.
use anyhow::{Context, Result};
use directories::{BaseDirs, ProjectDirs, UserDirs};
use std::{
    path::{Path, PathBuf},
    sync::LazyLock,
};

pub const DATA_DIR_VARIABLE: &str = "SPYGLASS_DATA_DIR";
/// Moves the captures, whatever the settings say. For automated runs, beside `DATA_DIR_VARIABLE`.
pub const CAPTURE_DIR_VARIABLE: &str = "SPYGLASS_CAPTURE_DIR";
pub const PORTABLE_FOLDER: &str = "spyglass-data";
pub const PORTABLE_MARKER: &str = "portable.txt";
/// Only in the package for the Microsoft Store. Holds the family name of the package.
pub const STORE_MARKER: &str = "store.txt";

/// Whether this program came from the Microsoft Store. Windows then keeps its writes to the
/// registry and to most of `AppData` to itself, so other programs do not see them.
pub fn from_store() -> bool {
    static STORE: LazyLock<bool> = LazyLock::new(|| {
        let folder = program_folder();
        folder.is_some_and(|f| f.join(STORE_MARKER).is_file())
    });
    *STORE
}

/// What other programs call to start a program of the package. The folder of the package itself is
/// closed to them, and its name changes with every version.
pub fn store_alias(program: &str) -> Option<PathBuf> {
    let local = BaseDirs::new()?.data_local_dir().to_path_buf();
    Some(local.join("Microsoft").join("WindowsApps").join(program))
}

fn program_folder() -> Option<PathBuf> {
    let program = std::env::current_exe().ok()?;
    program.parent().map(Path::to_path_buf)
}

/// The data folder of the package, which other programs can open. `None` outside the Store.
fn store_data(program_folder: &Path, local: &Path) -> Option<PathBuf> {
    let family = std::fs::read_to_string(program_folder.join(STORE_MARKER)).ok()?;
    let family = family.trim();
    let is_name = !family.is_empty()
        && family
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b));
    is_name.then(|| local.join("Packages").join(family).join("LocalState"))
}

/// The places to choose from. `Places::of_this_computer` reads the real ones; tests supply their own.
#[derive(Clone, Debug, Default)]
pub struct Places {
    /// Wins over everything else.
    pub forced_data: Option<PathBuf>,
    /// Wins over the setting and the Pictures folder.
    pub forced_captures: Option<PathBuf>,
    pub program_folder: Option<PathBuf>,
    pub local_data: Option<PathBuf>,
    pub pictures: Option<PathBuf>,
}

impl Places {
    pub fn of_this_computer() -> Self {
        let user = UserDirs::new();
        let folder = |variable| {
            std::env::var_os(variable)
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
        };
        let program_folder = program_folder();
        let store = program_folder.as_deref().and_then(|program| {
            let base = BaseDirs::new()?;
            store_data(program, base.data_local_dir())
        });
        Self {
            forced_data: folder(DATA_DIR_VARIABLE),
            forced_captures: folder(CAPTURE_DIR_VARIABLE),
            program_folder,
            local_data: store.or_else(|| {
                ProjectDirs::from("", "", "Spyglass Capture")
                    .map(|d| d.data_local_dir().to_path_buf())
            }),
            // Linux may have no Pictures folder configured.
            pictures: user.map(|u| {
                u.picture_dir()
                    .map_or_else(|| u.home_dir().join("Pictures"), Path::to_path_buf)
            }),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Paths {
    data: PathBuf,
    default_captures: PathBuf,
    forced_captures: Option<PathBuf>,
    portable: bool,
}

impl Paths {
    pub fn find() -> Result<Self> {
        Self::choose(&Places::of_this_computer())
    }

    /// Only looks. Folders are created when something is first written to them.
    pub fn choose(places: &Places) -> Result<Self> {
        let portable = places
            .program_folder
            .as_deref()
            .filter(|p| p.join(PORTABLE_FOLDER).is_dir() || p.join(PORTABLE_MARKER).is_file())
            .map(|p| p.join(PORTABLE_FOLDER));
        let is_portable = places.forced_data.is_none() && portable.is_some();
        let data = places
            .forced_data
            .clone()
            .or(portable)
            .or_else(|| places.local_data.clone())
            .with_context(|| {
                format!("No folder was found for Spyglass data. Set {DATA_DIR_VARIABLE} to one.")
            })?;
        let data = std::path::absolute(&data)
            .with_context(|| format!("The data folder {} cannot be used", data.display()))?;
        let default_captures = match &places.pictures {
            Some(pictures) => pictures.join("Spyglass"),
            None => data.join("captures"),
        };
        let forced_captures = places
            .forced_captures
            .as_deref()
            .map(std::path::absolute)
            .transpose()
            .context("The capture folder cannot be used")?;
        Ok(Self {
            data,
            default_captures,
            forced_captures,
            portable: is_portable,
        })
    }

    pub fn data(&self) -> &Path {
        &self.data
    }
    pub fn is_portable(&self) -> bool {
        self.portable
    }
    pub fn settings_file(&self) -> PathBuf {
        self.data.join("settings.json")
    }
    pub fn history_file(&self) -> PathBuf {
        self.data.join("history.db")
    }
    /// What the resident remembers between runs. See `memory::Memory`.
    pub fn memory_file(&self) -> PathBuf {
        self.data.join("memory.json")
    }
    /// See `tidy::Tidy`.
    pub fn tidy_file(&self) -> PathBuf {
        self.data.join("tidy.json")
    }
    /// Notes about new captures, waiting for the studio.
    pub fn inbox(&self) -> PathBuf {
        self.data.join("inbox")
    }
    /// See `log`. Holds nothing private, so a tester can send it.
    pub fn logs(&self) -> PathBuf {
        self.data.join("logs")
    }
    /// Jobs, results and downloaded engines of the work on this computer. See `ai`.
    pub fn ai(&self) -> PathBuf {
        self.data.join("ai")
    }
    /// Editable annotations, linked to their originals.
    pub fn edits(&self) -> PathBuf {
        self.data.join("edits")
    }
    /// Used when the capture folder cannot be written to, so the capture is not lost.
    pub fn rescued_captures(&self) -> PathBuf {
        self.data.join("rescued captures")
    }
    /// The capture folder for the `capture_folder` setting. A relative folder starts at the data
    /// folder, so a portable copy can keep its captures with it.
    pub fn captures(&self, setting: Option<&Path>) -> PathBuf {
        if let Some(forced) = &self.forced_captures {
            return forced.clone();
        }
        match setting {
            Some(folder) if !folder.as_os_str().is_empty() => self.data.join(folder),
            _ => self.default_captures.clone(),
        }
    }
}

/// The manual: the page with a search beside this program, or else the user guide on the internet.
pub fn help() -> PathBuf {
    let beside = program_folder().map(|p| p.join("help.html"));
    let page = beside.filter(|p| p.is_file()).and_then(|page| {
        if !from_store() {
            return Some(page);
        }
        // The browser may not read the folder of the package.
        let data = Paths::find().ok()?.data().to_path_buf();
        std::fs::create_dir_all(&data).ok()?;
        let copy = data.join("help.html");
        std::fs::copy(page, &copy).ok()?;
        Some(copy)
    });
    page.unwrap_or_else(|| {
        "https://github.com/Nautic-Administration-Tools/spyglass-capture/blob/main/docs/user-guide.md"
            .into()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn places(root: &Path) -> Places {
        fs::create_dir_all(root.join("program")).unwrap();
        Places {
            forced_data: None,
            forced_captures: None,
            program_folder: Some(root.join("program")),
            local_data: Some(root.join("local")),
            pictures: Some(root.join("pictures")),
        }
    }

    #[test]
    fn uses_local_data_then_portable_then_the_forced_folder() {
        let dir = tempfile::tempdir().unwrap();
        let mut places = places(dir.path());
        let normal = Paths::choose(&places).unwrap();
        assert_eq!(
            (normal.data(), normal.is_portable()),
            (&*dir.path().join("local"), false)
        );

        let portable_data = dir.path().join("program").join(PORTABLE_FOLDER);
        let marker = dir.path().join("program").join(PORTABLE_MARKER);
        fs::write(&marker, "").unwrap();
        let portable = Paths::choose(&places).unwrap();
        assert_eq!(
            (portable.data(), portable.is_portable()),
            (&*portable_data, true)
        );
        fs::remove_file(marker).unwrap();
        fs::create_dir(&portable_data).unwrap();
        assert_eq!(Paths::choose(&places).unwrap(), portable);

        places.forced_data = Some(dir.path().join("forced"));
        let forced = Paths::choose(&places).unwrap();
        assert_eq!(
            (forced.data(), forced.is_portable()),
            (&*dir.path().join("forced"), false)
        );
        assert!(
            !dir.path().join("forced").exists(),
            "choosing must not create folders"
        );
    }

    #[test]
    fn the_package_of_the_store_has_its_own_data_folder() {
        let dir = tempfile::tempdir().unwrap();
        let (program, local) = (dir.path().join("program"), dir.path().join("local"));
        fs::create_dir_all(&program).unwrap();
        assert_eq!(store_data(&program, &local), None);
        fs::write(program.join(STORE_MARKER), "maker.Name_abc123\n").unwrap();
        let expected = local.join("Packages/maker.Name_abc123/LocalState");
        assert_eq!(store_data(&program, &local), Some(expected));
        for bad in ["", "..\\..\\other", "a/b"] {
            fs::write(program.join(STORE_MARKER), bad).unwrap();
            assert_eq!(store_data(&program, &local), None, "{bad}");
        }
        assert!(!from_store());
    }

    #[test]
    fn captures_go_to_pictures_unless_set() {
        let dir = tempfile::tempdir().unwrap();
        let mut places = places(dir.path());
        let paths = Paths::choose(&places).unwrap();
        assert_eq!(
            paths.captures(None),
            dir.path().join("pictures").join("Spyglass")
        );
        assert_eq!(paths.captures(Some(Path::new(""))), paths.captures(None));
        assert_eq!(
            paths.captures(Some(Path::new("shots"))),
            dir.path().join("local").join("shots")
        );
        let own = dir.path().join("own");
        assert_eq!(paths.captures(Some(&own)), own);
        places.pictures = None;
        let paths = Paths::choose(&places).unwrap();
        assert_eq!(
            paths.captures(None),
            dir.path().join("local").join("captures")
        );
    }

    #[test]
    fn the_forced_capture_folder_wins_over_the_setting_and_moves_nothing_else() {
        let dir = tempfile::tempdir().unwrap();
        let mut places = places(dir.path());
        let normal = Paths::choose(&places).unwrap();
        places.forced_captures = Some(dir.path().join("test captures"));
        let paths = Paths::choose(&places).unwrap();
        for setting in [None, Some(dir.path())] {
            assert_eq!(paths.captures(setting), dir.path().join("test captures"));
        }
        assert_eq!(paths.data(), normal.data());
    }

    #[test]
    fn no_folder_at_all_is_an_error() {
        let error = Paths::choose(&Places::default()).unwrap_err().to_string();
        assert!(error.contains(DATA_DIR_VARIABLE));
    }
}
