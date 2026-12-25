//! A checked package, and what the permission window says about it.
use super::{
    archive,
    state::{Installed, Kept},
    PackageLimits, MANIFEST, WASM,
};
use crate::{
    address::{Approval, Server},
    manifest::{Manifest, Version},
    secret::Secret,
    sxcu,
    text::quoted,
};
use spyglass_core::registry::Problem;
use spyglass_plugin_client::{PluginHost, WasmSource};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    sync::Arc,
};

/// A checked package in memory. What the user approves is exactly what gets installed.
#[derive(Debug)]
pub struct Candidate {
    pub manifest: Manifest,
    pub(super) files: BTreeMap<String, Vec<u8>>,
    pub(super) secrets: Vec<(String, Secret)>,
    pub(super) notes: Vec<String>,
    /// False for program code that the worker has not looked at yet.
    pub(super) checked: bool,
}

impl Candidate {
    pub fn open(path: &Path, limits: &PackageLimits) -> Result<Self, Problem> {
        let files = archive::read(path, limits)?;
        let source = std::str::from_utf8(&files[MANIFEST])
            .map_err(|_| Problem::new("plugin.toml is not correct text", "not UTF-8"))?;
        let manifest = Manifest::parse(source)?;
        if let Some(problem) = manifest.needs_newer_version() {
            return Err(problem);
        }
        match files.get(WASM) {
            Some(_) if !manifest.wasm => {
                return Err(Problem::new(
                    "The package contains program code that its plugin.toml does not mention",
                    format!("{}: unexpected {WASM}", manifest.id),
                ))
            }
            None if manifest.wasm => {
                return Err(Problem::new(
                    "The package has no plugin.wasm, but its plugin.toml mentions it",
                    format!("{}: {WASM} is missing", manifest.id),
                ))
            }
            _ => {}
        }
        Ok(Self {
            checked: !manifest.wasm,
            manifest,
            files,
            secrets: Vec::new(),
            notes: Vec::new(),
        })
    }

    /// Asks the worker whether `plugin.wasm` contains the effects and wants nothing that Spyglass
    /// does not offer. No code of the plugin runs. `install` refuses effects without this.
    pub fn check_effects(&mut self, host: &PluginHost) -> Result<(), Problem> {
        if self.checked {
            return Ok(());
        }
        let bytes = self.files.get(WASM).cloned().unwrap_or_default();
        let source: WasmSource = Arc::new(move || Ok(bytes.clone()));
        let effects: Vec<String> = self.manifest.effects.iter().map(|e| e.id.clone()).collect();
        host.check(&source, &effects)
            .map_err(|failure| failure.problem(&self.manifest.name))?;
        self.checked = true;
        Ok(())
    }

    /// An imported uploader is installed like any other plugin.
    pub fn from_sxcu(imported: sxcu::Imported) -> Self {
        let files = [(MANIFEST.to_string(), imported.source.into_bytes())].into();
        let secrets = imported
            .secrets
            .into_iter()
            .map(|s| (s.field, s.value))
            .collect();
        Self {
            manifest: imported.manifest,
            files,
            secrets,
            notes: imported.notes,
            checked: true,
        }
    }
}

/// One server in the permission window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerFact {
    pub server: Server,
    /// Who can see an upload, one sentence for each kind.
    pub audience: Vec<String>,
}

/// A key or password that the user entered earlier, and a server that gets it for the first time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredSecret {
    pub label: String,
    pub server: String,
}

/// Secrets from an earlier version or a removed plugin that a server gets for the first time.
/// The user typed them for somebody else.
pub(super) fn stored_secrets(
    manifest: &Manifest,
    installed: Option<&Installed>,
    kept: Option<&Kept>,
) -> Vec<StoredSecret> {
    let mut known: BTreeSet<&String> = kept.iter().flat_map(|k| &k.secrets).collect();
    let mut servers: BTreeSet<&String> = kept.iter().flat_map(|k| &k.servers).collect();
    if let Some(plugin) = installed {
        known.extend(&plugin.all_secrets);
        servers.extend(plugin.current.approvals.iter().map(|a| &a.host));
    }
    let mut found = Vec::new();
    for destination in &manifest.destinations {
        let host = &destination.server.host;
        if servers.contains(host) {
            continue;
        }
        for secret in manifest.secrets().filter(|s| known.contains(&s.id)) {
            let fact = StoredSecret {
                label: secret.label.clone(),
                server: host.clone(),
            };
            if destination.uses_secret(&secret.id) && !found.contains(&fact) {
                found.push(fact);
            }
        }
    }
    found
}

