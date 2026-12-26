//! The controls of "Text and AI".
mod backlog;
mod online;
mod voices;

use crate::{
    ai::text::area,
    page::Wish,
    services::Services,
    theme::{
        controls::{announce, choices, dropdown, field, muted, switch, trouble},
        widgets::{Action, Look},
    },
    work::Work,
};
use eframe::egui::{Context, Ui};
use spyglass_core::{
    ai::{
        settings::{NewPictures, LANGUAGES},
        AiSettings, Format, OnlineService, SpeechModel, Speed, TextLevel,
    },
    registry::Problem,
    settings::Settings,
};
use spyglass_ui_model::{icons::Icon, studio::View};
use std::{path::PathBuf, sync::Arc};

/// What a job of this page ends with.
enum Done {
    Said(&'static str),
    /// So many older files are now waiting.
    Older(usize),
    /// The menu of the Explorer could not be changed, for this reason.
    MenuFailed(String),
    /// The answer of `spyglass-ai online status`.
    Status(Option<SignIn>, bool),
    Copy(String),
}

#[derive(Clone, Default, serde::Deserialize)]
#[serde(default)]
struct SignIn {
    installed: bool,
    signed_in: bool,
    detail: String,
}

/// What a folder was chosen for.
#[derive(Clone, Copy)]
enum For {
    Transcripts,
    Watched,
    Assistants,
}

/// Where an answer is shown: beside what was asked.
#[derive(Clone, Copy, PartialEq, Eq)]
enum At {
    Older,
    Menu,
    Online,
    Assistants,
}

#[derive(Default)]
pub struct AiRows {
    pub wishes: Vec<Wish>,
    choosing: Work<(PathBuf, u8)>,
    acting: Work<Done>,
    acting_at: Option<At>,
    /// What the last action had to say, and whether it went wrong.
    said: Option<(String, bool)>,
    /// `None` until it was asked.
    sign_in: Option<Option<SignIn>>,
    has_key: bool,
    asked: bool,
    new_key: String,
    categories: Option<String>,
    voices: voices::VoiceList,
    /// The service that waits for the user to agree.
    pub(super) asking: Option<OnlineService>,
}

pub fn help(id: &str) -> &'static str {
    match id {
        "ai.speech_model" => "Downloaded the first time you use it.",
        "ai.tell_speakers" => "Needs a download of 33 MB, once.",
        "ai.remember_voices" => {
            "Give a speaker a name in a transcript, and Spyglass knows the voice next time. A voice print can identify somebody, so it never leaves this computer. Tell the others about it."
        }
        "ai.name_recordings" => "Only recordings with a transcript. You can undo a name.",
        "ai.transcript_folder" => "They are always kept in Spyglass.",
        "ai.text_level" => "Careful gives better headings and tables, and is much slower.",
        "ai.format" => "For files that Spyglass writes beside a file and for Save as.",
        "ai.describe_in" => "For new descriptions and tags.",
        "ai.categories" => "One on each line.",
        "ai.speed_asked" => "Faster work makes other programs slower.",
        "ai.speed_automatic" => {
            "CPU priority of work that starts by itself. Quiet uses only idle time."
        }
        "ai.keep_loaded_minutes" => "Minutes. 0 frees the memory at once. A model holds gigabytes.",
        "ai.use_graphics_card" => "Turn it off when reading or describing fails.",
        "ai.watched" => "A folder is watched only when you add it here.",
        "ai.online.model" => "Leave it empty for the one that Spyglass recommends.",
        "ai.online.first" => "For what you ask for by hand, instead of this computer.",
        "ai.online.automatic" => "Without this, nothing is sent by itself.",
        "ai.agents.on" => "Through MCP, which Claude, Codex and others speak.",
        "ai.agents.folders" => "Besides your captures and the watched folders.",
        _ => "",
    }
}

fn folder_list(ui: &mut Ui, folders: &mut Vec<PathBuf>) -> Option<PathBuf> {
    let mut gone = None;
    let mut chosen = None;
    for (i, folder) in folders.iter().enumerate() {
        ui.horizontal_wrapped(|ui| {
            muted(ui, &folder.display().to_string());
            let name = format!("Remove the folder {}", folder.display());
            let remove = Action::new(Icon::Close, "Remove").name(&name);
            if remove.look(Look::Quiet).show(ui).clicked() {
                gone = Some(i);
            }
            let name = format!("Folder rules of {}", folder.display());
            let rules = Action::new(Icon::Folder, "Rules").name(&name);
            if rules.look(Look::Quiet).show(ui).clicked() {
                chosen = Some(folder.clone());
            }
        });
    }
    if let Some(i) = gone {
        folders.remove(i);
    }
    chosen
}

