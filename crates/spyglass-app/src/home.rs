//! The home window, for people who do not use the tray. It also shows what is wrong with the keys.
use crate::theme::{
    self, color,
    controls::{announce, card, escape_clears, heading, muted},
    icons, semibold,
    widgets::{callout, Action, Look},
};
use eframe::egui::{
    self, vec2, Align, CentralPanel, Layout, Panel, RichText, ScrollArea, Sense, TextEdit, Ui,
    UiBuilder, Vec2,
};
use spyglass_core::{audio::AudioNow, recording::length_text, release};
use spyglass_ui_model::{
    commands::{self, key_text, Command, CommandId, Group},
    hotkeys::{self, Binding, KeyFix},
    icons::Icon,
    palette::Palette,
    studio::{Status, WINDOWS},
};

/// All capture modes fit without scrolling.
pub const SIZE: Vec2 = vec2(460.0, 660.0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HomeAction {
    Run(CommandId),
    FixKeys(KeyFix),
    StartResident,
    /// The page about Spyglass, where a coffee can be bought.
    About,
}

/// What the window knows about the resident program.
#[derive(Clone, Debug, PartialEq)]
// There is one of these in a window, so its size does not matter.
#[allow(clippy::large_enum_variant)]
pub enum Resident {
    /// The first question is on its way.
    Unknown,
    Running(Status),
    /// It does not run or does not answer, so the capture keys do nothing.
    Absent,
    /// The user started it a moment ago.
    Starting,
    /// It was started and did not answer.
    Failed,
}

#[derive(Default)]
pub struct Home {
    query: String,
    /// Nothing was ever captured: show the key and let the user try it. Holds the folder for the
    /// captures.
    pub first: Option<String>,
    /// The settings file cannot be used.
    pub settings_problem: Option<String>,
}

impl Home {
    /// Opens with a search, for example from another window.
    pub fn searching(query: &str) -> Self {
        Self {
            query: query.into(),
            ..Self::default()
        }
    }

    /// The first start on this computer.
    pub fn first(folder: &str) -> Self {
        Self {
            first: Some(folder.into()),
            ..Self::default()
        }
    }

    pub fn show(&mut self, ui: &mut Ui, resident: &Resident) -> Option<HomeAction> {
        let p = theme::current(ui.ctx());
        let mut action = None;
        let mut footer = None;
        if let Resident::Running(status) = resident {
            let margin = egui::Margin::symmetric(16, 8);
            let bar = egui::Frame::new().fill(color(p.base)).inner_margin(margin);
            Panel::bottom("footer").frame(bar).show(ui, |ui| {
                let size = vec2(ui.available_width(), 28.0);
                let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                footer = Some((ui.new_child(UiBuilder::new().max_rect(rect)), status));
            });
        }
        let page = egui::Frame::new().fill(color(p.window)).inner_margin(16);
        CentralPanel::default().frame(page).show(ui, |ui| {
            ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                self.page(ui, resident, p, &mut action);
            });
        });
        // Last, so that Tab does not start with Quit.
        if let Some((mut ui, status)) = footer {
            ui.horizontal(|ui| show_footer(ui, status, &mut action));
        }
        action
    }

    fn page(
        &mut self,
        ui: &mut Ui,
        resident: &Resident,
        p: &Palette,
        action: &mut Option<HomeAction>,
    ) {
        ui.horizontal_top(|ui| {
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::hover());
            icons::paint(ui.painter(), rect, Icon::App, p);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                let title = RichText::new("Spyglass Capture").font(semibold(17.0));
                ui.horizontal(|ui| {
                    ui.label(title.color(color(p.text)));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        own_windows(ui, resident, action);
                    });
                });
                if self.first.is_none() {
                    ui.label(RichText::new(intro(resident)).color(color(p.muted)));
                }
                ui.horizontal(|ui| {
                    help_and_coffee(ui, action);
                    let right = Layout::right_to_left(Align::Center);
                    ui.with_layout(right, |ui| muted(ui, release::label()));
                });
            });
        });
        ui.add_space(6.0);
        if let Some(problem) = &self.settings_problem {
            let title = "Your settings are not in use";
            callout(ui, Icon::Warning, title, problem, |ui| {
                let open = commands::get(CommandId::OpenSettings);
                let button = Action::new(open.icon, open.label);
                if button.look(Look::Main).show(ui).clicked() {
                    *action = Some(HomeAction::Run(open.id));
                }
            });
            ui.add_space(4.0);
        }
        let status = match resident {
            Resident::Running(status) => status,
            Resident::Unknown => return,
            Resident::Starting => {
                announce(&muted(ui, "Starting Spyglass..."));
                return;
            }
            Resident::Absent => return not_running(ui, false, action),
            Resident::Failed => return not_running(ui, true, action),
        };
        match status
            .keys
            .iter()
            .find(|b| b.command == CommandId::CaptureRegion)
        {
            Some(b) if b.problem.is_some() => key_problem(ui, b, status, action),
            _ => {
                // The resident repeats the problem with the settings here.
                let note = status
                    .note
                    .as_ref()
                    .filter(|_| self.settings_problem.is_none());
                if let Some(note) = note {
                    callout(ui, note_icon(status), note, "", |_| {});
                    ui.add_space(4.0);
                }
            }
        }
        match (&status.audio, &status.audio_problem) {
            (Some(audio), _) => recording_audio(ui, audio, action),
            (None, Some(problem)) => audio_problem(ui, problem, action),
            (None, None) => {}
        }
        match self.first.clone() {
            Some(folder) => self.first_start(ui, status, &folder, action),
            None => self.actions(ui, status, p, action),
        }
    }

    /// One calm screen: the key, and a button to try it.
    fn first_start(
        &mut self,
        ui: &mut Ui,
        status: &Status,
        folder: &str,
        action: &mut Option<HomeAction>,
    ) {
        let p = theme::current(ui.ctx());
        let region = commands::get(CommandId::CaptureRegion);
        card(ui, |ui| {
            heading(ui, "Your first capture");
            ui.add_space(4.0);
            let key = working_key(status, region.id).map(key_text);
            let press = match &key {
                Some(key) => format!("Press {key}"),
                None => "Choose Try it now".into(),
            };
            let steps = [
                (press.as_str(), "The screen freezes while you choose."),
                (
                    "Drag around what you want to show",
                    "Let go when it is right. Esc cancels.",
                ),
                (
                    "Paste it with Ctrl + V",
                    "In an email, a chat or a document.",
                ),
            ];
            for (i, (what, more)) in steps.into_iter().enumerate() {
                ui.horizontal_top(|ui| {
                    let (rect, _) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::hover());
                    ui.painter()
                        .circle_filled(rect.center(), 12.0, color(p.accent));
                    ui.painter().text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        i + 1,
                        semibold(13.0),
                        color(p.on_accent),
                    );
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        let what = RichText::new(what).font(semibold(14.0));
                        ui.label(what.color(color(p.text)));
                        muted(ui, more);
                    });
                });
                ui.add_space(6.0);
            }
            // A key that does not work comes first, and there is one main button at a time.
            let look = if key.is_some() {
                Look::Main
            } else {
                Look::Outlined
            };
            let try_it = Action::new(region.icon, "Try it now").look(look);
            if try_it.show(ui).clicked() {
                *action = Some(HomeAction::Run(region.id));
            }
        });
        ui.add_space(4.0);
        muted(ui, &format!("Every capture is also saved in {folder}. Nothing leaves this computer until you choose Share."));
        ui.add_space(4.0);
        let all = Action::new(Icon::OpenHome, "Show all ways to capture").look(Look::Quiet);
        if all.show(ui).clicked() {
            self.first = None;
        }
    }

    /// The search field and what it finds. Without a search: all capture modes.
    fn actions(
        &mut self,
        ui: &mut Ui,
        status: &Status,
        p: &Palette,
        action: &mut Option<HomeAction>,
    ) {
        let search = TextEdit::singleline(&mut self.query)
            .hint_text("What do you want to do?")
            .margin(egui::Margin::symmetric(8, 5))
            .desired_width(f32::INFINITY);
        let field = ui.add(search);
        field.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::SearchInput, true, "Search all actions")
        });
        escape_clears(&field, &mut self.query);
        ui.add_space(4.0);

        let query = self.query.trim();
        let mut found: Vec<&Command> = if query.is_empty() {
            let captures = commands::in_group(Group::Capture, status.available);
            let app = commands::in_group(Group::App, status.available);
            // The others have a button above or below the list.
            captures
                .chain(app.filter(|c| c.id == CommandId::ShowPanel))
                .collect()
        } else {
            commands::search(query, status.available)
        };
        // Only the one of the two that would do something.
        let paused = status.audio.as_ref().map(|audio| audio.paused);
        found.retain(|c| match c.id {
            CommandId::PauseAudio => paused != Some(true),
            CommandId::ResumeAudio => paused != Some(false),
            _ => true,
        });
        // This window is open already, and actions on a capture need one.
        found.retain(|c| match (c.id, c.group) {
            (CommandId::OpenHome, _) => false,
            (CommandId::ShowPanel, _) | (_, Group::Result) => status.has_capture,
            _ => true,
        });
        if found.is_empty() && !query.trim().is_empty() {
            let text =
                format!("Nothing found for “{query}”. Try a word such as “window” or “text”.");
            ui.label(RichText::new(text).color(color(p.muted)));
        }
        let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if !query.is_empty() && enter {
            *action = found.first().map(|c| HomeAction::Run(c.id));
        }
        // With both kinds of recording there are more cards than fit at the usual height.
        let height = if found.len() > 8 { 40.0 } else { 44.0 };
        for command in found {
            if command_card(ui, command, working_key(status, command.id), height) {
                *action = Some(HomeAction::Run(command.id));
            }
        }
    }
}

