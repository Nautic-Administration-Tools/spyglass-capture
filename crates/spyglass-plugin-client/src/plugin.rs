//! Plugins as the registry sees them.
use crate::{
    protocol::{image_size, Run, Setting, MAX_TEXT},
    worker::Order,
    Failure, FailureKind, PluginHost,
};
use spyglass_core::{
    job::JobContext,
    registry::{
        Descriptor, ImageEffect, Origin, Problem, Registry, SettingKind, SettingSpec, Value, Values,
    },
    Bitmap,
};
use std::{
    io,
    sync::{
        atomic::{AtomicU32, Ordering},
        Arc,
    },
    time::Duration,
};

const FAILURES_BEFORE_PAUSE: u32 = 3;

/// Reads `plugin.wasm` at each use, so that an unused plugin costs no memory. This is also the
/// place to compare the file with the hash from its installation.
pub type WasmSource = Arc<dyn Fn() -> io::Result<Vec<u8>> + Send + Sync>;

/// One `[[effect]]` entry of the manifest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EffectInfo {
    pub id: String,
    pub label: String,
    /// The author states that the effect can handle separate parts of an image at the same time.
    pub parallel: bool,
}

/// The parts of an installed package that effects need.
#[derive(Clone)]
pub struct Plugin {
    pub id: String,
    pub name: String,
    pub publisher: String,
    pub settings: Vec<SettingSpec>,
    pub effects: Vec<EffectInfo>,
    pub wasm: WasmSource,
}

struct Common {
    host: PluginHost,
    plugin: Plugin,
    failures: AtomicU32,
}

/// A plugin that is ready for use. Creating it starts no worker.
#[derive(Clone)]
pub struct LoadedPlugin(Arc<Common>);

impl LoadedPlugin {
    pub(crate) fn new(host: PluginHost, plugin: Plugin) -> Self {
        Self(Arc::new(Common {
            host,
            plugin,
            failures: AtomicU32::new(0),
        }))
    }

    pub fn effects(&self) -> Vec<PluginEffect> {
        let plugin = &self.0.plugin;
        let effects = plugin.effects.iter();
        effects
            .map(|effect| PluginEffect {
                common: self.0.clone(),
                effect: effect.clone(),
                descriptor: Descriptor {
                    id: format!("{}/{}", plugin.id, effect.id),
                    label: effect.label.clone(),
                    settings: plugin.settings.clone(),
                    origin: Origin::Plugin {
                        id: plugin.id.clone(),
                        publisher: plugin.publisher.clone(),
                    },
                },
                time_limit: self.0.host.config().time_limit,
            })
            .collect()
    }

    pub fn register(&self, registry: &mut Registry) -> Result<(), Problem> {
        let mut effects = self.effects().into_iter();
        effects.try_for_each(|effect| registry.add_effect(Arc::new(effect)))
    }

    pub fn paused(&self) -> bool {
        self.0.failures.load(Ordering::Relaxed) >= FAILURES_BEFORE_PAUSE
    }

    /// The user chose "Keep trying".
    pub fn keep_trying(&self) {
        self.0.failures.store(0, Ordering::Relaxed);
    }
}

#[derive(Clone)]
pub struct PluginEffect {
    common: Arc<Common>,
    effect: EffectInfo,
    descriptor: Descriptor,
    time_limit: Duration,
}

impl PluginEffect {
    /// For "Try again with more time".
    pub fn with_time_limit(&self, limit: Duration) -> Self {
        Self {
            time_limit: limit,
            ..self.clone()
        }
    }

    /// Like `apply`, with the kind of failure, so that the app can offer the right button.
    pub fn run(
        &self,
        input: &Bitmap,
        values: &Values,
        job: &JobContext,
    ) -> Result<Bitmap, Failure> {
        let failures = &self.common.failures;
        if failures.load(Ordering::Relaxed) >= FAILURES_BEFORE_PAUSE {
            return Err(Failure::new(
                FailureKind::Paused,
                "paused after three failures",
            ));
        }
        let result = self.request(input, values, job);
        match &result {
            Ok(_) => failures.store(0, Ordering::Relaxed),
            Err(failure) if failure.blames_plugin() => {
                failures.fetch_add(1, Ordering::Relaxed);
            }
            Err(_) => {}
        }
        result
    }

