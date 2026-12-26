//! The window "Folder rules": what to read in the files of a folder and how to write it down, in
//! four steps.
mod files;
#[cfg(test)]
mod tests;
mod view;

use crate::{
    ai::{self, download::Outcome, download::Requester, system::Scan, text::TextPanel},
    page::{Leave, Page, Wish},
    services::Services,
    work::Work,
};
use eframe::egui::{vec2, Context, TextureHandle, Ui, Vec2};
use spyglass_core::{
    ai::{
        rules::{Example, Rules},
        Want, Work as AiWork,
    },
    registry::Problem,
    settings::Settings,
    Bitmap,
};
use spyglass_ui_model::studio::View;
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

const SIZE: Vec2 = vec2(820.0, 720.0);

/// The rules as they are typed.
#[derive(Clone, PartialEq, Default)]
struct Form {
    rules: Rules,
    /// Separated by commas.
    files: String,
    columns: Vec<String>,
}

fn parts(text: &str) -> Vec<String> {
    let parts = text.split(',').map(str::trim);
    parts.filter(|p| !p.is_empty()).map(String::from).collect()
}

impl Form {
    fn new(rules: Rules) -> Self {
        Self {
            files: rules.files.join(", "),
            columns: rules.fields.iter().map(|f| f.columns.join(", ")).collect(),
            rules,
        }
    }

    fn rules(&self) -> Rules {
        let mut rules = self.rules.clone();
        rules.files = parts(&self.files);
        for (field, columns) in rules.fields.iter_mut().zip(&self.columns) {
            field.columns = parts(columns);
        }
        rules
    }
}

/// What is known of a folder.
struct Loaded {
    form: Form,
    /// The rules file is there.
    saved: bool,
    /// Why it cannot be read.
    problem: Option<String>,
}

enum Done {
    Loaded(PathBuf, Box<Loaded>),
    /// The rules as they are on the disk now.
    Saved(Box<Form>, Then),
    /// The same, with this new example.
    Kept(Box<Form>, Example),
    /// How many files of the folder the rules would take.
    Counted(usize),
    Said(String),
}

/// What comes after the rules are saved.
#[derive(Clone)]
enum Then {
    Nothing,
    Try(PathBuf),
    Watch,
    /// Goes on to this folder.
    Open(PathBuf),
}

pub struct RulesPage {
    folder: Option<PathBuf>,
    /// The folder that was asked for and still has to be read.
    wanted: Option<PathBuf>,
    loaded: Option<Loaded>,
    /// As it is on the disk.
    saved: Form,
    working: Work<Done>,
    previewing: Work<(PathBuf, Option<Bitmap>)>,
    choosing: Work<Option<(PathBuf, bool)>>,
    requester: Requester,
    /// The file that is tried, its panel and its picture.
    tried: Option<(PathBuf, TextPanel)>,
    preview: Option<(PathBuf, Option<TextureHandle>)>,
    /// How many files are there, while the user is asked about them.
    there: Option<usize>,
    notice: Option<String>,
    trouble: Option<String>,
    /// Closing the window started a save.
    leaving: bool,
    /// The user was told why the rules are not saved, and may leave without them.
    warned: bool,
}

impl RulesPage {
    pub fn new(folder: Option<PathBuf>) -> Self {
        Self {
            folder: None,
            wanted: folder,
            loaded: None,
            saved: Form::default(),
            working: Work::default(),
            previewing: Work::default(),
            choosing: Work::default(),
            requester: Requester::default(),
            tried: None,
            preview: None,
            there: None,
            notice: None,
            trouble: None,
            leaving: false,
            warned: false,
        }
    }

    fn is_dirty(&self) -> bool {
        let loaded = self.loaded.as_ref();
        loaded.is_some_and(|l| l.form != self.saved)
    }

    fn watched(&self, services: &Services) -> bool {
        let folders = services.settings.get().ai.watched;
        let folder = self.folder.as_ref();
        folder.is_some_and(|f| folders.contains(f))
    }