/// A recording must not go on unseen.
fn recording_audio(ui: &mut Ui, audio: &AudioNow, action: &mut Option<HomeAction>) {
    let what = match audio.paused {
        true => "Audio recording paused",
        false => "Recording audio",
    };
    let time = format!("{} so far", length_text(audio.ms));
    callout(ui, Icon::RecordAudio, what, &time, |ui| {
        let open = Action::new(Icon::RecordAudio, "Show the recording");
        if open.look(Look::Main).show(ui).clicked() {
            *action = Some(HomeAction::Run(CommandId::RecordAudio));
        }
        let stop = commands::get(CommandId::StopAudio);
        let button = Action::new(stop.icon, stop.short).name(stop.label);
        if button.show(ui).clicked() {
            *action = Some(HomeAction::Run(stop.id));
        }
    });
    ui.add_space(4.0);
}

fn audio_problem(ui: &mut Ui, problem: &str, action: &mut Option<HomeAction>) {
    let title = "The last audio recording had a problem";
    let body = format!("{}.", problem.trim_end_matches('.'));
    callout(ui, Icon::Warning, title, &body, |ui| {
        let open = commands::get(CommandId::RecordAudio);
        if Action::new(open.icon, open.label).show(ui).clicked() {
            *action = Some(HomeAction::Run(open.id));
        }
    });
    ui.add_space(4.0);
}

