//! One control for each setting.
use super::{
    ai::{self, AiRows},
    keys::{self, Pressed, PRINT_SCREEN},
};
use crate::{
    audio::picker::{summary, Picker},
    fields::{row, slider},
    services::Services,
    theme::{
        self,
        controls::{announce, chip, choices, dropdown, field, muted, switch, trouble},
        widgets::Action,
    },
    work::Work,
};
use eframe::egui::{self, Context, Id, Popup, Ui};
use spyglass_core::{
    audio::AudioSource,
    naming::{self, NameContext, TOKENS},
    registry::Problem,
    settings::{catalogue, CaptureMode, ImageFormat, SettingInfo, Settings, Theme},
    video::{VideoQuality, VideoSize, FRAME_RATES},
};
use spyglass_ui_model::{
    commands::key_text,
    icons::Icon,
    studio::{Question, Status},
};
use std::{path::PathBuf, sync::Arc};

/// Seconds between two requests to hold the keys. The resident waits 3 seconds for the next.
const HOLD: f64 = 0.4;

/// A key field that listens now, and what it said last.
struct Recording {
    mode: CaptureMode,
    listening: bool,
    answer: Option<String>,
    /// Another capture has this key.
    taken: Option<(String, CaptureMode)>,
}

#[derive(Default)]
pub struct Rows {
    recording: Option<Recording>,
    folder: Work<Option<PathBuf>>,
    holding: Work<Status>,
    /// When the resident was last asked to let go of its keys, in seconds of the window.
    held: Option<f64>,
    /// Print Screen, which only the resident hears.
    heard: Option<String>,
    /// The setting whose list of sources is open.
    sounds: Option<&'static str>,
    picker: Picker,
    /// That setting was drawn in this pass.
    drawn: bool,
    pub ai: AiRows,
}

fn help(id: &str) -> &'static str {
    match id {
        "start_with_system" => "Spyglass then waits in the tray without opening a window.",
        "video_sounds" => "Mixed into each video you record.",
        "video_ask_first" => "Shows sound, webcam and quality before the countdown.",
        "video.webcam.on" => "Your webcam in a corner of the video. Off unless you turn it on.",
        "video.size" => "Smaller areas are never made larger.",
        "video_countdown" => "Seconds. 0 starts at once.",
        "audio.sources" => "Used by “Record audio” and by the key that starts at once.",
        "show_panel" => "With Copy, Edit, Save as, Share and Pin. You can keep typing.",
        "video_on_graphics_card" => {
            "Faster, and keeps the processor free. Turn it off when videos look wrong or fail."
        }
        "image_format" => "PNG keeps every detail. JPEG makes smaller files.",
        "default_destination" => "Offered first. Nothing is sent until you choose Share.",
        "advanced.jpeg_quality" => "Higher looks better and takes more space.",
        "advanced.file_name" => "Spyglass fills in the parts with a % sign.",
        "advanced.subfolder" => "Leave it empty to keep all captures in one folder.",
        _ => "",
    }
}

fn label_of(mode: CaptureMode) -> &'static str {
    let item = catalogue()
        .iter()
        .find(|item| keys::mode(item.id) == Some(mode));
    item.map_or("another capture", |item| item.label)
}

impl Rows {
    pub fn open_sounds(&mut self, id: &'static str) {
        self.sounds = Some(id);
    }

    pub fn close_sounds(&mut self) {
        self.sounds = None;
        self.picker.stop();
    }

    pub fn begin_pass(&mut self, ctx: &Context) {
        self.drawn = false;
        if ctx.input(|i| i.viewport().minimized) == Some(true) {
            self.close_sounds();
        }
    }

    /// A list that is no longer shown listens to nothing.
    pub fn end_pass(&mut self) {
        if !self.drawn {
            self.close_sounds();
        }
    }

