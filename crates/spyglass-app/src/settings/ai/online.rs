//! The online service, its sign-in or key, and connecting an assistant.
use super::{AiRows, At, Done};
use crate::{
    services::Services,
    theme::{
        controls::{self, announce, choices, muted},
        widgets::{Action, Look},
    },
};
use eframe::egui::{Context, Ui};
use spyglass_core::{ai::OnlineService, registry::Problem, settings::Settings};
use spyglass_share::Secret;
use spyglass_ui_model::icons::Icon;
use std::sync::Arc;

/// Where the key of the Claude API is kept: the password store of Windows.
const CLAUDE: (&str, &str) = ("ai.claude", "key");

impl AiRows {
    pub(super) fn online(
        &mut self,
        ui: &mut Ui,
        services: &Arc<Services>,
        name: &str,
        s: &mut Settings,
    ) {
        let ctx = ui.ctx().clone();
        let mut service = s.ai.online.service;
        let options = [
            (None, "Off"),
            (Some(OnlineService::ChatGpt), "ChatGPT"),
            (Some(OnlineService::Claude), "Claude"),
        ];
        if choices(ui, name, &mut service, &options) {
            match service {
                // Nothing is sent before the user read what is sent.
                Some(service) => self.asking = Some(service),
                None => s.ai.online = Default::default(),
            }
        }
        match s.ai.online.service {
            None => drop(muted(ui, "Everything stays on this computer.")),
            Some(chosen) => {
                if !self.asked {
                    self.status(&ctx, services);
                }
                match chosen {
                    OnlineService::ChatGpt => self.chat_gpt(ui, services),
                    OnlineService::Claude => self.claude(ui, services),
                }
                self.said(ui, At::Online);
            }
        }
    }

    fn chat_gpt(&mut self, ui: &mut Ui, services: &Arc<Services>) {
        let ctx = ui.ctx().clone();
        let text = match &self.sign_in {
            None => "Looking for the Codex program...".to_owned(),
            Some(None) => "Spyglass could not ask the Codex program.".to_owned(),
            Some(Some(s)) if !s.installed => {
                "The Codex program of OpenAI is not installed. Install it first.".to_owned()
            }
            Some(Some(s)) if !s.signed_in => "You are not signed in yet.".to_owned(),
            Some(Some(s)) if !s.detail.is_empty() => s.detail.clone(),
            Some(Some(_)) => "You are signed in.".to_owned(),
        };
        announce(&muted(ui, &text));
        ui.horizontal_wrapped(|ui| {
            let sign = Action::new(Icon::Link, "Sign in with the Codex program");
            if sign.show(ui).clicked() {
                self.act(&ctx, services, At::Online, |services| {
                    let done = services.ai.ask(&["online", "sign-in"]);
                    done.map_err(|e| Problem::new(e.to_string(), "sign-in"))?;
                    Ok(status_of(services))
                });
            }
            if Action::new(Icon::TryAgain, "Check again")
                .show(ui)
                .clicked()
            {
                self.status(&ctx, services);
            }
        });
    }

    fn claude(&mut self, ui: &mut Ui, services: &Arc<Services>) {
        let ctx = ui.ctx().clone();
        let hint = match self.has_key {
            true => "A key is stored",
            false => "Key of the Claude API",
        };
        let width = ui.available_width().min(320.0);
        controls::hidden_field(ui, "Claude key", &mut self.new_key, hint, width);
        muted(
            ui,
            "Kept in the password store of Windows, never in the settings file.",
        );
        ui.horizontal_wrapped(|ui| {
            let typed = !self.new_key.trim().is_empty();
            let save = Action::new(Icon::Check, "Store the key");
            if ui.add_enabled_ui(typed, |ui| save.show(ui)).inner.clicked() {
                let key = Secret::new(std::mem::take(&mut self.new_key).trim().to_owned());
                self.act(&ctx, services, At::Online, move |services| {
                    services.secrets.set(CLAUDE.0, CLAUDE.1, &key)?;
                    Ok(Done::Status(None, true))
                });
            }
            let remove = Action::new(Icon::Delete, "Remove the key");
            if self.has_key && remove.show(ui).clicked() {
                self.act(&ctx, services, At::Online, |services| {
                    services.secrets.delete(CLAUDE.0, CLAUDE.1)?;
                    Ok(Done::Status(None, false))
                });
            }
        });
    }

