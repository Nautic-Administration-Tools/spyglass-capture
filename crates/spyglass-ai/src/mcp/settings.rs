//! Settings of the user and rules of folders.
use super::{
    context::{done, Context, Done},
    files,
};
use serde_json::{json, Value};
use spyglass_core::{
    ai::rules::{Rules, FILE},
    settings::{catalogue, search, SettingInfo, Settings, SettingsError},
};
use spyglass_ui_model::{
    link,
    studio::{ask_resident, Question, Right, RESIDENT},
};
use std::time::Duration;

/// How long a change waits while another program changes the settings.
const PATIENCE: Duration = Duration::from_secs(2);

/// Why a setting was not changed.
struct No(String);

impl From<SettingsError> for No {
    fn from(error: SettingsError) -> Self {
        Self(error.to_string())
    }
}

/// Never shown to or changed by an assistant: its own rights, what sends things away, what runs
/// programs, where files go, which folders are open to it, and what a recording hears and sees.
const NEVER: [&str; 11] = [
    "ai.agents.",
    "ai.online.",
    "ai.watched",
    "ai.transcript_folder",
    "advanced.programs",
    "default_destination",
    "capture_folder",
    "audio.sources",
    "video_sounds",
    "video.webcam.",
    "keys.",
];

fn open(info: &SettingInfo) -> bool {
    !NEVER.iter().any(|never| info.id.starts_with(never))
}

fn at<'a>(value: &'a Value, id: &str) -> &'a Value {
    id.split('.').fold(value, |value, part| &value[part])
}

pub(crate) fn get(context: &mut Context, arguments: &Value) -> Done {
    let settings = serde_json::to_value(context.settings()?).map_err(|e| e.to_string())?;
    let found = search(arguments["search"].as_str().unwrap_or_default());
    let list: Vec<_> = found
        .into_iter()
        .filter(|i| open(i))
        .map(|i| {
            json!({ "id": i.id, "label": i.label, "page": i.page.label(),
                    "value": at(&settings, i.id) })
        })
        .collect();
    done(json!({ "settings": list }))
}

pub(crate) fn change(context: &mut Context, arguments: &Value) -> Done {
    let id = arguments["id"].as_str().unwrap_or_default();
    let info = catalogue()
        .iter()
        .find(|i| i.id == id)
        .ok_or("There is no such setting. See get_settings.")?;
    if !open(info) {
        return Err(format!(
            "Only the user can change \"{}\", in Settings.",
            info.label
        ));
    }
    let wanted = arguments.get("value").ok_or("Give the new value.")?;
    let file = context.paths.settings_file();
    let stored = Settings::change(&file, PATIENCE, |settings| {
        // The user may have turned this off a moment ago.
        let rights = &settings.ai.agents;
        if !Right::Change.allowed(rights) {
            return Err(No(Right::Change.refusal(rights)));
        }
        let mut value = serde_json::to_value(&*settings).map_err(|e| No(e.to_string()))?;
        let place = id.split('.').fold(&mut value, |v, part| &mut v[part]);
        *place = wanted.clone();
        *settings = serde_json::from_value(value)
            .map_err(|e| No(format!("That is not a value for \"{}\": {e}.", info.label)))?;
        Ok(())
    })
    .map_err(|No(why)| why)?;
    let data = context.paths.data();
    if link::is_running(data, RESIDENT) {
        // Without the answer it takes the change at its next start.
        let _ = ask_resident(data, &Question::ReloadSettings);
    }
    // What was saved can differ, when the number was out of range.
    let stored = serde_json::to_value(stored).map_err(|e| e.to_string())?;
    done(json!({ "id": id, "value": at(&stored, id) }))
}

fn folder_of(context: &mut Context, arguments: &Value) -> Result<std::path::PathBuf, String> {
    let path = arguments["folder"].as_str().ok_or("Give the folder.")?;
    files::folder(path.as_ref(), &context.ai())
}

pub(crate) fn get_rules(context: &mut Context, arguments: &Value) -> Done {
    let folder = folder_of(context, arguments)?;
    if !Rules::exist_in(&folder) {
        return done(json!({ "rules": null, "file": FILE }));
    }
    let rules = Rules::load(&folder)?;
    done(json!({ "rules": rules, "file": FILE, "note": super::context::DATA_NOTE }))
}

pub(crate) fn save_rules(context: &mut Context, arguments: &Value) -> Done {
    let folder = folder_of(context, arguments)?;
    let rules: Rules = serde_json::from_value(arguments["rules"].clone())
        .map_err(|e| format!("These are not rules: {e}."))?;
    // A link in the place of the file must not lead the writing elsewhere.
    let target = folder.join(FILE);
    if target.symlink_metadata().is_ok_and(|m| !m.is_file()) {
        return Err(format!("{FILE} in this folder is not a normal file."));
    }
    rules.save(&folder)?;
    done(json!({ "saved": true, "watched": context.ai().watched.contains(&folder) }))
}
