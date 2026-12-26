//! What the windows share: settings, plugins, the clipboard and the other services of the system.
use crate::{
    ai::system::{AiSystem, NoAi, SystemAi},
    audio::probe::{NoSounds, RecorderProbe, SoundProbe},
    desktop::{Desktop, SystemDesktop},
    secrets::SystemSecrets,
    settings::store::SettingsStore,
    share::memory::ShareMemory,
};
use anyhow::{Context as _, Result};
use spyglass_core::{
    job::JobContext,
    library::{Autosaver, Library},
    log,
    naming::Stamp,
    paths::Paths,
    registry::{Origin, Problem, Registry, Values},
    settings::{self, SettingsError},
    Bitmap,
};
use spyglass_platform::Clipboard;
use spyglass_plugin_client::{FailureKind, LoadedPlugin, PluginEffect, PluginHost, WorkerConfig};
use spyglass_share::{http::HttpOptions, package::Plugins, LoadProblem, SecretStore};
use spyglass_ui_model::studio::{ask_resident, Question, Status, BACKGROUND};
use std::{
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Mutex, PoisonError, RwLock,
    },
    time::Duration,
};

/// For "Try again with more time".
pub const MORE_TIME: Duration = Duration::from_secs(120);

/// Everything that plugins and Spyglass itself offer, from the one registry.
#[derive(Clone, Default)]
pub struct Tools {
    pub registry: Registry,
    loaded: Vec<LoadedPlugin>,
    pub problems: Vec<LoadProblem>,
    pub without_plugins: bool,
}

pub struct EffectTrouble {
    pub problem: Problem,
    /// `None` for an effect of Spyglass itself.
    pub kind: Option<FailureKind>,
}

impl Tools {
    fn plugin_effect(&self, id: &str) -> Option<PluginEffect> {
        let mut effects = self.loaded.iter().flat_map(LoadedPlugin::effects);
        effects.find(|e| {
            use spyglass_core::registry::ImageEffect;
            e.descriptor().id == id
        })
    }

    fn loaded(&self, plugin: &str) -> Option<&LoadedPlugin> {
        self.loaded.iter().find(|loaded| {
            use spyglass_core::registry::ImageEffect;
            loaded.effects().first().is_some_and(
                |e| matches!(&e.descriptor().origin, Origin::Plugin { id, .. } if id == plugin),
            )
        })
    }

    pub fn is_paused(&self, plugin: &str) -> bool {
        self.loaded(plugin).is_some_and(LoadedPlugin::paused)
    }

    pub fn keep_trying(&self, plugin: &str) {
        if let Some(plugin) = self.loaded(plugin) {
            plugin.keep_trying();
        }
    }

    pub fn run_effect(
        &self,
        id: &str,
        image: &Bitmap,
        values: &Values,
        more_time: bool,
        job: &JobContext,
    ) -> Result<Bitmap, EffectTrouble> {
        let own = |problem| EffectTrouble {
            problem,
            kind: None,
        };
        if let Some(effect) = self.plugin_effect(id) {
            let effect = match more_time {
                true => effect.with_time_limit(MORE_TIME),
                false => effect,
            };
            return effect.run(image, values, job).map_err(|failure| {
                use spyglass_core::registry::ImageEffect;
                EffectTrouble {
                    problem: failure.problem(&effect.descriptor().label),
                    kind: Some(failure.kind),
                }
            });
        }
        let effect = self.registry.effect(id).ok_or_else(|| {
            own(Problem::new(
                "This effect is no longer there. Its plugin was turned off or removed.",
                format!("no effect {id}"),
            ))
        })?;
        effect.apply(image, values, job).map_err(own)
    }
}

pub type AskResident = Arc<dyn Fn(&Question) -> Result<Status> + Send + Sync>;

/// Starts the resident beside this program.
pub fn start_resident() -> Result<()> {
    let name = format!("spyglass{}", std::env::consts::EXE_SUFFIX);
    let program = std::env::current_exe()?.with_file_name(name);
    std::process::Command::new(&program)
        .arg(BACKGROUND)
        .spawn()
        .with_context(|| format!("{} could not be started", program.display()))?;
    Ok(())
}

