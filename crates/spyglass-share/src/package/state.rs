//! `plugins-state.json`: what is installed, what was approved, and the file hashes.
use super::problem;
use crate::{
    address::Approval,
    manifest::{is_plugin_id, Version},
};
use serde::{Deserialize, Serialize};
use spyglass_core::{files, registry::Problem};
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    path::Path,
};

const FILE: &str = "plugins-state.json";
const FORMAT: u32 = 1;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Release {
    pub version: Version,
    /// SHA-256 of each file.
    pub files: BTreeMap<String, String>,
    pub approvals: Vec<Approval>,
    /// Names of the secret fields, never their values.
    pub secrets: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Installed {
    pub enabled: bool,
    pub current: Release,
    pub previous: Option<Release>,
    /// Secret fields of every version so far, so that removal can find them all.
    pub all_secrets: BTreeSet<String>,
}

/// A removed plugin whose secrets the user kept.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Kept {
    /// These may get the secrets again. Another server may not, without a word about it.
    pub servers: BTreeSet<String>,
    pub secrets: BTreeSet<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct State {
    format: u32,
    pub plugins: BTreeMap<String, Installed>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub kept: BTreeMap<String, Kept>,
}

impl State {
    /// An unreadable file is reported and stays as it is. Starting empty would lose approvals.
    pub fn load(root: &Path) -> Result<Self, Problem> {
        let failed = "The list of plugins cannot be read";
        let bytes = match files::read(&root.join(FILE)) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                return Ok(Self {
                    format: FORMAT,
                    plugins: BTreeMap::new(),
                    kept: BTreeMap::new(),
                })
            }
            Err(e) => return Err(problem(failed, e)),
        };
        let state: Self = serde_json::from_slice(&bytes).map_err(|e| problem(failed, e))?;
        if state.format != FORMAT {
            return Err(problem(failed, format!("format {}", state.format)));
        }
        // These become paths, and a remove deletes them.
        let known = |r: &Release| {
            r.files
                .keys()
                .all(|f| super::archive::NAMES.contains(&f.as_str()))
        };
        let safe = state.plugins.iter().all(|(id, p)| {
            is_plugin_id(id) && known(&p.current) && p.previous.as_ref().is_none_or(known)
        });
        if !safe || !state.kept.keys().all(|id| is_plugin_id(id)) {
            return Err(problem(failed, "a name in the file is not allowed"));
        }
        Ok(state)
    }

    pub fn save(&self, root: &Path) -> Result<(), Problem> {
        let failed = "The list of plugins could not be saved";
        let bytes = serde_json::to_vec_pretty(self).map_err(|e| problem(failed, e))?;
        files::write_atomic(&root.join(FILE), &bytes).map_err(|e| problem(failed, e))
    }
}
