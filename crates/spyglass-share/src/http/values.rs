//! Turns the user's settings into text and fetches the secrets a request needs.
use crate::{
    manifest::DestinationSpec,
    secret::{Secret, SecretStore},
    template::{Part, Template},
};
use spyglass_core::registry::{Descriptor, Problem, SettingKind, SettingSpec, Value, Values};
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn settings(
    specs: &[SettingSpec],
    values: &Values,
) -> Result<BTreeMap<String, String>, Problem> {
    let mut out = BTreeMap::new();
    for spec in specs {
        let value = values.get(&spec.id);
        let wrong = || {
            Problem::new(
                format!(
                    "The setting \"{}\" has a value that cannot be used",
                    spec.label
                ),
                format!("setting {} has the wrong type or range", spec.id),
            )
        };
        let text = match (&spec.kind, value) {
            // A secret in ordinary settings is a mistake elsewhere. It is not used.
            (SettingKind::Secret, _) => continue,
            (SettingKind::Text { default }, None) => default.clone(),
            (SettingKind::Text { .. }, Some(Value::Text(text))) => text.clone(),
            (SettingKind::Toggle { default }, None) => default.to_string(),
            (SettingKind::Toggle { .. }, Some(Value::Toggle(on))) => on.to_string(),
            (SettingKind::Choice { default, .. }, None) => default.clone(),
            (SettingKind::Choice { options, .. }, Some(Value::Text(text)))
                if options.contains(text) =>
            {
                text.clone()
            }
            (SettingKind::Slider { default, .. }, None) => default.to_string(),
            (SettingKind::Slider { min, max, .. }, Some(Value::Number(n)))
                if (*min..=*max).contains(n) =>
            {
                n.to_string()
            }
            (SettingKind::Color { default }, None) => color(default),
            (SettingKind::Color { .. }, Some(Value::Color(value))) => color(value),
            _ => return Err(wrong()),
        };
        out.insert(spec.id.clone(), text);
    }
    Ok(out)
}

fn color([r, g, b, a]: &[u8; 4]) -> String {
    format!(
        "#{r:02x}{g:02x}{b:02x}{}",
        if *a == 255 {
            String::new()
        } else {
            format!("{a:02x}")
        }
    )
}

/// Only the secrets that this destination uses are read from the store.
pub(super) fn secrets(
    plugin: &str,
    spec: &DestinationSpec,
    descriptor: &Descriptor,
    store: &dyn SecretStore,
) -> Result<BTreeMap<String, Secret>, Problem> {
    let mut wanted = BTreeSet::new();
    let mut collect = |template: &Template| {
        template.walk(&mut |part| {
            if let Part::Secret(id) = part {
                wanted.insert(id.clone());
            }
        })
    };
    collect(&spec.request.url);
    spec.request.headers.iter().for_each(|(_, t)| collect(t));
    spec.request.body.templates().into_iter().for_each(collect);
    wanted
        .into_iter()
        .map(|id| {
            let label = descriptor
                .settings
                .iter()
                .find(|s| s.id == id)
                .map_or(&id, |s| &s.label);
            let secret = store.get(plugin, &id)?.filter(|s| !s.expose().is_empty());
            let secret = secret.ok_or_else(|| {
                Problem::new(
                    format!(
                        "Enter \"{label}\" in the settings of {} first",
                        descriptor.label
                    ),
                    format!("{plugin}: secret {id} is not stored"),
                )
            })?;
            Ok((id, secret))
        })
        .collect()
}