impl AiRows {
    fn choose(&mut self, ctx: &Context, services: &Arc<Services>, what: For) {
        if self.choosing.is_running() {
            return;
        }
        let services = services.clone();
        self.choosing.start(ctx, move |_| {
            let title = match what {
                For::Transcripts => "Where should transcripts be saved too?",
                For::Watched => "Which folder should be converted by its rules?",
                For::Assistants => "Which folder may assistants read?",
            };
            let chosen = services.desktop.choose_folder(title, None);
            chosen
                .map(|folder| (folder, what as u8))
                .ok_or_else(|| Problem::new("", "nothing chosen"))
        });
    }

    fn act(
        &mut self,
        ctx: &Context,
        services: &Arc<Services>,
        at: At,
        work: impl FnOnce(&Services) -> Result<Done, Problem> + Send + 'static,
    ) {
        if self.acting.is_running() {
            return;
        }
        self.said = None;
        self.acting_at = Some(at);
        let services = services.clone();
        self.acting.start(ctx, move |_| work(&services));
    }

    fn status(&mut self, ctx: &Context, services: &Arc<Services>) {
        // Asked again when something else runs now.
        self.asked = !self.acting.is_running();
        self.act(ctx, services, At::Online, |services| {
            Ok(online::status_of(services))
        });
    }

    /// Takes in what jobs and the folder dialog ended with.
    pub fn hear(&mut self, services: &Arc<Services>, s: &mut Settings) {
        if let Some(Ok((folder, what))) = self.choosing.take() {
            match what {
                w if w == For::Transcripts as u8 => s.ai.transcript_folder = Some(folder),
                w if w == For::Watched as u8 => {
                    // The rules window switches it on, after asking about the files that are there.
                    self.wishes.push(Wish::Open(View::Rules(Some(folder))));
                }
                _ => {
                    if !s.ai.agents.folders.contains(&folder) {
                        s.ai.agents.folders.push(folder);
                    }
                }
            }
        }
        match self.acting.take() {
            Some(Ok(Done::Said(text))) => {
                self.said = (!text.is_empty()).then(|| (text.into(), false));
            }
            Some(Ok(Done::Older(count))) => {
                let text = match count {
                    0 => "Every file in your capture folder was read already.".into(),
                    1 => "1 file is waiting. It is read in the background.".into(),
                    n => format!("{n} files are waiting. They are read in the background."),
                };
                self.said = Some((text, false));
            }
            Some(Ok(Done::MenuFailed(why))) => {
                // The switch shows how it is.
                s.ai.explorer_menu = services.ai.explorer_menu_is_on();
                self.said = Some((why, true));
            }
            Some(Ok(Done::Status(sign_in, has_key))) => {
                self.sign_in = Some(sign_in);
                self.has_key = has_key;
            }
            Some(Ok(Done::Copy(text))) => {
                let done = services.clipboard.set_text(&text);
                self.said = Some(match done {
                    Ok(()) => (
                        "Copied. Paste it in the settings of your assistant.".into(),
                        false,
                    ),
                    Err(_) => ("The clipboard is in use. Try again.".into(), true),
                });
            }
            Some(Err(problem)) => self.said = Some((problem.message, true)),
            None => {}
        }
    }

    /// Offered once something happens by itself.
    fn older(&mut self, ui: &mut Ui, services: &Arc<Services>, ai: &AiSettings) {
        let nothing = ai.new_pictures == NewPictures::Nothing;
        if nothing && !ai.transcribe_video && !ai.transcribe_audio {
            return;
        }
        let read = Action::new(Icon::CaptureText, "Read the captures I already have");
        if read.show(ui).clicked() && !self.acting.is_running() {
            self.said = None;
            self.acting_at = Some(At::Older);
            let services = services.clone();
            self.acting.start(ui.ctx(), move |_| {
                // The choice that was just made is what counts.
                backlog::read_older(&services).map(Done::Older)
            });
        }
        self.said(ui, At::Older);
    }

    fn said(&self, ui: &mut Ui, at: At) {
        match self.said.as_ref().filter(|_| self.acting_at == Some(at)) {
            Some((text, true)) => trouble(ui, text),
            Some((text, false)) => announce(&muted(ui, text)),
            None => {}
        }
    }

