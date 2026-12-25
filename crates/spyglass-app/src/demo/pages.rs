//! Pictures of the windows that need services: here with made-up ones, in a temporary folder.
//! Nothing of this computer is read, recorded or changed.
use super::{offscreen, save, sounds::FakeSounds};
use crate::{
    audio::AudioPage,
    desktop::{Desktop, Filter},
    page::Page,
    services::Services,
    settings::SettingsPage,
};
use anyhow::Result;
use eframe::egui::{Theme, Vec2};
use spyglass_core::{
    audio::{AudioNow, AudioSource},
    paths::{Paths, Places},
    registry::Problem,
    settings::Settings,
    Bitmap,
};
use spyglass_platform::Clipboard;
use spyglass_share::{Secret, SecretStore};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

/// No clipboard, secrets or dialogs of this computer.
struct Nothing;

impl Clipboard for Nothing {
    fn set_image(&self, _: &Bitmap) -> Result<()> {
        Ok(())
    }
    fn set_text(&self, _: &str) -> Result<()> {
        Ok(())
    }
    fn image(&self) -> Result<Option<Bitmap>> {
        Ok(None)
    }
}

impl SecretStore for Nothing {
    fn get(&self, _: &str, _: &str) -> Result<Option<Secret>, Problem> {
        Ok(None)
    }
    fn set(&self, _: &str, _: &str, _: &Secret) -> Result<(), Problem> {
        Ok(())
    }
    fn delete(&self, _: &str, _: &str) -> Result<(), Problem> {
        Ok(())
    }
}

impl Desktop for Nothing {
    fn choose_folder(&self, _: &str, _: Option<&Path>) -> Option<PathBuf> {
        None
    }
    fn choose_file(&self, _: &str, _: Filter) -> Option<PathBuf> {
        None
    }
    fn choose_new_file(&self, _: &str, _: &Path, _: &[Filter]) -> Result<Option<PathBuf>> {
        Ok(None)
    }
    fn show_in_folder(&self, _: &Path) -> Result<()> {
        Ok(())
    }
    fn open_file(&self, _: &Path) -> Result<()> {
        Ok(())
    }
}

fn services(folder: &Path, consent: bool, recording: bool) -> Result<Arc<Services>> {
    let places = Places {
        forced_data: Some(folder.join("data")),
        pictures: Some(folder.join("Pictures")),
        ..Places::default()
    };
    let paths = Paths::choose(&places)?;
    let mut settings = Settings::default();
    settings.audio.consent_read = consent;
    settings.save(&paths.settings_file())?;
    let mut status = super::status();
    status.available.record_audio = true;
    status.audio = recording.then(|| AudioNow {
        started: true,
        ms: 754_000,
        sources: vec![AudioSource::DefaultSpeakers, AudioSource::DefaultMicrophone],
        levels: vec![34, 12],
        ..AudioNow::default()
    });
    let mut services = Services::new(
        paths,
        Arc::new(Nothing),
        Arc::new(Nothing),
        Arc::new(Nothing),
        Arc::new(move |_| Ok(status.clone())),
    );
    services.sounds = Arc::new(FakeSounds::default());
    Ok(Arc::new(services))
}

fn picture(theme: Theme, mut page: impl Page, services: &Arc<Services>) -> Bitmap {
    let size: Vec2 = page.size();
    offscreen(theme, size, 1.5, 12, |ui| {
        page.show(ui, services);
        // The questions to the resident are answered on another thread.
        std::thread::sleep(Duration::from_millis(15));
    })
}

pub fn write() -> Result<()> {
    let folder = std::env::temp_dir().join(format!("spyglass-demo-{}", std::process::id()));
    for (theme, kind) in [(Theme::Light, "light"), (Theme::Dark, "dark")] {
        let states = [
            ("note", false, false),
            ("choose", true, false),
            ("recording", true, true),
        ];
        for (name, consent, recording) in states {
            let services = services(&folder, consent, recording)?;
            let image = picture(theme, AudioPage::default(), &services);
            save(&format!("audio-{name}-{kind}.png"), &image)?;
        }
        let services = services(&folder, true, false)?;
        let pages = [
            ("settings-general", SettingsPage::default()),
            (
                "settings-sounds",
                SettingsPage::showing(true, Some("audio.sources")),
            ),
        ];
        for (name, page) in pages {
            let image = picture(theme, page, &services);
            save(&format!("{name}-{kind}.png"), &image)?;
        }
    }
    // Only what was made here.
    let _ = std::fs::remove_dir_all(folder);
    Ok(())
}