    fn hear(&mut self, ctx: &Context, services: &Arc<Services>) {
        // Kept until the work before it is done, so that no choice is lost.
        let chosen = self.choosing.take_if(!self.working.is_running());
        if let Some(Ok(Some((path, is_folder)))) = chosen {
            match is_folder {
                // Typed rules go to their own folder first.
                true if self.is_dirty() => match self.why_not() {
                    Some(why) => self.trouble = Some(why),
                    None => self.save(ctx, services, Then::Open(path)),
                },
                true => self.wanted = Some(path),
                false => self.save(ctx, services, Then::Try(path)),
            }
        }
        if !self.working.is_running() {
            if let Some(folder) = self.wanted.take() {
                self.working.start(ctx, move |_| {
                    let loaded = Box::new(files::load(&folder));
                    Ok(Done::Loaded(folder, loaded))
                });
            }
        }
        match self.working.take() {
            Some(Ok(Done::Loaded(folder, loaded))) => {
                self.saved = loaded.form.clone();
                self.folder = Some(folder);
                self.loaded = Some(*loaded);
                (self.tried, self.preview, self.there) = (None, None, None);
                (self.notice, self.trouble) = (None, None);
                self.warned = false;
            }
            Some(Ok(Done::Saved(form, then))) => {
                self.saved = *form;
                self.after_saving(ctx, services, then);
            }
            Some(Ok(Done::Kept(form, example))) => {
                self.saved = *form;
                if let Some(loaded) = &mut self.loaded {
                    (loaded.saved, loaded.problem) = (true, None);
                    let examples = &mut loaded.form.rules.examples;
                    if !examples.contains(&example) {
                        examples.push(example);
                    }
                }
                self.notice = Some("Kept as an example for the files to come.".into());
            }
            Some(Ok(Done::Counted(0))) => self.watch(ctx, services, Scan::Skip),
            Some(Ok(Done::Counted(there))) => self.there = Some(there),
            Some(Ok(Done::Said(text))) => self.notice = Some(text),
            Some(Err(problem)) => self.trouble = Some(problem.message),
            None => {}
        }
        if let Some(Ok((file, picture))) = self.previewing.take() {
            let texture =
                picture.map(|image| crate::picture::texture(ctx, "rules preview", &image));
            self.preview = Some((file, texture));
        }
        match self.requester.show(ctx, services) {
            Some(Outcome::Failed(text)) => self.trouble = Some(text),
            Some(Outcome::Queued(_)) | Some(Outcome::Cancelled) | None => {}
        }
    }

    fn choose(&mut self, ctx: &Context, services: &Arc<Services>, folder: bool) {
        if self.choosing.is_running() {
            return;
        }
        let services = services.clone();
        let start = self.folder.clone();
        self.choosing.start(ctx, move |_| {
            let chosen = match folder {
                true => services
                    .desktop
                    .choose_folder("Which folder gets rules?", start.as_deref()),
                false => services.desktop.choose_file(
                    "Which file should be tried?",
                    (
                        "Pictures and PDF",
                        &["pdf", "png", "jpg", "jpeg", "webp", "bmp", "tif", "tiff"],
                    ),
                ),
            };
            Ok(chosen.map(|path| (path, folder)))
        });
    }

    /// Why what is typed cannot be saved by itself now, as a sentence.
    fn why_not(&self) -> Option<String> {
        let loaded = self.loaded.as_ref()?;
        if loaded.problem.is_some() {
            // The user did not agree yet to replace a file that somebody wrote by hand.
            let text =
                "Not saved: the file with the rules has a mistake. Choose Save the rules to \
                        replace it.";
            return Some(text.into());
        }
        let wrong = loaded.form.rules().check().err()?;
        Some(format!("Not saved: {wrong}."))
    }

    fn save(&mut self, ctx: &Context, _services: &Arc<Services>, then: Then) {
        let (Some(folder), Some(loaded)) = (self.folder.clone(), &self.loaded) else {
            return;
        };
        if self.working.is_running() {
            return;
        }
        let rules = loaded.form.rules();
        (self.notice, self.trouble) = (None, None);
        let form = Box::new(loaded.form.clone());
        self.working.start(ctx, move |_| {
            rules
                .save(&folder)
                .map_err(|text| Problem::new(format!("{text}."), "rules"))?;
            Ok(Done::Saved(form, then))
        });
    }

    fn after_saving(&mut self, ctx: &Context, services: &Arc<Services>, then: Then) {
        if let Some(loaded) = &mut self.loaded {
            loaded.saved = true;
            loaded.problem = None;
        }
        self.warned = false;
        let Some(folder) = self.folder.clone() else {
            return;
        };
        match then {
            Then::Nothing => self.notice = Some("The rules are saved.".into()),
            Then::Open(folder) => self.wanted = Some(folder),
            Then::Try(file) => self.try_on(ctx, services, folder, file),
            Then::Watch => {
                let rules = self.loaded.as_ref().map(|l| l.form.rules());
                let Some(rules) = rules else { return };
                self.working.start(ctx, move |_| {
                    Ok(Done::Counted(files::count(&folder, &rules)))
                });
            }
        }
    }

    fn try_on(&mut self, ctx: &Context, services: &Arc<Services>, folder: PathBuf, file: PathBuf) {
        let describe = self.loaded.as_ref().is_some_and(|l| l.form.rules.describe);
        let mut want = vec![Want::Text];
        if describe {
            want.push(Want::Describe);
        }
        let work = AiWork {
            file: file.clone(),
            want,
            rules: Some(folder.clone()),
            ..Default::default()
        };
        let mut panel = TextPanel::new(file.clone());
        panel.rules = Some(folder);
        self.tried = Some((file.clone(), panel));
        self.requester.ask(ctx, services, vec![work]);
        let shown = file.clone();
        self.preview = None;
        self.previewing.start(ctx, move |_| {
            let picture = files::preview(&shown);
            Ok((shown, picture))
        });
    }

