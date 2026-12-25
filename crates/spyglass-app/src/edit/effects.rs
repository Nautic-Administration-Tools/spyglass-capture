//! One effect with its settings and a preview. It works on the finished picture and makes a new
//! one, so the capture and its edits stay as they are.
use crate::{
    fields::{self, Keys},
    picture,
    services::{EffectTrouble, Services},
    theme::{
        self, color,
        controls::{self, dialog, muted},
        widgets::{Action, Look},
        RADIUS,
    },
    work::Work,
};
use eframe::egui::{self, vec2, Color32, Context, Rect, Sense, TextureHandle, Ui};
use spyglass_core::{
    document::Document,
    registry::{Descriptor, Origin, Problem, Values},
    Bitmap,
};
use spyglass_plugin_client::FailureKind;
use spyglass_ui_model::icons::Icon;
use std::sync::Arc;

const PREVIEW: (u32, u32) = (640, 400);
/// Wait this long after the last change to a setting.
const PAUSE: f64 = 0.3;

pub enum Answer {
    Open,
    Close,
    /// The new picture and the name of the effect.
    Keep(Arc<Bitmap>, String),
}

struct Result {
    outcome: std::result::Result<(Arc<Bitmap>, Bitmap), EffectTrouble>,
}

pub struct EffectPanel {
    effect: Descriptor,
    original: Arc<Bitmap>,
    values: Values,
    work: Work<Result>,
    /// The values changed at this time and the preview is still the old one.
    changed: Option<f64>,
    result: Option<Arc<Bitmap>>,
    preview: Option<TextureHandle>,
    trouble: Option<EffectTrouble>,
    more_time: bool,
    turning_off: Work<()>,
}

impl EffectPanel {
    /// `None` when the effect is no longer there.
    pub fn new(services: &Services, id: &str, original: Arc<Bitmap>) -> Option<Self> {
        let tools = services.tools();
        let effect = tools.registry.effect(id)?.descriptor().clone();
        let values = match &effect.origin {
            Origin::Plugin { id, .. } => services.plugins.settings(id).unwrap_or_default(),
            Origin::BuiltIn => Values::new(),
        };
        Some(Self {
            effect,
            original,
            values,
            work: Work::default(),
            changed: Some(f64::MIN),
            result: None,
            preview: None,
            trouble: None,
            more_time: false,
            turning_off: Work::default(),
        })
    }

    fn start(&mut self, ctx: &Context, services: &Arc<Services>, document: &Document) {
        self.changed = None;
        self.trouble = None;
        self.result = None;
        let (services, original) = (services.clone(), self.original.clone());
        let (id, values, document) = (
            self.effect.id.clone(),
            self.values.clone(),
            document.clone(),
        );
        let more_time = self.more_time;
        self.work.start(ctx, move |job| {
            let picture = spyglass_render::render_to_share(&original, &document);
            let tools = services.tools();
            let result = tools.run_effect(&id, &picture, &values, more_time, job);
            Ok(Result {
                outcome: result.map(|image| {
                    let small = picture::shrink(&image, PREVIEW.0, PREVIEW.1);
                    (Arc::new(image), small)
                }),
            })
        });
    }

    fn hear(&mut self, ctx: &Context, services: &Arc<Services>, document: &Document) {
        match self.work.take() {
            Some(Ok(Result {
                outcome: Ok((image, small)),
            })) => {
                self.preview = Some(picture::texture(ctx, "effect preview", &small));
                self.result = Some(image);
            }
            Some(Ok(Result {
                outcome: Err(trouble),
            })) => self.trouble = Some(trouble),
            Some(Err(problem)) => {
                self.trouble = Some(EffectTrouble {
                    problem,
                    kind: None,
                });
            }
            None => {}
        }
        if let Some(since) = self.changed {
            let left = since + PAUSE - ctx.input(|i| i.time);
            if left <= 0.0 && !ctx.input(|i| i.pointer.any_down()) {
                self.start(ctx, services, document);
            } else {
                ctx.request_repaint_after_secs(left.max(0.05) as f32);
            }
        }
    }