    fn request(
        &self,
        input: &Bitmap,
        values: &Values,
        job: &JobContext,
    ) -> Result<Bitmap, Failure> {
        let (width, height) = (input.width(), input.height());
        if image_size(width, height).is_none() {
            let size = format!("{width} x {height} pixels");
            return Err(Failure::new(FailureKind::ImageTooLarge, size));
        }
        let Common { host, plugin, .. } = &*self.common;
        let run = Run {
            // The host fills in these three.
            id: 0,
            module: 0,
            memory_limit: 0,
            effect: self.effect.id.clone(),
            width,
            height,
            parallel: self.effect.parallel,
            time_limit: self.time_limit,
            settings: settings(&plugin.settings, values)?,
        };
        let output = host.request(Order::Run(run, input.pixels()), &plugin.wasm, job)?;
        Bitmap::from_rgba(width, height, output)
            .map_err(|_| Failure::new(FailureKind::Crashed, "the result has another size"))
    }
}

impl ImageEffect for PluginEffect {
    fn descriptor(&self) -> &Descriptor {
        &self.descriptor
    }
    fn apply(&self, input: &Bitmap, values: &Values, job: &JobContext) -> Result<Bitmap, Problem> {
        let result = self.run(input, values, job);
        result.map_err(|failure| failure.problem(&self.common.plugin.name))
    }
}

/// Declared settings only, always present and in range. Secrets stay out of the worker.
fn settings(specs: &[SettingSpec], values: &Values) -> Result<Vec<(String, Setting)>, Failure> {
    let mut out = Vec::with_capacity(specs.len());
    for spec in specs {
        let value = values.get(&spec.id);
        let setting = match (&spec.kind, value) {
            (SettingKind::Secret, _) => continue,
            (SettingKind::Text { .. }, Some(Value::Text(text))) => Setting::Text(text.clone()),
            (SettingKind::Text { default }, _) => Setting::Text(default.clone()),
            (SettingKind::Choice { options, .. }, Some(Value::Text(text)))
                if options.contains(text) =>
            {
                Setting::Text(text.clone())
            }
            (SettingKind::Choice { default, .. }, _) => Setting::Text(default.clone()),
            (SettingKind::Toggle { .. }, Some(Value::Toggle(on))) => {
                Setting::Number(*on as u8 as f64)
            }
            (SettingKind::Toggle { default }, _) => Setting::Number(*default as u8 as f64),
            (SettingKind::Slider { min, max, .. }, Some(Value::Number(number)))
                if number.is_finite() =>
            {
                Setting::Number(number.max(*min).min(*max))
            }
            (SettingKind::Slider { default, .. }, _) => Setting::Number(*default),
            (SettingKind::Color { .. }, Some(Value::Color(color))) => packed(*color),
            (SettingKind::Color { default }, _) => packed(*default),
        };
        if matches!(&setting, Setting::Text(text) if text.len() > MAX_TEXT) {
            let what = format!("setting {} is too long", spec.id);
            return Err(Failure::new(FailureKind::Unavailable, what));
        }
        out.push((spec.id.clone(), setting));
    }
    Ok(out)
}

fn packed(color: [u8; 4]) -> Setting {
    Setting::Number(u32::from_be_bytes(color) as f64)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(id: &str, kind: SettingKind) -> SettingSpec {
        SettingSpec {
            id: id.into(),
            label: id.into(),
            kind,
        }
    }

    #[test]
    fn settings_are_complete_in_range_and_without_secrets() {
        let slider = SettingKind::Slider {
            min: 0.0,
            max: 10.0,
            default: 4.0,
        };
        let specs = [
            spec("size", slider.clone()),
            spec("other", slider),
            spec("key", SettingKind::Secret),
            spec("on", SettingKind::Toggle { default: true }),
            spec(
                "mode",
                SettingKind::Choice {
                    options: vec!["a".into(), "b".into()],
                    default: "a".into(),
                },
            ),
            spec("color", SettingKind::Color { default: [0; 4] }),
        ];
        let values = Values::from([
            ("size".into(), Value::Number(99.0)),
            ("other".into(), Value::Text("wrong type".into())),
            ("key".into(), Value::Text("hunter2".into())),
            ("mode".into(), Value::Text("unknown".into())),
            ("color".into(), Value::Color([1, 2, 3, 255])),
            ("undeclared".into(), Value::Toggle(true)),
        ]);
        let expected = [
            ("size".to_owned(), Setting::Number(10.0)),
            ("other".to_owned(), Setting::Number(4.0)),
            ("on".to_owned(), Setting::Number(1.0)),
            ("mode".to_owned(), Setting::Text("a".into())),
            ("color".to_owned(), Setting::Number(0x010203ff as f64)),
        ];
        assert_eq!(settings(&specs, &values).unwrap(), expected);
    }
}