/// The settings of the studio. Saving waits a moment for its turn, so that what the tray program or
/// an assistant changes at the same time is not lost.
pub struct SharedSettings {
    store: SettingsStore,
    path: std::path::PathBuf,
}

impl SharedSettings {
    fn open(path: std::path::PathBuf) -> Self {
        Self {
            store: SettingsStore::open(path.clone()),
            path,
        }
    }

    /// Writes the changes into the newest version of the file. Waits for the disk.
    pub fn save(&self) -> Result<(), SettingsError> {
        // Without its turn it saves all the same: the user must not lose a change.
        let _turn = settings::lock(&self.path, settings::A_MOMENT);
        self.store.save()
    }
}

impl std::ops::Deref for SharedSettings {
    type Target = SettingsStore;
    fn deref(&self) -> &SettingsStore {
        &self.store
    }
}

pub struct Services {
    pub paths: Paths,
    pub settings: SharedSettings,
    pub library: Library,
    pub saver: Autosaver,
    pub clipboard: Arc<dyn Clipboard>,
    pub secrets: Arc<dyn SecretStore>,
    pub desktop: Arc<dyn Desktop>,
    pub plugins: Plugins,
    pub host: Option<PluginHost>,
    pub http: HttpOptions,
    pub share_memory: ShareMemory,
    pub resident: AskResident,
    /// Lists sound sources and measures their level.
    pub sounds: Arc<dyn SoundProbe>,
    /// The worker for reading and transcribing, and the menu of Explorer.
    pub ai: Arc<dyn AiSystem>,
    /// Minutes between UTC and local time at a moment.
    pub local_minutes: fn(i64) -> i32,
    pub now_ms: fn() -> i64,
    tools: RwLock<Arc<Tools>>,
    /// One at a time, or an older state of the plugins could be the last one that is stored.
    loading: Mutex<()>,
    /// Goes up when edits were saved, so that pictures of captures are drawn again.
    edits: AtomicU64,
    gave_up_edits: AtomicBool,
    /// Goes up when captures came into the history or left it.
    captures: Arc<AtomicU64>,
    /// The capture in the editor of each window, so that none is opened twice.
    editing: Mutex<Vec<(u64, std::path::PathBuf)>>,
}

impl Services {
    pub fn of_this_computer(paths: Paths) -> Self {
        let folder = paths.data().to_path_buf();
        let secrets = SystemSecrets::new(spyglass_platform::secret_store());
        let mut services = Self::new(
            paths,
            spyglass_platform::clipboard().into(),
            Arc::new(secrets),
            Arc::new(SystemDesktop),
            Arc::new(move |question| ask_resident(&folder, question)),
        )
        .with_worker(WorkerConfig::beside_this_program().ok());
        services.sounds = Arc::new(RecorderProbe::beside_this_program());
        services.ai = Arc::new(SystemAi);
        services
    }

    pub fn new(
        paths: Paths,
        clipboard: Arc<dyn Clipboard>,
        secrets: Arc<dyn SecretStore>,
        desktop: Arc<dyn Desktop>,
        resident: AskResident,
    ) -> Self {
        let library = Library::new(paths.edits(), paths.rescued_captures());
        Self {
            settings: SharedSettings::open(paths.settings_file()),
            saver: Autosaver::start(library.clone()),
            library,
            clipboard,
            secrets,
            desktop,
            plugins: Plugins::new(paths.data()),
            host: None,
            http: HttpOptions::default(),
            share_memory: ShareMemory::open(paths.data().join("sharing.json")),
            resident,
            sounds: Arc::new(NoSounds),
            ai: Arc::new(NoAi),
            local_minutes: spyglass_platform::utc_offset_minutes,
            now_ms: || {
                let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
                now.map_or(0, |time| time.as_millis() as i64)
            },
            tools: RwLock::default(),
            loading: Mutex::default(),
            edits: AtomicU64::new(0),
            gave_up_edits: AtomicBool::new(false),
            editing: Mutex::default(),
            captures: Arc::default(),
            paths,
        }
    }

    fn with_worker(self, config: Option<WorkerConfig>) -> Self {
        Self {
            host: config.map(PluginHost::new),
            ..self
        }
    }