/// Everything the permission window needs. The texts are ours, not the author's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Facts {
    pub id: String,
    pub name: String,
    /// Show it together with "not verified".
    pub publisher: String,
    pub description: String,
    pub version: Version,
    pub servers: Vec<ServerFact>,
    /// Labels of the image effects.
    pub effects: Vec<String>,
    /// Labels of the secrets the plugin asks for.
    pub secrets: Vec<String>,
    /// The file already contains values for these secrets, possibly of somebody else.
    pub includes_secrets: bool,
    pub notes: Vec<String>,
    /// Already stored for an earlier version, and now also for another server.
    pub stored_secrets: Vec<StoredSecret>,
    /// The installed version names another author. Neither name is verified.
    pub previous_publisher: Option<String>,
    /// The version that this one replaces.
    pub replaces: Option<Version>,
    /// The new version wants something the user has not approved for the old one.
    pub asks_more: bool,
}

/// What the eye can miss in a server name.
fn name_hint(host: &str) -> Option<String> {
    let name = match host.rsplit_once(':') {
        Some((name, port)) if port.bytes().all(|b| b.is_ascii_digit()) => name,
        _ => host,
    };
    let name = name.trim_end_matches('.');
    if name.starts_with('[') || name.parse::<std::net::Ipv4Addr>().is_ok() {
        return None;
    }
    let labels: Vec<&str> = name.split('.').collect();
    if labels.iter().any(|l| l.starts_with("xn--")) {
        return Some(
            "Warning: this name has letters from other alphabets, which can look like \
             the letters of a name you know"
                .into(),
        );
    }
    if labels.len() <= 4 && name.len() <= 40 {
        return None;
    }
    // Without a list of all public endings, this shows one part more for names such as co.uk.
    let short_end = labels.len() > 2 && labels[labels.len() - 2].len() <= 3;
    let end = &labels[labels.len().saturating_sub(if short_end { 3 } else { 2 })..];
    Some(format!(
        "This long name ends in {}. The end tells whose server it is",
        end.join(".")
    ))
}

impl Facts {
    /// The lines of the permission window.
    pub fn sentences(&self) -> Vec<String> {
        let mut lines = Vec::new();
        if let Some(old) = &self.previous_publisher {
            lines.push(format!(
                "Warning: this version is from {}, not from {old}",
                self.publisher
            ));
        }
        for ServerFact { server, audience } in &self.servers {
            lines.push(format!("Sends the captures you choose to {}", server.host));
            lines.extend(name_hint(&server.host));
            lines.extend(audience.iter().cloned());
            if server.needs_http_approval() {
                let host = &server.host;
                lines.push(format!(
                    "Warning: others on the network can read what you send to {host}"
                ));
            }
            if server.private {
                lines.push(format!(
                    "{} is on this computer or in your local network",
                    server.host
                ));
            }
        }
        if !self.effects.is_empty() {
            // The plugin as a whole can still have destinations, so this is about its effects.
            let line = match self.servers.is_empty() {
                true => {
                    "Can change the images you use it on. \
                     Cannot access the internet or your files"
                }
                false => {
                    "Its effects can change the images you use them on. \
                     They cannot access the internet or your files"
                }
            };
            lines.push(line.into());
        }
        for label in &self.secrets {
            lines.push(format!(
                "Asks for {} and keeps it in your computer's password store",
                quoted(label)
            ));
        }
        for StoredSecret { label, server } in &self.stored_secrets {
            lines.push(format!(
                "Warning: the {} that is already stored will be sent to {server}",
                quoted(label)
            ));
        }
        if self.includes_secrets {
            lines.push("The file already contains a key or password. Check whose it is".into());
        }
        lines.extend(self.notes.iter().cloned());
        lines
    }

    /// What agreeing to the whole window means. Call it only after the user agreed.
    pub fn approve_all(&self) -> Vec<Approval> {
        self.servers
            .iter()
            .map(|s| Approval {
                host: s.server.host.clone(),
                plain_http: s.server.needs_http_approval(),
                private_network: s.server.private,
            })
            .collect()
    }
}