    /// Below the online choices: how Claude can use Spyglass with a subscription.
    pub fn connect(&mut self, ui: &mut Ui, services: &Arc<Services>) {
        let ctx = ui.ctx().clone();
        controls::text(ui, "Connect Claude or another assistant");
        muted(
            ui,
            "A Claude subscription cannot be used by other programs. So it goes the other way \
             round: Claude works in Spyglass, and reads what waits with your subscription. Turn on \
             the assistants below as well.",
        );
        ui.horizontal_wrapped(|ui| {
            for (label, to) in [
                ("Add to Claude Code", "claude-code"),
                ("Add to the Claude app", "claude-desktop"),
                ("Copy the configuration", "print"),
            ] {
                // The program from the Store may not change the file of the Claude app.
                if to == "claude-desktop" && spyglass_core::paths::from_store() {
                    continue;
                }
                let button = Action::new(Icon::Plugin, label).show(ui);
                if !button.clicked() {
                    continue;
                }
                self.act(&ctx, services, At::Assistants, move |services| {
                    let done = services.ai.ask(&["mcp-setup", to]);
                    let printed = done.map_err(|e| Problem::new(e.to_string(), "mcp-setup"))?;
                    Ok(match to {
                        "print" => Done::Copy(printed),
                        _ => Done::Said("Added. Start your assistant again to see Spyglass."),
                    })
                });
            }
        });
        self.said(ui, At::Assistants);
    }

    /// The window that says what is sent, before a service is chosen.
    pub fn consent(&mut self, ctx: &Context, s: &mut Settings) {
        let Some(service) = self.asking else { return };
        let to = match service {
            OnlineService::ChatGpt => "OpenAI, with your own ChatGPT plan",
            OnlineService::Claude => "Anthropic, with your own key of the Claude API",
        };
        let heading = format!("Use {}?", service.label());
        let text = |ui: &mut Ui, (): &mut ()| {
            controls::text(
                ui,
                &format!(
                    "Spyglass then sends to {to}:\n\n- the pictures and pages you ask it to read \
                     or describe, with the name of the file, the program in it and your \
                     categories\n- for folders with rules: your explanation and your examples \
                     too\n- the text of a transcript, to give it a name, when you make this the \
                     usual way"
                ),
            );
            ui.add_space(4.0);
            controls::text(
                ui,
                "Sound is never sent. Their rules apply to what is sent. When it is a company \
                 account, your company may have rules about it too.",
            );
        };
        let buttons = |ui: &mut Ui, (): &mut ()| {
            let mut answer = None;
            ui.horizontal_wrapped(|ui| {
                let no = Action::new(Icon::Close, "Not now").show(ui);
                controls::start_here(&no);
                if no.clicked() {
                    answer = Some(false);
                }
                let label = format!("Use {}", service.label());
                let yes = Action::new(Icon::Check, &label).look(Look::Main);
                if yes.show(ui).clicked() {
                    answer = Some(true);
                }
            });
            answer
        };
        let name = "online consent";
        let ((), answer, closed) =
            controls::dialog_with(ctx, name, &heading, &mut (), text, Some(buttons));
        let answer = answer.flatten();
        if answer == Some(true) {
            s.ai.online.service = Some(service);
            self.asked = false;
        }
        if closed || answer.is_some() {
            self.asking = None;
            ctx.request_repaint();
        }
    }
}

pub(super) fn status_of(services: &Services) -> Done {
    let answer = services.ai.ask(&["online", "status"]);
    let sign_in = answer
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok());
    let key = services.secrets.get(CLAUDE.0, CLAUDE.1);
    Done::Status(sign_in, matches!(key, Ok(Some(_))))
}
