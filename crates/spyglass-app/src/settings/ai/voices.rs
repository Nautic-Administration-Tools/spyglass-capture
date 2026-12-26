//! The people whose voices Spyglass knows: another name, or forget them.
use crate::{
    ai::Watch,
    services::Services,
    theme::{
        controls::{announce, field, muted, trouble},
        widgets::{Action, Look},
    },
    work::Work,
};
use eframe::egui::Ui;
use spyglass_core::{ai::VoiceStore, registry::Problem};
use spyglass_ui_model::icons::Icon;
use std::{io, sync::Arc, time::Duration};

/// Names with the number of recordings, or why they cannot be read.
type Known = Result<Vec<(String, usize)>, String>;

#[derive(Default)]
pub struct VoiceList {
    watch: Option<Watch<Known>>,
    acting: Work<()>,
    /// Who gets another name, and what is typed.
    renaming: Option<(String, String)>,
    /// "Forget all voices" was pressed once.
    sure: bool,
    said: Option<Result<String, String>>,
}

impl VoiceList {
    pub fn show(&mut self, ui: &mut Ui, services: &Arc<Services>) {
        let store = VoiceStore::new(services.paths.ai());
        if let Some(done) = self.acting.take() {
            if let Err(problem) = done {
                self.said = Some(Err(problem.message));
            }
            self.watch.iter().for_each(Watch::again);
        }
        let watch = self.watch.get_or_insert_with(|| {
            let store = store.clone();
            Watch::start(ui.ctx(), Duration::from_secs(2), move || {
                let people = store.read().map_err(|e| e.to_string())?.people;
                Ok(people
                    .into_iter()
                    .map(|p| (p.name.clone(), p.recordings()))
                    .collect())
            })
        });
        let known = watch.latest().cloned();
        match &self.said {
            Some(Ok(text)) => announce(&muted(ui, text)),
            Some(Err(text)) => trouble(ui, text),
            None => {}
        }
        let people = match known {
            None => return,
            Some(Ok(people)) if people.is_empty() => return,
            Some(Ok(people)) => people,
            Some(Err(why)) => {
                trouble(ui, &format!("The known voices cannot be read: {why}."));
                Vec::new()
            }
        };
        for (name, count) in &people {
            self.person(ui, &store, name, *count);
        }
        ui.horizontal_wrapped(|ui| {
            if !self.sure {
                let all = Action::new(Icon::Delete, "Forget all voices").look(Look::Quiet);
                self.sure = all.show(ui).clicked();
                return;
            }
            muted(ui, "Forget all voices? Names in transcripts stay.");
            if Action::new(Icon::Delete, "Forget them").show(ui).clicked() {
                self.sure = false;
                self.act(
                    ui,
                    &store,
                    "All voices are forgotten.",
                    VoiceStore::forget_all,
                );
            }
            let keep = Action::new(Icon::Close, "Keep them").look(Look::Quiet);
            if keep.show(ui).clicked() {
                self.sure = false;
            }
        });
    }

    fn person(&mut self, ui: &mut Ui, store: &VoiceStore, name: &str, count: usize) {
        if let Some((_, typed)) = self.renaming.as_mut().filter(|(who, _)| who == name) {
            let (mut save, mut close) = (false, false);
            ui.horizontal_wrapped(|ui| {
                field(ui, &format!("New name of {name}"), typed, "Name", 200.0);
                save = Action::new(Icon::Check, "Save name").show(ui).clicked();
                let cancel = Action::new(Icon::Close, "Cancel").name("Cancel the new name");
                close = cancel.look(Look::Quiet).show(ui).clicked();
            });
            if save && !typed.trim().is_empty() {
                let (from, to) = (name.to_owned(), typed.trim().to_owned());
                let said = format!("{from} is now {to}. Names in transcripts stay.");
                self.act(ui, store, &said, move |store| store.rename(&from, &to));
                close = true;
            }
            if close {
                self.renaming = None;
            }
            return;
        }
        ui.horizontal_wrapped(|ui| {
            let from = match count {
                1 => "1 recording".to_owned(),
                n => format!("{n} recordings"),
            };
            muted(ui, &format!("{name}  ·  known from {from}"));
            let say = format!("Rename {name}");
            let rename = Action::new(Icon::Edit, "Rename").name(&say);
            if rename.look(Look::Quiet).show(ui).clicked() {
                self.renaming = Some((name.to_owned(), name.to_owned()));
            }
            let say = format!("Forget {name}");
            let forget = Action::new(Icon::Delete, "Forget").name(&say);
            if forget.look(Look::Quiet).show(ui).clicked() {
                let who = name.to_owned();
                let said = format!("The voice of {name} is forgotten.");
                self.act(ui, store, &said, move |store| store.forget(&who));
            }
        });
    }

    fn act(
        &mut self,
        ui: &Ui,
        store: &VoiceStore,
        said: &str,
        act: impl FnOnce(&VoiceStore) -> io::Result<()> + Send + 'static,
    ) {
        if self.acting.is_running() {
            return;
        }
        self.said = Some(Ok(said.to_owned()));
        let store = store.clone();
        self.acting.start(ui.ctx(), move |_| {
            act(&store).map_err(|e| Problem::new(format!("That did not work: {e}."), "voices"))
        });
    }
}