    pub fn show(&mut self, ctx: &Context, services: &Arc<Services>, document: &Document) -> Answer {
        self.hear(ctx, services, document);
        if let Some(Ok(())) = self.turning_off.take() {
            return Answer::Close;
        }
        let heading = self.effect.label.clone();
        let (answer, closed) = dialog(ctx, "effect", &heading, |ui| {
            self.picture(ui);
            ui.add_space(6.0);
            let specs = self.effect.settings.clone();
            let edited = fields::show(ui, &specs, &mut self.values, &mut Keys::default());
            if !edited.is_empty() {
                self.changed = Some(ui.input(|i| i.time));
            }
            self.troubles(ui, services, document);
            muted(
                ui,
                "This makes a new capture in your history and opens it. What you drew becomes part of it. The capture you have now stays as it is.",
            );
            ui.add_space(8.0);
            let mut answer = Answer::Open;
            ui.horizontal_wrapped(|ui| {
                let ready = self.result.is_some() && self.changed.is_none();
                let keep = Action::new(Icon::Check, "Make a new capture").look(Look::Main);
                let keep = ui.add_enabled_ui(ready, |ui| keep.show(ui)).inner;
                controls::start_here(&keep);
                if keep.clicked() {
                    if let Some(image) = &self.result {
                        answer = Answer::Keep(image.clone(), self.effect.label.clone());
                    }
                }
                if Action::new(Icon::Close, "Cancel").show(ui).clicked() {
                    answer = Answer::Close;
                }
            });
            answer
        });
        if closed && matches!(answer, Answer::Open) {
            return Answer::Close;
        }
        answer
    }

    fn picture(&self, ui: &mut Ui) {
        let p = theme::current(ui.ctx());
        let size = vec2(
            ui.available_width(),
            (ui.ctx().content_rect().height() * 0.25).min(170.0),
        );
        let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
        let name = format!("Preview of {}", self.effect.label);
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, name.as_str()));
        ui.painter().rect_filled(rect, RADIUS, color(p.base));
        if let Some(preview) = &self.preview {
            let size = preview.resolution_vec2();
            let space = rect.shrink(6.0);
            let scale = (space.width() / size.x)
                .min(space.height() / size.y)
                .min(1.0);
            let at = Rect::from_center_size(rect.center(), size * scale);
            let all = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
            ui.painter().image(preview.id(), at, all, Color32::WHITE);
        }
        if self.work.is_running() {
            // A quick effect would only flash.
            if self.work.seconds() < 1.0 {
                ui.ctx().request_repaint_after_secs(0.2);
                return;
            }
            controls::progress(ui, "Working on the picture", self.work.percent());
            if Action::new(Icon::Close, "Stop").show(ui).clicked() {
                self.work.cancel();
            }
        }
    }

    fn troubles(&mut self, ui: &mut Ui, services: &Arc<Services>, document: &Document) {
        let Some(trouble) = &self.trouble else { return };
        let kind = trouble.kind;
        controls::trouble(ui, &trouble.problem.message);
        let plugin = match &self.effect.origin {
            Origin::Plugin { id, .. } => Some(id.clone()),
            Origin::BuiltIn => None,
        };
        let ctx = ui.ctx().clone();
        ui.horizontal_wrapped(|ui| match (kind, plugin) {
            (Some(FailureKind::TookTooLong), _) => {
                let more = Action::new(Icon::TryAgain, "Try again with more time");
                if more.show(ui).clicked() {
                    self.more_time = true;
                    self.start(&ctx, services, document);
                }
            }
            (Some(FailureKind::Paused), Some(plugin)) => {
                if Action::new(Icon::TryAgain, "Keep trying")
                    .show(ui)
                    .clicked()
                {
                    services.tools().keep_trying(&plugin);
                    self.start(&ctx, services, document);
                }
                if Action::new(Icon::Quit, "Turn off").show(ui).clicked() {
                    let services = services.clone();
                    self.turning_off.start(&ctx, move |_| {
                        services.plugins.set_enabled(&plugin, false)?;
                        services.reload_tools();
                        Ok::<_, Problem>(())
                    });
                }
            }
            _ => {
                if Action::new(Icon::TryAgain, "Try again").show(ui).clicked() {
                    self.start(&ctx, services, document);
                }
            }
        });
    }
}