    /// While a field listens, the resident lets go of its keys. It takes them back by itself when
    /// this stops, also when the program ends. Call it once per frame.
    pub fn hold_keys(&mut self, ctx: &Context, services: &Arc<Services>) {
        // In another program the user needs the keys, and a press there is not meant for this field.
        if ctx.input(|i| i.viewport().focused) == Some(false) {
            self.recording.take_if(|r| r.listening);
        }
        let listening = self.recording.as_ref().is_some_and(|r| r.listening);
        if let Some(Ok(status)) = self.holding.take() {
            self.heard = status.recorded.filter(|_| listening);
        }
        if !listening {
            self.heard = None;
        }
        if self.holding.is_running() || (!listening && self.held.is_none()) {
            return;
        }
        let now = ctx.input(|i| i.time);
        let question = match (listening, self.held) {
            (false, _) => {
                self.held = None;
                Question::ResumeKeys
            }
            (true, Some(last)) if now - last < HOLD => {
                return ctx.request_repaint_after_secs((HOLD - (now - last)) as f32);
            }
            (true, _) => {
                self.held = Some(now);
                Question::PauseKeys
            }
        };
        let services = services.clone();
        // Without a resident there are no keys to hold.
        self.holding.start(ctx, move |_| {
            (services.resident)(&question).map_err(|e| Problem::new("", format!("{e:#}")))
        });
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        services: &Arc<Services>,
        item: &'static SettingInfo,
        s: &mut Settings,
        status: Option<&Status>,
    ) {
        let help = match item.id.starts_with("ai.") {
            true => ai::help(item.id),
            false => help(item.id),
        };
        row(ui, item.label, help, |ui| {
            if let Some(mode) = keys::mode(item.id) {
                return self.key(ui, item.label, mode, s, status);
            }
            let name = item.label;
            let width = ui.available_width().min(320.0);
            if item.id.starts_with("ai.") {
                return self.ai.control(ui, services, item.id, name, s);
            }
            match item.id {
                "start_with_system" => {
                    switch(ui, &mut s.start_with_system, name);
                    let problem = status.and_then(|s| s.start_with_system_problem.as_deref());
                    if let Some(problem) = problem {
                        trouble(ui, problem);
                    }
                }
                "video_sounds" => {
                    let none = "No sound";
                    self.sources(ui, services, item, &mut s.video_sounds, none);
                }
                "audio.sources" => {
                    let none = "Not chosen yet. Spyglass asks at the first recording.";
                    self.sources(ui, services, item, &mut s.audio.sources, none);
                }
                "audio.separate_files" => drop(switch(ui, &mut s.audio.separate_files, name)),
                "copy_after_capture" => drop(switch(ui, &mut s.copy_after_capture, name)),
                "show_panel" => drop(switch(ui, &mut s.show_panel, name)),
                "include_cursor" => drop(switch(ui, &mut s.include_cursor, name)),
                "video_on_graphics_card" => {
                    switch(ui, &mut s.video_on_graphics_card, name);
                }
                "video_ask_first" => drop(switch(ui, &mut s.video_ask_first, name)),
                "video.webcam.on" => drop(switch(ui, &mut s.video.webcam.on, name)),
                "video.cursor" => drop(switch(ui, &mut s.video.cursor, name)),
                "video.quality" => {
                    let options = [
                        (VideoQuality::Small, "Small file"),
                        (VideoQuality::Normal, "Normal"),
                        (VideoQuality::High, "High"),
                    ];
                    choices(ui, name, &mut s.video.quality, &options);
                }
                "video.frame_rate" => {
                    let options = FRAME_RATES.map(|rate| (rate, rate.to_string()));
                    let options = options.each_ref().map(|(r, l)| (*r, l.as_str()));
                    choices(ui, name, &mut s.video.frame_rate, &options);
                }
                "video.size" => {
                    let options = [
                        (VideoSize::Original, "Original"),
                        (VideoSize::P1080, "1080p"),
                        (VideoSize::P720, "720p"),
                    ];
                    choices(ui, name, &mut s.video.size, &options);
                }
                "video_countdown" => whole(ui, name, &mut s.video_countdown, 0, 10),
                "advanced.searchable_text" => {
                    switch(ui, &mut s.advanced.searchable_text, name);
                }
                "theme" => {
                    let options = [
                        (Theme::Light, "Light"),
                        (Theme::Dark, "Dark"),
                        (Theme::System, "Same as Windows"),
                    ];
                    choices(ui, name, &mut s.theme, &options);
                }
                "image_format" => {
                    let options = [
                        (ImageFormat::Png, "PNG"),
                        (ImageFormat::Jpeg, "JPEG"),
                        (ImageFormat::WebP, "WebP"),
                    ];
                    choices(ui, name, &mut s.image_format, &options);
                }
                "capture_folder" => self.folder(ui, services, s),
                "default_destination" => destination(ui, services, name, width, s),
                "advanced.jpeg_quality" => {
                    whole(ui, name, &mut s.advanced.jpeg_quality, 1, 100);
                }
                "advanced.delay_seconds" => {
                    whole(ui, name, &mut s.advanced.delay_seconds, 1, 60);
                }
                "advanced.panel_seconds" => {
                    whole(ui, name, &mut s.advanced.panel_seconds, 1, 60);
                }
                "advanced.file_name" => {
                    field(ui, name, &mut s.advanced.file_name, "", width);
                    let example = naming::file_stem(&s.advanced.file_name, &example(services));
                    let end = s.image_format.extension();
                    muted(ui, &format!("Example: {example}.{end}"));
                    parts(ui, &mut s.advanced.file_name);
                }
                "advanced.subfolder" => {
                    field(ui, name, &mut s.advanced.subfolder, "", width);
                    let folder = naming::subfolder(&s.advanced.subfolder, &example(services));
                    if !folder.as_os_str().is_empty() {
                        muted(ui, &format!("Example: {}", folder.display()));
                    }
                }
                // A setting that this version of the window does not know.
                _ => drop(muted(ui, "Change this one in the settings file.")),
            }
        });
    }