    pub fn tools(&self) -> Arc<Tools> {
        self.tools
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Fills the registry. Call it at start and after every change to a plugin, off the UI
    /// thread. It uses no network and starts no plugin.
    pub fn load_tools(&self, without_plugins: bool) {
        let _one = self.loading.lock().unwrap_or_else(PoisonError::into_inner);
        self.load_now(without_plugins);
    }

    fn load_now(&self, without_plugins: bool) {
        let mut tools = Tools {
            without_plugins,
            ..Tools::default()
        };
        if let Err(problem) = spyglass_render::register_builtin(&mut tools.registry) {
            log::failed("Loading the built-in tools", &problem.detail);
        }
        let plugins = (!without_plugins).then_some(&self.plugins);
        tools.problems = spyglass_share::register(
            &mut tools.registry,
            plugins,
            self.secrets.clone(),
            &self.http,
        );
        if let (Some(plugins), Some(host)) = (plugins, &self.host) {
            let (loaded, problems) =
                spyglass_share::register_effects(&mut tools.registry, plugins, host);
            tools.loaded = loaded;
            for problem in problems {
                if !tools.problems.contains(&problem) {
                    tools.problems.push(problem);
                }
            }
        }
        *self.tools.write().unwrap_or_else(PoisonError::into_inner) = Arc::new(tools);
    }

    pub fn reload_tools(&self) {
        let _one = self.loading.lock().unwrap_or_else(PoisonError::into_inner);
        self.load_now(self.tools().without_plugins);
    }

    pub fn local_time(&self, unix_ms: i64) -> Stamp {
        Stamp::from_unix_ms(unix_ms, (self.local_minutes)(unix_ms))
    }

    pub fn captures(&self) -> Arc<AtomicU64> {
        self.captures.clone()
    }

    pub fn captures_changed(&self) {
        self.captures.fetch_add(1, Ordering::Relaxed);
    }

    /// What the window with this number has in its editor, or is about to have.
    pub fn set_editing(&self, window: u64, files: &[&std::path::Path]) {
        let mut all = self.editing.lock().unwrap_or_else(PoisonError::into_inner);
        all.retain(|(other, _)| *other != window);
        all.extend(files.iter().map(|file| (window, file.to_path_buf())));
    }

    pub fn is_edited_elsewhere(&self, window: u64, file: &std::path::Path) -> bool {
        let all = self.editing.lock().unwrap_or_else(PoisonError::into_inner);
        let mut others = all.iter().filter(|(other, _)| *other != window);
        others.any(|(_, open)| crate::recovery::is_same(open, file))
    }

    pub fn edits_changed(&self) {
        self.edits.fetch_add(1, Ordering::Relaxed);
    }
    /// The user chose to close an editor without its last edits.
    pub fn give_up_edits(&self) {
        self.gave_up_edits.store(true, Ordering::Relaxed);
    }
    pub fn gave_up_edits(&self) -> bool {
        self.gave_up_edits.load(Ordering::Relaxed)
    }
    pub fn edit_round(&self) -> u64 {
        self.edits.load(Ordering::Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use spyglass_core::settings::Settings;

    #[test]
    fn saving_waits_for_the_turn_of_another_program_but_not_long() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let shared = SharedSettings::open(path.clone());
        shared.change(|s| s.show_panel = false);
        std::thread::scope(|s| {
            let turn = settings::lock(&path, Duration::ZERO).unwrap();
            let mut other = Settings::load(&path).unwrap();
            let saving = s.spawn(|| shared.save());
            std::thread::sleep(settings::A_MOMENT / 4);
            other.video_countdown = 7;
            other.save(&path).unwrap();
            drop(turn);
            saving.join().unwrap().unwrap();
        });
        let file = Settings::load(&path).unwrap();
        assert!(!file.show_panel && file.video_countdown == 7);

        let _turn = settings::lock(&path, Duration::ZERO).unwrap();
        shared.change(|s| s.include_cursor = true);
        let start = std::time::Instant::now();
        shared.save().unwrap();
        assert!(start.elapsed() >= settings::A_MOMENT);
        assert!(Settings::load(&path).unwrap().include_cursor);
    }
}
