//! Installs, switches and removes plugins. Nothing here uses the network.
mod archive;
mod effects;
mod facts;
mod state;
pub use facts::{Candidate, Facts, ServerFact, StoredSecret};

use crate::{
    address::{Approval, Server},
    http::{HttpDestination, HttpOptions},
    manifest::{DestinationSpec, Manifest, Version},
    secret::{Secret, SecretStore},
};
use sha2::{Digest, Sha256};
use spyglass_core::{
    files,
    registry::{Origin, Problem, SettingKind, SettingSpec, Value, Values},
};
use state::{Installed, Release, State};
use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

const MANIFEST: &str = "plugin.toml";
const WASM: &str = "plugin.wasm";
const TEMPORARY: &str = ".install-";

#[derive(Clone, Debug)]
pub struct PackageLimits {
    pub files: usize,
    pub unpacked_bytes: u64,
    pub icon_bytes: u64,
    pub manifest_bytes: u64,
}
impl Default for PackageLimits {
    fn default() -> Self {
        Self {
            files: 32,
            unpacked_bytes: 64 << 20,
            icon_bytes: 256 << 10,
            manifest_bytes: 256 << 10,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluginInfo {
    pub id: String,
    pub version: Version,
    pub enabled: bool,
    pub previous: Option<Version>,
    pub approvals: Vec<Approval>,
}

/// All installed plugins in one data folder.
pub struct Plugins {
    root: PathBuf,
    /// The lock file guards against a second program; this guards against a second thread.
    guard: Mutex<()>,
}

fn problem(message: &str, error: impl std::fmt::Display) -> Problem {
    Problem::new(message, format!("{message}: {error}"))
}

impl Plugins {
    pub fn new(data_folder: impl Into<PathBuf>) -> Self {
        Self {
            root: data_folder.into(),
            guard: Mutex::new(()),
        }
    }

    fn state(&self) -> Result<State, Problem> {
        State::load(&self.root)
    }

    /// Runs one change at a time, also across programs.
    fn change<T>(&self, work: impl FnOnce(State) -> Result<T, Problem>) -> Result<T, Problem> {
        let _thread = self.guard.lock().unwrap_or_else(|e| e.into_inner());
        let failed = |e: io::Error| problem("The plugin folder cannot be used", e);
        fs::create_dir_all(&self.root).map_err(failed)?;
        let lock = fs::File::create(self.root.join("plugins.lock")).map_err(failed)?;
        lock.lock().map_err(failed)?;
        work(self.state()?)
    }

    fn folder(&self, id: &str) -> PathBuf {
        self.root.join("plugins").join(id)
    }
    fn release_folder(&self, id: &str, version: Version) -> PathBuf {
        self.folder(id).join(version.to_string())
    }
    fn settings_file(&self, id: &str) -> PathBuf {
        self.root.join("plugin-settings").join(format!("{id}.json"))
    }

    pub fn list(&self) -> Result<Vec<PluginInfo>, Problem> {
        let state = self.state()?;
        Ok(state
            .plugins
            .into_iter()
            .map(|(id, p)| PluginInfo {
                id,
                version: p.current.version,
                enabled: p.enabled,
                previous: p.previous.map(|r| r.version),
                approvals: p.current.approvals,
            })
            .collect())
    }

    /// What to show before `install`. It changes nothing.
    pub fn facts(&self, candidate: &Candidate) -> Result<Facts, Problem> {
        let manifest = &candidate.manifest;
        let mut servers: Vec<ServerFact> = Vec::new();
        for destination in &manifest.destinations {
            let sentence = destination.visibility.sentence().to_string();
            // The same name with and without encryption needs two entries.
            match servers.iter_mut().find(|s| s.server == destination.server) {
                Some(fact) if fact.audience.contains(&sentence) => {}
                Some(fact) => fact.audience.push(sentence),
                None => servers.push(ServerFact {
                    server: destination.server.clone(),
                    audience: vec![sentence],
                }),
            }
        }
        let state = self.state()?;
        let installed = state.plugins.get(&manifest.id);
        let old = installed.map(|p| &p.current);
        // Unreadable means that nothing is known, so everything counts as new.
        let before = old.and_then(|old| self.load(&manifest.id, old).ok());
        let wider = |d: &DestinationSpec| {
            let known = before.iter().flat_map(|m| &m.destinations);
            !known
                .filter(|o| o.server == d.server)
                .any(|o| o.visibility == d.visibility)
        };
        let asks_more = old.is_some_and(|old| {
            servers.iter().any(|s| !covers(&old.approvals, &s.server))
                || manifest.secrets().any(|s| !old.secrets.contains(&s.id))
                || manifest.destinations.iter().any(wider)
        });
        let publisher = before.map(|m| m.publisher);
        let previous_publisher = publisher.filter(|p| *p != manifest.publisher);
        Ok(Facts {
            id: manifest.id.clone(),
            name: manifest.name.clone(),
            publisher: manifest.publisher.clone(),
            description: manifest.description.clone(),
            version: manifest.version,
            servers,
            effects: manifest.effects.iter().map(|e| e.label.clone()).collect(),
            secrets: manifest.secrets().map(|s| s.label.clone()).collect(),
            includes_secrets: !candidate.secrets.is_empty(),
            notes: candidate.notes.clone(),
            stored_secrets: facts::stored_secrets(
                manifest,
                installed,
                state.kept.get(&manifest.id),
            ),
            previous_publisher,
            replaces: old.map(|o| o.version).filter(|v| *v != manifest.version),
            asks_more,
        })
    }

    /// Call this only after the user agreed, and after `check_effects`. `approvals` must cover every server in the facts.
    /// It sends nothing and changes no default destination.
    pub fn install(
        &self,
        candidate: Candidate,
        approvals: &[Approval],
        secrets: &dyn SecretStore,
    ) -> Result<PluginInfo, Problem> {
        let Candidate {
            manifest,
            files,
            secrets: values,
            checked,
            ..
        } = candidate;
        if !checked {
            return Err(Problem::new(
                "The plugin was not added, because its effects were not checked",
                format!("{}: check_effects was not called", manifest.id),
            ));
        }
        for destination in &manifest.destinations {
            let server = &destination.server;
            if !covers(approvals, server) {
                return Err(Problem::new(
                    format!(
                        "The plugin was not added, because {} is not approved",
                        server.host
                    ),
                    format!("{}: approval missing for {}", manifest.id, server.host),
                ));
            }
        }
        let id = manifest.id.clone();
        let release = Release {
            version: manifest.version,
            files: files
                .iter()
                .map(|(name, bytes)| (name.clone(), hash(bytes)))
                .collect(),
            approvals: approvals
                .iter()
                .filter(|a| {
                    manifest
                        .destinations
                        .iter()
                        .any(|d| d.server.host == a.host)
                })
                .cloned()
                .collect(),
            secrets: manifest.secrets().map(|s| s.id.clone()).collect(),
        };
        self.change(|mut state| {
            self.sweep();
            let old = state.plugins.get(&id).cloned();
            let known = old
                .iter()
                .flat_map(|o| [Some(&o.current), o.previous.as_ref()])
                .flatten();
            let same = known.clone().find(|r| r.version == release.version);
            if same.is_some_and(|r| r.files != release.files) {
                return Err(Problem::new(
                    format!(
                        "A different version {} of this plugin is installed",
                        release.version
                    ),
                    format!("{id}: same version, other content"),
                ));
            }
            if same.is_none() && known.clone().any(|r| r.version > release.version) {
                return Err(Problem::new(
                    "A newer version of this plugin is installed",
                    format!("{id}: {} is older", release.version),
                ));
            }
            let target = self.release_folder(&id, release.version);
            // Unknown to the state file: left behind when an earlier install was interrupted.
            // Known but damaged: the same content replaces it.
            let fresh = same.is_none_or(|r| verify(&target, r).is_err());
            if fresh {
                self.unpack(&files, &target)?;
            }
            let mut undo = Undo {
                store: secrets,
                plugin: &id,
                old: Vec::new(),
            };
            let saved = undo.store_all(&values).and_then(|()| {
                let previous = old.as_ref().and_then(|o| {
                    if o.current.version == release.version {
                        o.previous.clone()
                    } else {
                        Some(o.current.clone())
                    }
                });
                let mut all_secrets = old
                    .as_ref()
                    .map_or_else(Default::default, |o| o.all_secrets.clone());
                all_secrets.extend(release.secrets.iter().cloned());
                all_secrets.extend(state.kept.remove(&id).into_iter().flat_map(|k| k.secrets));
                let current = release.clone();
                let next = Installed {
                    enabled: true,
                    current,
                    previous,
                    all_secrets,
                };
                state.plugins.insert(id.clone(), next);
                state.save(&self.root)
            });
            if let Err(e) = saved {
                undo.restore();
                if fresh && same.is_none() {
                    let _ = fs::remove_dir_all(&target);
                    let _ = fs::remove_dir(self.folder(&id));
                }
                return Err(e);
            }
            let next = &state.plugins[&id];
            let kept = next.previous.as_ref().map(|r| r.version);
            for gone in known
                .map(|r| r.version)
                .filter(|v| *v != release.version && Some(*v) != kept)
            {
                let _ = fs::remove_dir_all(self.release_folder(&id, gone));
            }
            Ok(PluginInfo {
                id: id.clone(),
                version: release.version,
                enabled: true,
                previous: kept,
                approvals: next.current.approvals.clone(),
            })
        })
    }

    /// Writes to a temporary folder beside the target, then renames it in one step.
    fn unpack(&self, files: &BTreeMap<String, Vec<u8>>, target: &Path) -> Result<(), Problem> {
        let write = || -> io::Result<()> {
            let plugins = self.root.join("plugins");
            fs::create_dir_all(&plugins)?;
            let folder = tempfile::Builder::new()
                .prefix(TEMPORARY)
                .tempdir_in(&plugins)?;
            for (name, bytes) in files {
                let mut file = fs::File::create_new(folder.path().join(name))?;
                io::Write::write_all(&mut file, bytes)?;
                file.sync_all()?;
            }
            if target.exists() {
                fs::remove_dir_all(target)?;
            }
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            if let Err(e) = files::rename_with_retry(folder.path(), target) {
                // Succeeds only when it is empty, so an installed version stays.
                let _ = target.parent().map(fs::remove_dir);
                return Err(e);
            }
            // Its content moved away; there is nothing left to delete.
            let _ = folder.keep();
            Ok(())
        };
        write().map_err(|e| problem("The plugin could not be saved", e))
    }

    /// Removes what an interrupted install left behind. Other programs are locked out here.
    fn sweep(&self) {
        for entry in fs::read_dir(self.root.join("plugins"))
            .into_iter()
            .flatten()
            .flatten()
        {
            if entry.file_name().to_string_lossy().starts_with(TEMPORARY) {
                let _ = fs::remove_dir_all(entry.path());
            }
        }
    }

    fn update<T>(
        &self,
        id: &str,
        work: impl FnOnce(&mut Installed) -> Result<T, Problem>,
    ) -> Result<T, Problem> {
        self.change(|mut state| {
            let result = work(state.plugins.get_mut(id).ok_or_else(|| missing(id))?)?;
            state.save(&self.root)?;
            Ok(result)
        })
    }

    /// A disabled plugin keeps its settings and secrets.
    pub fn set_enabled(&self, id: &str, enabled: bool) -> Result<(), Problem> {
        self.update(id, |plugin| {
            plugin.enabled = enabled;
            Ok(())
        })
    }

    /// Exchanges the current and the previous version, each with its own approvals.
    pub fn go_back(&self, id: &str) -> Result<Version, Problem> {
        self.update(id, |plugin| {
            let previous = plugin.previous.take().ok_or_else(|| {
                Problem::new(
                    "There is no previous version",
                    format!("{id}: no previous version"),
                )
            })?;
            verify(&self.release_folder(id, previous.version), &previous)?;
            plugin.previous = Some(std::mem::replace(&mut plugin.current, previous));
            Ok(plugin.current.version)
        })
    }

    /// For a server whose name turned out to be in a private network. See `PRIVATE_NETWORK`.
    pub fn approve_private_network(&self, id: &str, host: &str) -> Result<(), Problem> {
        self.update(id, |plugin| {
            let approvals = plugin.current.approvals.iter_mut();
            let found = approvals.filter(|a| a.host == host);
            // With and without encryption are two approvals for one name.
            match found.map(|a| a.private_network = true).count() {
                0 => Err(missing(host)),
                _ => Ok(()),
            }
        })
    }

    /// Deletes the plugin and its settings. Without `secrets` the stored secrets stay.
    pub fn remove(&self, id: &str, secrets: Option<&dyn SecretStore>) -> Result<(), Problem> {
        self.change(|mut state| {
            let plugin = state.plugins.get(id);
            if plugin.is_none() && !(secrets.is_some() && state.kept.contains_key(id)) {
                return Err(missing(id));
            }
            // First, because the state file is the only place that knows their names.
            let mut kept = state.kept.get(id).cloned().unwrap_or_default();
            if let Some(plugin) = plugin {
                kept.secrets.extend(plugin.all_secrets.iter().cloned());
                let approvals = plugin.current.approvals.iter();
                kept.servers.extend(approvals.map(|a| a.host.clone()));
            }
            if let Some(store) = secrets {
                for field in &kept.secrets {
                    store.delete(id, field)?;
                }
                kept.secrets.clear();
            }
            for (path, folder) in [(self.settings_file(id), false), (self.folder(id), true)] {
                let gone = if folder {
                    fs::remove_dir_all(&path)
                } else {
                    fs::remove_file(&path)
                };
                match gone {
                    Err(e) if e.kind() != io::ErrorKind::NotFound => {
                        return Err(problem("The plugin could not be removed completely", e))
                    }
                    _ => {}
                }
            }
            state.plugins.remove(id);
            state.kept.remove(id);
            if !kept.secrets.is_empty() {
                state.kept.insert(id.into(), kept);
            }
            state.save(&self.root)
        })
    }

    /// What the user chose. A choice that the installed version does not have any more is left out,
    /// so its default counts, and the others can still be saved.
    pub fn settings(&self, id: &str) -> Result<Values, Problem> {
        let state = self.state()?;
        let plugin = state.plugins.get(id).ok_or_else(|| missing(id))?;
        match fs::read(self.settings_file(id)) {
            Ok(bytes) => {
                let mut values: Values = serde_json::from_slice(&bytes)
                    .map_err(|e| problem("The settings of this plugin cannot be read", e))?;
                if let Some(specs) = self.specs(id, &plugin.current) {
                    values.retain(|name, value| {
                        let spec = specs.iter().find(|spec| spec.id == *name);
                        spec.is_some_and(|spec| fits(&spec.kind, value))
                    });
                }
                Ok(values)
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Values::new()),
            Err(e) => Err(problem("The settings of this plugin cannot be read", e)),
        }
    }

    /// Reads only `plugin.toml`: the program code can be large. `None` when it was changed.
    fn specs(&self, id: &str, release: &Release) -> Option<Vec<SettingSpec>> {
        let bytes = fs::read(self.release_folder(id, release.version).join(MANIFEST)).ok()?;
        if release.files.get(MANIFEST) != Some(&hash(&bytes)) {
            return None;
        }
        let manifest = Manifest::parse(std::str::from_utf8(&bytes).ok()?).ok()?;
        Some(manifest.settings)
    }

    /// Refuses a secret: those belong in the `SecretStore`.
    pub fn save_settings(&self, id: &str, values: &Values) -> Result<(), Problem> {
        self.change(|state| {
            let plugin = state.plugins.get(id).ok_or_else(|| missing(id))?;
            let manifest = self.load(id, &plugin.current)?;
            for name in values.keys() {
                match manifest.settings.iter().find(|s| s.id == *name) {
                    Some(spec) if spec.kind != SettingKind::Secret => {}
                    _ => {
                        return Err(Problem::new(
                            "A setting of this plugin could not be saved",
                            format!("{id}: {} is secret or unknown", name.escape_debug()),
                        ))
                    }
                }
            }
            let bytes = serde_json::to_vec_pretty(values)
                .map_err(|e| problem("The settings could not be saved", e))?;
            files::write_atomic(&self.settings_file(id), &bytes)
                .map_err(|e| problem("The settings could not be saved", e))
        })
    }

    fn load(&self, id: &str, release: &Release) -> Result<Manifest, Problem> {
        let files = verify(&self.release_folder(id, release.version), release)?;
        let source = files
            .get(MANIFEST)
            .map(|b| String::from_utf8_lossy(b).into_owned());
        let manifest = Manifest::parse(&source.unwrap_or_default())?;
        if manifest.id != id || manifest.version != release.version {
            return Err(damaged(format!("{id}: plugin.toml names another plugin")));
        }
        Ok(manifest)
    }

    pub fn manifest(&self, id: &str) -> Result<Manifest, Problem> {
        let state = self.state()?;
        self.load(
            id,
            &state.plugins.get(id).ok_or_else(|| missing(id))?.current,
        )
    }

    /// The destinations of every enabled plugin, and the plugins that could not be loaded.
    pub(crate) fn destinations(
        &self,
        secrets: &Arc<dyn SecretStore>,
        options: &HttpOptions,
    ) -> (Vec<HttpDestination>, Vec<(String, Problem)>) {
        let (mut found, mut problems) = (Vec::new(), Vec::new());
        let state = match self.state() {
            Ok(state) => state,
            Err(e) => return (found, vec![(String::new(), e)]),
        };
        for (id, plugin) in state.plugins.into_iter().filter(|(_, p)| p.enabled) {
            match self.load(&id, &plugin.current) {
                Ok(manifest) => found.extend(HttpDestination::from_manifest(
                    &manifest,
                    Origin::Plugin {
                        id,
                        publisher: manifest.publisher.clone(),
                    },
                    &plugin.current.approvals,
                    secrets,
                    options,
                )),
                Err(e) => problems.push((id, e)),
            }
        }
        (found, problems)
    }
}

fn missing(id: &str) -> Problem {
    Problem::new(
        "This plugin is not installed",
        format!("{} is not installed", id.escape_debug()),
    )
}

fn damaged(detail: String) -> Problem {
    Problem::new(
        "The files of this plugin were changed or are missing. Add it again",
        detail,
    )
}

fn fits(kind: &SettingKind, value: &Value) -> bool {
    match (kind, value) {
        (SettingKind::Text { .. }, Value::Text(_))
        | (SettingKind::Toggle { .. }, Value::Toggle(_))
        | (SettingKind::Color { .. }, Value::Color(_)) => true,
        (SettingKind::Choice { options, .. }, Value::Text(text)) => options.contains(text),
        (SettingKind::Slider { min, max, .. }, Value::Number(n)) => (*min..=*max).contains(n),
        _ => false,
    }
}

/// The exact host, and an explicit yes for each risk that is known before sending.
fn covers(approvals: &[Approval], server: &Server) -> bool {
    approvals.iter().any(|a| {
        a.host == server.host
            && (a.plain_http || !server.needs_http_approval())
            && (a.private_network || !server.private)
    })
}

fn hash(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Returns the content that was checked, so nothing can change between check and use.
fn verify(folder: &Path, release: &Release) -> Result<BTreeMap<String, Vec<u8>>, Problem> {
    release
        .files
        .iter()
        .map(|(name, expected)| {
            let bytes = fs::read(folder.join(name)).map_err(|e| damaged(format!("{name}: {e}")))?;
            if hash(&bytes) != *expected {
                return Err(damaged(format!("{name}: other content than at install")));
            }
            Ok((name.clone(), bytes))
        })
        .collect()
}

/// Puts earlier secrets back when an install fails.
struct Undo<'a> {
    store: &'a dyn SecretStore,
    plugin: &'a str,
    old: Vec<(String, Option<Secret>)>,
}

impl Undo<'_> {
    fn store_all(&mut self, values: &[(String, Secret)]) -> Result<(), Problem> {
        for (field, value) in values {
            self.old
                .push((field.clone(), self.store.get(self.plugin, field)?));
            self.store.set(self.plugin, field, value)?;
        }
        Ok(())
    }
    fn restore(&self) {
        for (field, old) in &self.old {
            let _ = match old {
                Some(value) => self.store.set(self.plugin, field, value),
                None => self.store.delete(self.plugin, field),
            };
        }
    }
}