    pub fn control(
        &mut self,
        ui: &mut Ui,
        services: &Arc<Services>,
        id: &str,
        name: &str,
        s: &mut Settings,
    ) {
        let ctx = ui.ctx().clone();
        let width = ui.available_width().min(320.0);
        match id {
            "ai.speech_model" => {
                let options = SpeechModel::ALL.map(|m| (m, m.label().to_owned()));
                dropdown(ui, name, width, &mut s.ai.speech_model, &options);
            }
            "ai.language" => {
                if s.ai.speech_model.takes_language() {
                    let options = LANGUAGES.map(|(c, l)| (c.to_owned(), l.to_owned()));
                    dropdown(ui, name, width.min(240.0), &mut s.ai.language, &options);
                } else {
                    muted(
                        ui,
                        "Parakeet finds the language itself. Whisper lets you choose.",
                    );
                }
            }
            "ai.transcribe_audio" => drop(switch(ui, &mut s.ai.transcribe_audio, name)),
            "ai.transcribe_video" => drop(switch(ui, &mut s.ai.transcribe_video, name)),
            "ai.tell_speakers" => drop(switch(ui, &mut s.ai.tell_speakers, name)),
            "ai.remember_voices" => {
                ui.add_enabled_ui(s.ai.tell_speakers, |ui| {
                    switch(ui, &mut s.ai.remember_voices, name);
                });
                self.voices.show(ui, services);
            }
            "ai.name_recordings" => drop(switch(ui, &mut s.ai.name_recordings, name)),
            "ai.transcript_folder" => {
                if let Some(folder) = &s.ai.transcript_folder {
                    muted(ui, &folder.display().to_string());
                }
                ui.horizontal_wrapped(|ui| {
                    let choose = Action::new(Icon::Folder, "Choose folder")
                        .name("Choose a folder for transcripts");
                    if choose.show(ui).clicked() {
                        self.choose(&ctx, services, For::Transcripts);
                    }
                    if s.ai.transcript_folder.is_some() {
                        let none = Action::new(Icon::Close, "Only in Spyglass");
                        if none.show(ui).clicked() {
                            s.ai.transcript_folder = None;
                        }
                    }
                });
            }
            "ai.text_level" => {
                let options = [(TextLevel::Quick, "Quick"), (TextLevel::Careful, "Careful")];
                choices(ui, name, &mut s.ai.text_level, &options);
            }
            "ai.format" => {
                let options = Format::ALL.map(|f| (f, f.label()));
                choices(ui, name, &mut s.ai.format, &options);
            }
            "ai.new_pictures" => {
                let options = [
                    (NewPictures::Nothing, "Nothing"),
                    (NewPictures::Text, "Get the text"),
                    (NewPictures::Everything, "Text, description and tags"),
                ];
                choices(ui, name, &mut s.ai.new_pictures, &options);
                self.older(ui, services, &s.ai);
            }
            "ai.describe_in" => {
                let mut options = LANGUAGES.map(|(c, l)| (c.to_owned(), l.to_owned()));
                options[0].1 = "Same as the picture".into();
                dropdown(ui, name, width.min(240.0), &mut s.ai.describe_in, &options);
            }
            "ai.categories" => self.categories(ui, name, &mut s.ai),
            "ai.speed_asked" => speed(ui, name, &mut s.ai.speed_asked),
            "ai.speed_automatic" => speed(ui, name, &mut s.ai.speed_automatic),
            "ai.keep_loaded_minutes" => {
                let mut minutes = f64::from(s.ai.keep_loaded_minutes);
                if crate::fields::slider(ui, name, &mut minutes, 0.0, 30.0, 1.0) {
                    s.ai.keep_loaded_minutes = minutes.round() as u8;
                }
            }
            "ai.pause_on_battery" => drop(switch(ui, &mut s.ai.pause_on_battery, name)),
            "ai.pause_while_recording" => {
                switch(ui, &mut s.ai.pause_while_recording, name);
            }
            "ai.use_graphics_card" => drop(switch(ui, &mut s.ai.use_graphics_card, name)),
            "ai.explorer_menu" => self.explorer(ui, services, name, s),
            "ai.watched" => {
                if let Some(folder) = folder_list(ui, &mut s.ai.watched) {
                    self.wishes.push(Wish::Open(View::Rules(Some(folder))));
                }
                ui.horizontal_wrapped(|ui| {
                    if Action::new(Icon::Add, "Add a folder").show(ui).clicked() {
                        self.choose(&ctx, services, For::Watched);
                    }
                    if Action::new(Icon::Folder, "Folder rules").show(ui).clicked() {
                        self.wishes.push(Wish::Open(View::Rules(None)));
                    }
                });
            }
            "ai.online.service" => self.online(ui, services, name, s),
            "ai.online.model" => {
                ui.add_enabled_ui(s.ai.online.service.is_some(), |ui| {
                    field(ui, name, &mut s.ai.online.model, "Recommended", width);
                });
            }
            "ai.online.first" => {
                ui.add_enabled_ui(s.ai.online.service.is_some(), |ui| {
                    switch(ui, &mut s.ai.online.first, name);
                });
            }
            "ai.online.automatic" => {
                ui.add_enabled_ui(s.ai.online.service.is_some(), |ui| {
                    switch(ui, &mut s.ai.online.automatic, name);
                });
            }
            "ai.agents.on" => {
                switch(ui, &mut s.ai.agents.on, name);
                muted(
                    ui,
                    "What an assistant reads can go to the online service it uses. This is no wall \
                     against a program that already runs with your rights.",
                );
            }
            "ai.agents.look" | "ai.agents.work" | "ai.agents.capture" | "ai.agents.change" => {
                let rights = &mut s.ai.agents;
                let on = rights.on;
                let right = match id {
                    "ai.agents.look" => &mut rights.look,
                    "ai.agents.work" => &mut rights.work,
                    "ai.agents.capture" => &mut rights.capture,
                    _ => &mut rights.change,
                };
                ui.add_enabled_ui(on, |ui| switch(ui, right, name));
            }
            "ai.agents.folders" => {
                let folders = &mut s.ai.agents.folders;
                let mut gone = None;
                for (i, folder) in folders.iter().enumerate() {
                    ui.horizontal_wrapped(|ui| {
                        muted(ui, &folder.display().to_string());
                        let name = format!("Remove the folder {}", folder.display());
                        let remove = Action::new(Icon::Close, "Remove").name(&name);
                        if remove.look(Look::Quiet).show(ui).clicked() {
                            gone = Some(i);
                        }
                    });
                }
                if let Some(i) = gone {
                    folders.remove(i);
                }
                let add =
                    Action::new(Icon::Add, "Add a folder").name("Add a folder for assistants");
                if add.show(ui).clicked() {
                    self.choose(&ctx, services, For::Assistants);
                }
            }
            _ => drop(muted(ui, "Change this one in the settings file.")),
        }
    }