    /// A short summary, or the list in place.
    fn sources(
        &mut self,
        ui: &mut Ui,
        services: &Arc<Services>,
        item: &'static SettingInfo,
        chosen: &mut Vec<AudioSource>,
        none: &str,
    ) {
        if self.sounds == Some(item.id) {
            self.drawn = true;
            self.picker.show(ui, services, chosen);
            let name = format!("Done choosing: {}", item.label);
            let done = Action::new(Icon::Check, "Done").name(&name);
            if done.show(ui).clicked() {
                self.close_sounds();
                ui.ctx().request_repaint();
            }
            return;
        }
        match chosen.is_empty() {
            true => muted(ui, none),
            false => muted(ui, &summary(chosen)),
        };
        let name = format!("Change: {}", item.label);
        let change = Action::new(Icon::RecordAudio, "Change").name(&name);
        if change.show(ui).clicked() {
            // One list at a time, with one recorder.
            self.close_sounds();
            self.open_sounds(item.id);
            self.drawn = true;
            ui.ctx().request_repaint();
        }
    }

    fn folder(&mut self, ui: &mut Ui, services: &Arc<Services>, s: &mut Settings) {
        if let Some(Ok(Some(folder))) = self.folder.take() {
            s.capture_folder = Some(folder);
        }
        let now = services.paths.captures(s.capture_folder.as_deref());
        muted(ui, &now.display().to_string());
        ui.horizontal_wrapped(|ui| {
            let choose = Action::new(Icon::Folder, "Choose folder");
            if choose.show(ui).clicked() && !self.folder.is_running() {
                let services = services.clone();
                self.folder.start(ui.ctx(), move |_| {
                    let title = "Where should Spyglass save captures?";
                    Ok(services.desktop.choose_folder(title, Some(&now)))
                });
            }
            if s.capture_folder.is_some() {
                let standard = Action::new(Icon::TryAgain, "Use the standard folder");
                if standard.show(ui).clicked() {
                    s.capture_folder = None;
                }
            }
        });
    }

