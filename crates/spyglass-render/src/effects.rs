//! Built-in image effects. They use the same registry as plugins.
mod canvas;
mod color;
mod watermark;

use crate::codec::{MAX_PIXELS, MAX_SIDE};
use spyglass_core::{
    document::Color,
    job::JobContext,
    registry::{
        Descriptor, ImageEffect, Origin, Problem, Registry, SettingKind, SettingSpec, Value, Values,
    },
    Bitmap,
};
use std::sync::Arc;

type Run = fn(&Bitmap, &Settings, &JobContext) -> Result<Bitmap, Problem>;

struct Effect {
    descriptor: Descriptor,
    run: Run,
}

impl ImageEffect for Effect {
    fn descriptor(&self) -> &Descriptor {
        &self.descriptor
    }
    fn apply(&self, input: &Bitmap, values: &Values, job: &JobContext) -> Result<Bitmap, Problem> {
        check(job)?;
        if input.width() == 0 || input.height() == 0 {
            return Ok(input.clone());
        }
        let out = (self.run)(
            input,
            &Settings {
                specs: &self.descriptor.settings,
                values,
            },
            job,
        )?;
        check(job)?;
        job.progress(100);
        Ok(out)
    }
}

/// Reads settings with their defaults and limits, so a damaged preset still works.
struct Settings<'a> {
    specs: &'a [SettingSpec],
    values: &'a Values,
}

impl Settings<'_> {
    fn kind(&self, id: &str) -> Option<&SettingKind> {
        self.specs.iter().find(|s| s.id == id).map(|s| &s.kind)
    }
    fn number(&self, id: &str) -> f32 {
        let Some(SettingKind::Slider { min, max, default }) = self.kind(id) else {
            return 0.0;
        };
        match self.values.get(id) {
            Some(Value::Number(v)) if v.is_finite() => v.clamp(*min, *max) as f32,
            _ => *default as f32,
        }
    }
    fn color(&self, id: &str) -> Color {
        match (self.values.get(id), self.kind(id)) {
            (Some(Value::Color(c)), _) => *c,
            (_, Some(SettingKind::Color { default })) => *default,
            _ => [0, 0, 0, 255],
        }
    }
    fn text(&self, id: &str) -> &str {
        match (self.values.get(id), self.kind(id)) {
            (Some(Value::Text(t)), Some(SettingKind::Text { .. })) => t,
            (Some(Value::Text(t)), Some(SettingKind::Choice { options, .. }))
                if options.contains(t) =>
            {
                t
            }
            (_, Some(SettingKind::Text { default } | SettingKind::Choice { default, .. })) => {
                default
            }
            _ => "",
        }
    }
}

fn check(job: &JobContext) -> Result<(), Problem> {
    if job.cancelled() {
        return Err(Problem::new(
            "The effect was stopped",
            "cancelled or out of time",
        ));
    }
    Ok(())
}

/// Refuses a result that would not fit in memory.
fn check_size(width: u64, height: u64) -> Result<(u32, u32), Problem> {
    if width.max(height) > MAX_SIDE as u64 || width * height > MAX_PIXELS {
        let detail = format!("{width}x{height}");
        return Err(Problem::new(
            "The result would be too large. Choose a smaller size.",
            detail,
        ));
    }
    Ok((width as u32, height as u32))
}

fn slider(id: &str, label: &str, min: f64, max: f64, default: f64) -> SettingSpec {
    setting(id, label, SettingKind::Slider { min, max, default })
}

fn setting(id: &str, label: &str, kind: SettingKind) -> SettingSpec {
    SettingSpec {
        id: id.into(),
        label: label.into(),
        kind,
    }
}

fn effect(id: &str, label: &str, settings: Vec<SettingSpec>, run: Run) -> Arc<dyn ImageEffect> {
    let (id, label) = (format!("builtin.{id}"), label.to_owned());
    Arc::new(Effect {
        descriptor: Descriptor {
            id,
            label,
            settings,
            origin: Origin::BuiltIn,
        },
        run,
    })
}

/// Adds border, shadow, rounded corners, resize, watermark text and greyscale.
pub fn register_builtin(registry: &mut Registry) -> Result<(), Problem> {
    let color = |id, label, default| setting(id, label, SettingKind::Color { default });
    let effects = [
        effect(
            "border",
            "Border",
            vec![
                slider("width", "Width", 1.0, 100.0, 2.0),
                color("color", "Colour", [120, 134, 156, 255]),
            ],
            canvas::border,
        ),
        effect(
            "shadow",
            "Shadow",
            vec![
                slider("size", "Size", 1.0, 100.0, 24.0),
                slider("strength", "Strength (%)", 0.0, 100.0, 40.0),
            ],
            canvas::shadow,
        ),
        effect(
            "rounded-corners",
            "Rounded corners",
            vec![slider("radius", "Radius", 0.0, 200.0, 12.0)],
            canvas::rounded_corners,
        ),
        effect(
            "resize",
            "Resize",
            vec![
                slider("percent", "Size (%)", 1.0, 400.0, 100.0),
                slider(
                    "longest-side",
                    "Longest side at most (0 = no limit)",
                    0.0,
                    16384.0,
                    1920.0,
                ),
            ],
            canvas::resize,
        ),
        effect(
            "watermark",
            "Watermark text",
            vec![
                setting(
                    "text",
                    "Text",
                    SettingKind::Text {
                        default: "Draft".into(),
                    },
                ),
                slider("size", "Text size", 8.0, 400.0, 28.0),
                slider("opacity", "Opacity (%)", 5.0, 100.0, 60.0),
                color("color", "Colour", [255; 4]),
                setting(
                    "position",
                    "Position",
                    SettingKind::Choice {
                        options: watermark::POSITIONS.map(String::from).to_vec(),
                        default: watermark::POSITIONS[0].into(),
                    },
                ),
            ],
            watermark::watermark,
        ),
        effect(
            "greyscale",
            "Greyscale",
            vec![slider("strength", "Strength (%)", 0.0, 100.0, 100.0)],
            color::greyscale,
        ),
    ];
    effects.into_iter().try_for_each(|e| registry.add_effect(e))
}
