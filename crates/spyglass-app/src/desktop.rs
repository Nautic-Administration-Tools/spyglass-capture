//! File dialogs and the file manager. The only place in the studio that opens them.
use anyhow::{Context, Result};
use spyglass_platform::RecycleError;
use std::path::{Path, PathBuf};

/// Name and extensions, such as `("Pictures", &["png"])`.
pub type Filter = (&'static str, &'static [&'static str]);

/// The dialogs wait for the user, so call them on a job. `None`: the user closed the dialog.
pub trait Desktop: Send + Sync {
    fn choose_folder(&self, title: &str, start: Option<&Path>) -> Option<PathBuf>;
    fn choose_file(&self, title: &str, filter: Filter) -> Option<PathBuf>;
    /// The dialog itself asks before it takes the name of an existing file.
    fn choose_new_file(
        &self,
        title: &str,
        start: &Path,
        filters: &[Filter],
    ) -> Result<Option<PathBuf>>;
    fn show_in_folder(&self, file: &Path) -> Result<()>;
    /// Opens a file with the program that the system has for it.
    fn open_file(&self, file: &Path) -> Result<()>;
    /// Never deletes a file for good.
    fn recycle(&self, file: &Path) -> Result<(), RecycleError> {
        spyglass_platform::move_to_recycle_bin(file)
    }
}

pub struct SystemDesktop;

#[cfg(windows)]
impl Desktop for SystemDesktop {
    fn choose_folder(&self, title: &str, start: Option<&Path>) -> Option<PathBuf> {
        let dialog = rfd::FileDialog::new().set_title(title);
        let start = start.filter(|folder| folder.is_dir());
        match start {
            Some(folder) => dialog.set_directory(folder).pick_folder(),
            None => dialog.pick_folder(),
        }
    }

    fn choose_file(&self, title: &str, (name, extensions): Filter) -> Option<PathBuf> {
        let dialog = rfd::FileDialog::new().set_title(title);
        dialog.add_filter(name, extensions).pick_file()
    }

    fn choose_new_file(
        &self,
        title: &str,
        start: &Path,
        filters: &[Filter],
    ) -> Result<Option<PathBuf>> {
        let kinds = filters.iter().map(|(label, extensions)| {
            let extension = extensions.first().copied().unwrap_or_default();
            ((*label).to_owned(), extension.to_owned())
        });
        let request = spyglass_platform::SaveRequest {
            title: title.into(),
            folder: start.parent().unwrap_or(Path::new("")).into(),
            name: crate::picture::stem(start),
            kinds: kinds.collect(),
            kind: 0,
        };
        spyglass_platform::ask_save_path(&request)
    }

    fn show_in_folder(&self, file: &Path) -> Result<()> {
        use std::os::windows::process::CommandExt;
        // Explorer reads its own notation: the quotes belong around the path only. A path cannot
        // contain a quote. Explorer answers with an error code even when it worked.
        std::process::Command::new("explorer.exe")
            .raw_arg(format!("/select,\"{}\"", file.display()))
            .spawn()
            .context("The folder could not be opened")?;
        Ok(())
    }

    fn open_file(&self, file: &Path) -> Result<()> {
        use std::os::windows::process::CommandExt;
        // As for `show_in_folder`. Explorer starts the usual program for this kind of file.
        std::process::Command::new("explorer.exe")
            .raw_arg(format!("\"{}\"", file.display()))
            .spawn()
            .context("The file could not be opened")?;
        Ok(())
    }
}

#[cfg(not(windows))]
impl Desktop for SystemDesktop {
    fn choose_folder(&self, _: &str, _: Option<&Path>) -> Option<PathBuf> {
        None
    }
    fn choose_file(&self, _: &str, _: Filter) -> Option<PathBuf> {
        None
    }
    fn choose_new_file(&self, _: &str, _: &Path, _: &[Filter]) -> Result<Option<PathBuf>> {
        Err(anyhow::anyhow!("not built")).context("The file dialog is not available here yet")
    }
    fn show_in_folder(&self, _: &Path) -> Result<()> {
        Err(anyhow::anyhow!("not built")).context("The folder cannot be opened on this system yet")
    }
    fn open_file(&self, _: &Path) -> Result<()> {
        Err(anyhow::anyhow!("not built")).context("Files cannot be opened on this system yet")
    }
}