    fn key(
        &mut self,
        ui: &mut Ui,
        label: &str,
        mode: CaptureMode,
        s: &mut Settings,
        status: Option<&Status>,
    ) {
        let mine = self.recording.as_ref().is_some_and(|r| r.mode == mode);
        let listening = mine && self.recording.as_ref().is_some_and(|r| r.listening);
        let mut chosen = None;
        // An open list has the keyboard.
        if listening && !Popup::is_any_open(ui.ctx()) {
            match ui.input_mut(keys::read) {
                Some(Pressed::Keys(new)) => chosen = Some(new),
                Some(Pressed::Cancel) => self.recording = None,
                Some(Pressed::No(why)) => {
                    if let Some(recording) = &mut self.recording {
                        recording.answer = Some(why);
                    }
                }
                None => {}
            }
            if let Some(keys) = self.heard.take() {
                chosen = Some(keys);
            }
        }
        let now = s.keys.get(mode).map(str::to_owned);
        let shown = match &now {
            _ if listening => "Press the keys now".to_owned(),
            Some(keys) => key_text(keys),
            None => "No key".into(),
        };
        let row = ui.horizontal_wrapped(|ui| {
            // What may have the keyboard while this field listens.
            let mut own = Vec::new();
            key_cap(ui, &shown, listening);
            let (icon, text) = match listening {
                true => (Icon::Close, "Stop"),
                false => (Icon::Keyboard, "Change"),
            };
            let spoken = match listening {
                true => format!("{label}: press the new keys now, or Escape to stop"),
                false => format!("Change the key for {label}, now {shown}"),
            };
            let button = Action::new(icon, text).name(&spoken).show(ui);
            own.push(button.id);
            if button.clicked() {
                button.request_focus();
                self.recording = (!listening).then_some(Recording {
                    mode,
                    listening: true,
                    answer: None,
                    taken: None,
                });
            }
            if listening {
                // For when another program keeps Print Screen to itself.
                let name = format!("Print Screen keys for {label}");
                let list = Action::new(Icon::OpenHistory, "Choose from a list").name(&name);
                let list = list.show(ui);
                own.push(list.id);
                Popup::menu(&list).show(|ui| {
                    for keys in PRINT_SCREEN {
                        let on = now.as_deref() == Some(keys);
                        let text = key_text(keys);
                        if chip(ui, &text, &text, on).clicked() {
                            chosen = Some(keys.to_owned());
                            ui.close();
                        }
                    }
                });
            }
            if now.is_some() && !listening {
                let name = format!("Remove the key for {label}");
                let none = Action::new(Icon::Close, "Remove").name(&name);
                if none.show(ui).clicked() {
                    *keys::slot(&mut s.keys, mode) = None;
                    self.recording = None;
                }
            }
            own
        });
        // Otherwise it would swallow what somebody types in another field.
        let (own, area) = (row.inner, row.response.rect);
        let ctx = ui.ctx();
        let elsewhere = ctx.memory(|m| m.focused().is_some_and(|id| !own.contains(&id)))
            || ctx.input(|i| {
                let at = i.pointer.interact_pos();
                i.pointer.any_pressed() && at.is_some_and(|at| !area.contains(at))
            });
        if listening && chosen.is_none() && elsewhere && !Popup::is_any_open(ctx) {
            self.recording = None;
        }
        if let Some(new) = chosen {
            self.recording = None;
            match keys::taken_by(&s.keys, mode, &new) {
                None => *keys::slot(&mut s.keys, mode) = Some(new),
                Some(other) => {
                    self.recording = Some(Recording {
                        mode,
                        listening: false,
                        answer: None,
                        taken: Some((new, other)),
                    });
                }
            }
        }
        self.explain(ui, mode, s, status);
    }

