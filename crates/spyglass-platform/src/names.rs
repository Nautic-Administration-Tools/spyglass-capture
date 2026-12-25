//! What people call the parts of their system. One table, so texts elsewhere need no conditions.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Names {
    pub system: &'static str,
    /// Shows files and folders.
    pub file_manager: &'static str,
    /// Keeps passwords and API keys.
    pub secret_store: &'static str,
    /// With its article, for "goes to the recycle bin".
    pub recycle_bin: &'static str,
    /// Holds the small icon of the resident.
    pub tray: &'static str,
}

pub const WINDOWS: Names = Names {
    system: "Windows",
    file_manager: "Explorer",
    secret_store: "Windows Credential Manager",
    recycle_bin: "the recycle bin",
    tray: "the tray",
};
pub const LINUX: Names = Names {
    system: "Linux",
    file_manager: "the file manager",
    secret_store: "the password store of your desktop",
    recycle_bin: "the trash",
    tray: "the tray",
};
pub const MACOS: Names = Names {
    system: "macOS",
    file_manager: "Finder",
    secret_store: "Keychain",
    recycle_bin: "the Trash",
    tray: "the menu bar",
};

/// The names on this system.
pub const NAMES: Names = if cfg!(windows) {
    WINDOWS
} else if cfg!(target_os = "macos") {
    MACOS
} else {
    LINUX
};