fn note_icon(status: &Status) -> Icon {
    match status.note_is_bad {
        true => Icon::Warning,
        false => Icon::Check,
    }
}

fn working_key(status: &Status, command: CommandId) -> Option<&str> {
    let binding = status.keys.iter().find(|b| b.command == command);
    binding
        .filter(|b| b.problem.is_none())
        .map(|b| b.keys.as_str())
}

fn not_running(ui: &mut Ui, failed: bool, action: &mut Option<HomeAction>) {
    let (title, body, label) = match failed {
        false => (
            "Spyglass is not running",
            "The capture keys work only while Spyglass runs in the background.",
            "Start Spyglass",
        ),
        true => (
            "Spyglass did not start",
            "Your captures are safe. Try again. If it keeps happening, unzip Spyglass again.",
            "Try again",
        ),
    };
    callout(ui, Icon::Warning, title, body, |ui| {
        let icon = if failed { Icon::TryAgain } else { Icon::Check };
        let start = Action::new(icon, label).look(Look::Main);
        if start.show(ui).clicked() {
            *action = Some(HomeAction::StartResident);
        }
    });
}

/// The studio opens these itself, so they work without the resident. From right to left.
fn own_windows(ui: &mut Ui, resident: &Resident, action: &mut Option<HomeAction>) {
    let available = match resident {
        Resident::Running(status) => status.available,
        _ => WINDOWS,
    };
    // Tab must go from left to right.
    let ids = [
        CommandId::OpenEditor,
        CommandId::OpenHistory,
        CommandId::OpenSettings,
    ];
    let offered: Vec<_> = ids
        .into_iter()
        .map(commands::get)
        .filter(|c| available.has(c.need))
        .collect();
    let button = |c: &'static Command| Action::new(c.icon, c.short).name(c.label).look(Look::Quiet);
    let width: f32 = offered.iter().map(|c| button(c).width(ui) + 4.0).sum();
    let size = vec2(width, 28.0);
    let left = Layout::left_to_right(Align::Center);
    ui.allocate_ui_with_layout(size, left, |ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for command in offered {
            if button(command).show(ui).clicked() {
                *action = Some(HomeAction::Run(command.id));
            }
        }
    });
}