    fn explain(
        &mut self,
        ui: &mut Ui,
        mode: CaptureMode,
        s: &mut Settings,
        status: Option<&Status>,
    ) {
        if let Some(recording) = self.recording.as_ref().filter(|r| r.mode == mode) {
            if let Some(why) = &recording.answer {
                trouble(ui, why);
            } else if recording.listening {
                announce(&muted(
                    ui,
                    "Press the new keys now. Escape keeps the old key.",
                ));
            }
            if let Some((new, other)) = recording.taken.clone() {
                let text = format!(
                    "{} is already the key for “{}”.",
                    key_text(&new),
                    label_of(other)
                );
                trouble(ui, &text);
                let mut done = false;
                ui.horizontal_wrapped(|ui| {
                    if Action::new(Icon::Check, "Use it here instead")
                        .show(ui)
                        .clicked()
                    {
                        *keys::slot(&mut s.keys, other) = None;
                        *keys::slot(&mut s.keys, mode) = Some(new);
                        done = true;
                    }
                    done |= Action::new(Icon::Close, "Keep it as it was")
                        .show(ui)
                        .clicked();
                });
                if done {
                    self.recording = None;
                }
                return;
            }
        }
        // Another program can hold the key. Only the resident knows.
        let key = s.keys.get(mode);
        let binding = status.and_then(|s| s.keys.iter().find(|b| Some(b.keys.as_str()) == key));
        if let Some(why) = binding.and_then(|b| b.problem.as_deref()) {
            let shown = key.map(key_text).unwrap_or_default();
            let why = why.replace(key.unwrap_or_default(), &shown);
            trouble(
                ui,
                &format!("{}. Choose another key.", why.trim_end_matches('.')),
            );
        } else {
            keys::warn(ui, key);
        }
    }
}

/// The key itself. Only text, so it does not look like one more button.
fn key_cap(ui: &mut Ui, text: &str, listening: bool) {
    let p = theme::current(ui.ctx());
    let line = match listening {
        true => egui::Stroke::new(1.5, theme::color(p.accent)),
        false => egui::Stroke::new(1.0, theme::color(p.border)),
    };
    egui::Frame::new()
        .fill(theme::color(p.window))
        .stroke(line)
        .corner_radius(3)
        .inner_margin(egui::Margin::symmetric(8, 5))
        .show(ui, |ui| {
            let text = egui::RichText::new(text).color(theme::color(p.text));
            ui.add(egui::Label::new(text).selectable(false));
        });
}

fn whole(ui: &mut Ui, name: &str, value: &mut u8, min: u8, max: u8) {
    let mut number = f64::from(*value);
    if slider(ui, name, &mut number, f64::from(min), f64::from(max), 1.0) {
        *value = number.round() as u8;
    }
}

fn destination(ui: &mut Ui, services: &Services, name: &str, width: f32, s: &mut Settings) {
    let tools = services.tools();
    let mut options = vec![(None, "Let me choose each time".to_owned())];
    options.extend(tools.registry.destinations().iter().map(|d| {
        let d = d.descriptor();
        (Some(d.id.clone()), d.label.clone())
    }));
    if let Some(id) = &s.default_destination {
        if tools.registry.destination(id).is_none() {
            let gone = "Not available now".to_owned();
            options.push((s.default_destination.clone(), gone));
        }
    }
    dropdown(
        ui,
        name,
        width.min(240.0),
        &mut s.default_destination,
        &options,
    );
    if options.len() <= 2 {
        muted(ui, "Add more destinations on the Plugins page.");
    }
}

fn example(services: &Services) -> NameContext {
    NameContext {
        time: services.local_time((services.now_ms)()),
        window_title: "Harbour planner".into(),
        app: "Planner".into(),
        width: 1280,
        height: 720,
        counter: 7,
    }
}

/// The parts that a file name can have, as buttons that add them.
fn parts(ui: &mut Ui, pattern: &mut String) {
    let open = Id::unique("file name parts");
    let button = Action::new(Icon::Add, "Add a part").show(ui);
    Popup::menu(&button).id(open).show(|ui| {
        for (token, meaning) in TOKENS {
            let text = format!("{meaning}  {token}");
            if chip(ui, &text, meaning, false).clicked() {
                if !pattern.is_empty() && !pattern.ends_with(' ') {
                    pattern.push(' ');
                }
                pattern.push_str(token);
                ui.close();
            }
        }
    });
}
