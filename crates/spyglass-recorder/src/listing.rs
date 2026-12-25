//! What can be recorded now, for the window where the user chooses.
use spyglass_core::audio::{AudioSource, FoundSource};
use spyglass_platform::recording::{Flow, Program, Session, SoundSystem};
use std::collections::{BTreeMap, HashMap, HashSet};

/// Draws the windows and sound of other programs, so its sound belongs to the program above it.
const WEB_VIEW: &str = "msedgewebview2.exe";
/// Parts of Windows that no user would choose.
const SYSTEM: &[&str] = &[
    "applicationframehost.exe",
    "audiodg.exe",
    "csrss.exe",
    "dwm.exe",
    "explorer.exe",
    "lockapp.exe",
    "searchapp.exe",
    "searchhost.exe",
    "services.exe",
    "shellexperiencehost.exe",
    "startmenuexperiencehost.exe",
    "svchost.exe",
    "systemsettings.exe",
    "textinputhost.exe",
    "widgets.exe",
    "winlogon.exe",
    WEB_VIEW,
];

/// Keeps the names of programs, so their files are read once.
#[derive(Default)]
pub struct Listing {
    /// By file name in lower case.
    titles: HashMap<String, Option<String>>,
    /// What the last list of apps came from. While this is the same, so are the apps.
    seen: Option<(Vec<Session>, Vec<u32>, Vec<FoundSource>)>,
}

impl Listing {
    /// The default pair, then each device, then the apps: those that play or have played first.
    pub fn found(&mut self, system: &dyn SoundSystem) -> Vec<FoundSource> {
        let mut found = self.devices(system);
        found.extend(self.apps(system));
        found
    }

    /// `found` without the apps, which is quick.
    pub fn devices(&self, system: &dyn SoundSystem) -> Vec<FoundSource> {
        let mut found = vec![
            entry(AudioSource::DefaultSpeakers, true),
            entry(AudioSource::DefaultMicrophone, true),
        ];
        for flow in [Flow::Speakers, Flow::Microphone] {
            let default = system.default_device(flow);
            for d in system.devices(flow).unwrap_or_default() {
                let active = default.as_ref() == Some(&d.id);
                let (id, name) = (d.id, d.name);
                let source = match flow {
                    Flow::Speakers => AudioSource::Speakers { id, name },
                    Flow::Microphone => AudioSource::Microphone { id, name },
                };
                found.push(entry(source, active));
            }
        }
        found
    }

    fn apps(&mut self, system: &dyn SoundSystem) -> Vec<FoundSource> {
        let sessions = system.sessions().unwrap_or_default();
        let windows = system.windowed().unwrap_or_default();
        if let Some((s, w, apps)) = &self.seen {
            if *s == sessions && *w == windows {
                return apps.clone();
            }
        }
        let all = system.programs().unwrap_or_default();
        let by_number: HashMap<u32, &Program> = all.iter().map(|p| (p.process, p)).collect();
        // By file name: the process to ask for the title, whether it plays, and whether it has a
        // sound session at all.
        let mut apps: BTreeMap<String, (&Program, bool, bool)> = BTreeMap::new();
        let played = sessions.iter().map(|s| (s.process, s.active, true));
        let shown = windows.iter().map(|&p| (p, false, false));
        for (process, active, session) in played.chain(shown) {
            let Some(program) = by_number.get(&process).and_then(|p| host(&by_number, p)) else {
                continue;
            };
            let file = program.file.to_lowercase();
            if program.process <= 4 || file.starts_with("spyglass") || SYSTEM.contains(&&*file) {
                continue;
            }
            let app = apps.entry(file).or_insert((program, false, false));
            app.1 |= active;
            app.2 |= session;
        }
        let mut found: Vec<(bool, bool, String, FoundSource)> = apps
            .into_iter()
            .map(|(file, (program, active, session))| {
                let title = self
                    .titles
                    .entry(file)
                    .or_insert_with(|| system.title(program.process))
                    .clone();
                let name = title.unwrap_or_else(|| stem(&program.file));
                let source = AudioSource::App {
                    program: program.file.clone(),
                    name: name.clone(),
                };
                (
                    !active,
                    !session,
                    name.to_lowercase(),
                    entry(source, active),
                )
            })
            .collect();
        found.sort_by(|a, b| (a.0, a.1, &a.2).cmp(&(b.0, b.1, &b.2)));
        let apps: Vec<FoundSource> = found.into_iter().map(|f| f.3).collect();
        self.seen = Some((sessions, windows, apps.clone()));
        apps
    }
}

fn entry(source: AudioSource, active: bool) -> FoundSource {
    FoundSource { source, active }
}

fn stem(file: &str) -> String {
    match file.to_ascii_lowercase().strip_suffix(".exe") {
        Some(short) => file[..short.len()].to_string(),
        None => file.to_string(),
    }
}

/// The program a user knows: for a web view the one above it.
fn host<'a>(all: &HashMap<u32, &'a Program>, program: &'a Program) -> Option<&'a Program> {
    let mut at = program;
    let mut seen = HashSet::new();
    while at.file.eq_ignore_ascii_case(WEB_VIEW) {
        if !seen.insert(at.process) {
            return None;
        }
        at = all.get(&at.parent)?;
    }
    Some(at)
}