/// Also without the resident: the studio does both itself.
fn help_and_coffee(ui: &mut Ui, action: &mut Option<HomeAction>) {
    let help = commands::get(CommandId::OpenHelp);
    let button = Action::new(help.icon, help.short).look(Look::Quiet);
    if button.show(ui).clicked() {
        *action = Some(HomeAction::Run(help.id));
    }
    let coffee = Action::new(Icon::Share, "Buy me a coffee").look(Look::Quiet);
    if coffee.show(ui).clicked() {
        *action = Some(HomeAction::About);
    }
}

fn show_footer(ui: &mut Ui, status: &Status, action: &mut Option<HomeAction>) {
    let quit = commands::get(CommandId::Quit);
    let button = Action::new(quit.icon, quit.short)
        .name(quit.label)
        .look(Look::Quiet);
    let room = ui.available_width() - button.width(ui) - 8.0;
    ui.allocate_ui(vec2(room, 28.0), |ui| {
        let text = match status.has_tray {
            true => "You can close this window. Spyglass stays in the tray.",
            false => "You can close this window. The keys keep working.",
        };
        ui.set_width(room);
        muted(ui, text);
    });
    let tip = "The capture keys stop until you start Spyglass again. Your captures stay.";
    if button.show(ui).on_hover_text(tip).clicked() {
        *action = Some(HomeAction::Run(quit.id));
    }
}

fn intro(resident: &Resident) -> String {
    let key = match resident {
        Resident::Running(status) => working_key(status, CommandId::CaptureRegion),
        _ => None,
    };
    match key {
        Some(key) => format!("Press {} in any program, or start here.", key_text(key)),
        None => "Take a picture of your screen, a window or a part of it.".into(),
    }
}

fn command_card(ui: &mut Ui, command: &Command, key: Option<&str>, height: f32) -> bool {
    let detail = match command.id {
        CommandId::CaptureRegion => "Drag an area, or click a window",
        CommandId::CaptureWindow => "Click the window you want",
        CommandId::CaptureFullScreen => "Everything on one screen",
        CommandId::CaptureText => "Read words in a picture or program",
        CommandId::CaptureLastRegion => "The same place, without dragging",
        CommandId::CaptureAllScreens => "Everything on every screen, in one picture",
        CommandId::CaptureDelayed => "Time to open a menu first",
        CommandId::CaptureVideo => "An area, a window or a whole screen, with sound",
        CommandId::RecordAudio => "Microphone, computer sound or an app such as Teams",
        CommandId::ShowPanel => "Copy it again, or keep it on top",
        _ => command.short,
    };
    let size = vec2(ui.available_width(), height);
    let look = if command.id == CommandId::CaptureRegion {
        Look::Main
    } else {
        Look::Outlined
    };
    let key = key.map(key_text);
    Action::new(command.icon, command.label)
        .look(look)
        .key(key.as_deref())
        .show_card(ui, size, detail)
        .clicked()
}

/// Says why the main key does not work, with fixes that work from here.
fn key_problem(ui: &mut Ui, binding: &Binding, status: &Status, action: &mut Option<HomeAction>) {
    let (title, body) = hotkeys::problem_text(binding, status.snipping_tool_has_key);
    let body = match &status.note {
        Some(note) => format!("{note} {body}"),
        None => body,
    };
    callout(ui, Icon::Warning, &title, &body, |ui| {
        for (i, (fix, label)) in KeyFix::offers(status.snipping_tool_has_key)
            .into_iter()
            .enumerate()
        {
            let look = if i == 0 { Look::Main } else { Look::Outlined };
            if Action::new(fix.icon(), &label)
                .look(look)
                .show(ui)
                .clicked()
            {
                *action = Some(HomeAction::FixKeys(fix));
            }
        }
    });
    ui.add_space(6.0);
}

#[cfg(test)]
mod tests;