    fn categories(&mut self, ui: &mut Ui, name: &str, ai: &mut AiSettings) {
        let text = self
            .categories
            .get_or_insert_with(|| ai.categories.join("\n"));
        let response = area(ui, name, text, 4);
        if response.changed() {
            ai.categories = text
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .map(String::from)
                .collect();
        }
        // An empty list comes back as the usual one, which is then shown.
        if !response.has_focus() {
            self.categories = None;
        }
    }

    fn explorer(&mut self, ui: &mut Ui, services: &Arc<Services>, name: &str, s: &mut Settings) {
        let mut on = s.ai.explorer_menu;
        let free = !self.acting.is_running();
        let switch = ui.add_enabled_ui(free, |ui| switch(ui, &mut on, name));
        if switch.inner.changed() {
            let ctx = ui.ctx().clone();
            s.ai.explorer_menu = on;
            self.act(&ctx, services, At::Menu, move |services| {
                Ok(match services.ai.set_explorer_menu(on) {
                    Ok(()) => Done::Said(""),
                    Err(e) => Done::MenuFailed(format!("The menu was not changed: {e}.")),
                })
            });
        }
        muted(ui, spyglass_platform::explorer_menu::WHERE);
        self.said(ui, At::Menu);
    }
}

fn speed(ui: &mut Ui, name: &str, value: &mut Speed) {
    let options = [
        (Speed::Quiet, "Quiet"),
        (Speed::Balanced, "Balanced"),
        (Speed::Full, "Full speed"),
    ];
    choices(ui, name, value, &options);
    let explained = match value {
        Speed::Quiet => "Only what nothing else needs.",
        Speed::Balanced => "Half of the processor.",
        Speed::Full => "Almost all of the processor.",
    };
    muted(ui, explained);
}