    /// Switches watching on, after the files that are there are dealt with.
    fn watch(&mut self, ctx: &Context, services: &Arc<Services>, scan: Scan) {
        let Some(folder) = self.folder.clone() else {
            return;
        };
        self.there = None;
        let services = services.clone();
        self.working.start(ctx, move |_| {
            if scan == Scan::Skip {
                // Before the folder is watched. The tray program looks at a watched folder by
                // itself, and would convert the files that are there.
                services.ai.start_scan(&folder, scan).map_err(|e| {
                    let text = "The folder is not watched: Spyglass could not note which files \
                                are there already. Try again.";
                    Problem::new(text, e.to_string())
                })?;
            }
            let on = |s: &mut Settings| {
                if !s.ai.watched.contains(&folder) {
                    s.ai.watched.push(folder.clone());
                }
            };
            services.settings.change(on);
            // `scan` reads the file, so it must be written first.
            if let Err(problem) = services.settings.save() {
                services
                    .settings
                    .change(|s| s.ai.watched.retain(|w| *w != folder));
                return Err(problem.into());
            }
            let _ = (services.resident)(&spyglass_ui_model::studio::Question::ReloadSettings);
            if scan != Scan::Skip {
                services.ai.start_scan(&folder, scan).map_err(|e| {
                    Problem::new(
                        "The folder is watched, but its files could not be looked at now.",
                        e.to_string(),
                    )
                })?;
            }
            Ok(Done::Said(match scan {
                Scan::Skip => "New files in this folder are converted by themselves.".into(),
                _ => "The files are converted. Background work shows how far it is.".into(),
            }))
        });
    }

    fn stop_watching(&mut self, services: &Arc<Services>) {
        if let Some(folder) = self.folder.clone() {
            ai::change_settings(services, move |s| s.watched.retain(|w| *w != folder));
            self.notice = Some("This folder is no longer watched.".into());
        }
    }

    fn again(&mut self, ctx: &Context, services: &Arc<Services>) {
        let Some(folder) = self.folder.clone() else {
            return;
        };
        let services = services.clone();
        self.working.start(ctx, move |_| {
            services.ai.start_scan(&folder, Scan::Again).map_err(|e| {
                Problem::new(
                    "The files could not be looked at. Try again.",
                    e.to_string(),
                )
            })?;
            Ok(Done::Said(
                "All files are converted again. Background work shows how far it is.".into(),
            ))
        });
    }

    /// Keeps the tried file and its corrected values, to show the model what is meant.
    fn use_as_example(&mut self, ctx: &Context, services: &Arc<Services>) {
        let (Some(folder), Some(loaded), Some((file, panel))) =
            (self.folder.clone(), &self.loaded, &mut self.tried)
        else {
            return;
        };
        if self.working.is_running() {
            return;
        }
        panel.flush();
        (self.notice, self.trouble) = (None, None);
        let (mut form, file) = (Box::new(loaded.form.clone()), file.clone());
        let results = ai::results(services);
        self.working.start(ctx, move |_| {
            let example = files::keep_example(&results, &folder, &form.rules(), &file)?;
            if !form.rules.examples.contains(&example) {
                form.rules.examples.push(example.clone());
            }
            form.rules()
                .save(&folder)
                .map_err(|text| Problem::new(format!("{text}."), "rules"))?;
            Ok(Done::Kept(form, example))
        });
    }
}

impl Page for RulesPage {
    fn title(&self) -> String {
        "Folder rules - Spyglass Capture".into()
    }
    fn size(&self) -> Vec2 {
        SIZE
    }
    fn shows(&self, view: &View) -> bool {
        match view {
            View::Rules(None) => true,
            View::Rules(Some(folder)) => {
                let here = self.folder.as_ref().or(self.wanted.as_ref());
                here == Some(folder)
            }
            _ => false,
        }
    }

    fn take(&mut self, view: &View) -> bool {
        match view {
            View::Rules(Some(folder)) if !self.is_dirty() => {
                self.wanted = Some(folder.clone());
                true
            }
            _ => false,
        }
    }

    fn show(&mut self, ui: &mut Ui, services: &Arc<Services>) -> Vec<Wish> {
        let ctx = ui.ctx().clone();
        self.hear(&ctx, services);
        view::show(self, ui, services)
    }

    /// Typed rules are saved before the window goes, when they can be.
    fn may_close(&mut self, ctx: &Context, services: &Arc<Services>) -> Leave {
        self.hear(ctx, services);
        if self.working.is_running() {
            ctx.request_repaint_after_secs(0.03);
            return Leave::Wait;
        }
        if let Some((_, panel)) = &mut self.tried {
            panel.flush();
        }
        if !self.is_dirty() {
            return Leave::Yes;
        }
        // The first time it stays and says why.
        if self.warned {
            return Leave::Yes;
        }
        let why = self.why_not();
        // The save for the last try to leave failed, and `trouble` says why.
        let failed = std::mem::take(&mut self.leaving);
        if why.is_some() || failed {
            self.trouble = why.or(self.trouble.take());
            self.warned = true;
            ctx.request_repaint();
            return Leave::No;
        }
        self.leaving = true;
        self.save(ctx, services, Then::Nothing);
        Leave::Wait
    }
}

fn name_of(path: &Path) -> String {
    ai::file_name(path)
}
