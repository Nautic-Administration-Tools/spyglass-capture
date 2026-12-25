//! Every test has its own temporary data folder.
mod common;
use common::*;
use spyglass_core::{
    job::JobContext,
    registry::{Origin, Problem, Registry, Value, Values},
};
use spyglass_share::{
    package::{Candidate, PackageLimits, Plugins},
    register, Secret, SecretStore,
};
use std::{
    io::{Cursor, Write},
    path::{Path, PathBuf},
    sync::Arc,
};
use tempfile::TempDir;
use zip::{write::SimpleFileOptions, ZipWriter};

const ID: &str = "com.example.images";
const KEY: &str = "fictional-key-4711";

fn manifest(host: &str, version: &str) -> String {
    format!(
        r#"
manifest = 1
id = "{ID}"
name = "Example Images"
version = "{version}"
api = "1.0"
publisher = "Example"
[[destination]]
id = "upload"
accepts = ["image/*"]
visibility = "anyone-with-link"
[destination.request]
url = "http://{host}/upload"
body = "binary"
headers = {{ Authorization = "Bearer {{secret:api_key}}" }}
[destination.response]
link = "{{response}}"
[[setting]]
id = "api_key"
type = "secret"
label = "API key"
[[setting]]
id = "album"
type = "text"
label = "Album"
"#
    )
}

fn zip(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, bytes) in files {
        writer
            .start_file(*name, SimpleFileOptions::default())
            .unwrap();
        writer.write_all(bytes).unwrap();
    }
    writer.finish().unwrap().into_inner()
}

struct Fixture {
    folder: TempDir,
    plugins: Plugins,
    store: Arc<Store>,
}

impl Fixture {
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let plugins = Plugins::new(folder.path().join("data"));
        Self {
            folder,
            plugins,
            store: Arc::default(),
        }
    }
    fn data(&self) -> PathBuf {
        self.folder.path().join("data")
    }
    fn open(&self, bytes: &[u8]) -> Result<Candidate, Problem> {
        self.open_with(bytes, &PackageLimits::default())
    }
    fn open_with(&self, bytes: &[u8], limits: &PackageLimits) -> Result<Candidate, Problem> {
        let path = self.folder.path().join("test.spyglass-plugin");
        std::fs::write(&path, bytes).unwrap();
        Candidate::open(&path, limits)
    }
    fn install(&self, host: &str, version: &str) -> Result<(), Problem> {
        let candidate = self.open(&zip(&[("plugin.toml", manifest(host, version).as_bytes())]))?;
        let approvals = self.plugins.facts(&candidate)?.approve_all();
        self.plugins
            .install(candidate, &approvals, &*self.store)
            .map(|_| ())
    }
    fn registry(&self) -> (Registry, usize) {
        let mut registry = Registry::default();
        let problems = register(
            &mut registry,
            Some(&self.plugins),
            self.store.clone(),
            &quick(),
        );
        (registry, problems.len())
    }
}

fn all_files(folder: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        if entry.path().is_dir() {
            files.extend(all_files(&entry.path()));
        } else {
            files.push(entry.path());
        }
    }
    files
}

/// Acceptance test A2, and the whole way to a shared link.
#[test]
fn installing_sends_nothing_and_sharing_works() {
    let server = Server::answering("200 OK", "", "https://img.example/1.png");
    let fixture = Fixture::new();
    let bytes = zip(&[
        ("plugin.toml", manifest(&server.host(), "1.0.0").as_bytes()),
        ("icon.png", b"\x89PNG\r\n\x1a\nicon"),
        ("LICENSE.txt", b"Fictional licence"),
    ]);
    let candidate = fixture.open(&bytes).unwrap();
    let facts = fixture.plugins.facts(&candidate).unwrap();
    assert_eq!(facts.servers[0].server.host, server.host());
    assert_eq!(
        facts.sentences(),
        [
            format!("Sends the captures you choose to {}", server.host()),
            "Anyone with the link can see what you upload".into(),
            format!(
                "{} is on this computer or in your local network",
                server.host()
            ),
            "Asks for \"API key\" and keeps it in your computer's password store".into(),
        ]
    );
    // Looking changes nothing, and nothing is installed without approval.
    assert!(!fixture.data().exists());
    let refused = fixture
        .plugins
        .install(candidate, &[], &*fixture.store)
        .unwrap_err();
    assert!(refused.message.contains("is not approved"), "{refused}");
    assert!(!fixture.data().exists());

    let candidate = fixture.open(&bytes).unwrap();
    fixture
        .plugins
        .install(candidate, &facts.approve_all(), &*fixture.store)
        .unwrap();
    let (registry, problems) = fixture.registry();
    assert_eq!((registry.destinations().len(), problems), (2, 0));
    assert_eq!(registry.destinations()[0].descriptor().id, "builtin.folder");
    assert_eq!(server.connections(), 0);

    let destination = registry.destination("com.example.images/upload").unwrap();
    let origin = Origin::Plugin {
        id: ID.into(),
        publisher: "Example".into(),
    };
    assert_eq!(destination.descriptor().origin, origin);
    fixture.store.set(ID, "api_key", &Secret::new(KEY)).unwrap();
    let shared = destination
        .send(&image("a.png"), &Values::new(), &JobContext::default())
        .unwrap();
    assert_eq!(shared.link.unwrap(), "https://img.example/1.png");
    assert_eq!(
        server.only_request().header("authorization"),
        format!("Bearer {KEY}")
    );
}

/// Acceptance test A5.
#[test]
fn hostile_packages_are_refused_and_leave_nothing() {
    let fixture = Fixture::new();
    let good = manifest("127.0.0.1:9", "1.0.0");
    let good = good.as_bytes();
    let mut cases: Vec<(&str, Vec<u8>)> = Vec::new();
    for name in [
        "../plugin.toml",
        "..\\plugin.toml",
        "/plugin.toml",
        "C:\\plugin.toml",
        "a/plugin.toml",
        "plugin.toml/",
        "PLUGIN.TOML",
        "plugin.toml:stream",
        "setup.exe",
        "plugin.toml.",
        "NUL",
    ] {
        cases.push((name, zip(&[("plugin.toml", good), (name, b"x")])));
    }
    let mut link = ZipWriter::new(Cursor::new(Vec::new()));
    link.start_file("plugin.toml", SimpleFileOptions::default())
        .unwrap();
    link.write_all(good).unwrap();
    link.add_symlink("LICENSE.txt", "../../secret", SimpleFileOptions::default())
        .unwrap();
    cases.push(("link", link.finish().unwrap().into_inner()));
    let mut folder = ZipWriter::new(Cursor::new(Vec::new()));
    folder
        .add_directory("plugins", SimpleFileOptions::default())
        .unwrap();
    cases.push(("folder", folder.finish().unwrap().into_inner()));
    cases.push(("no manifest", zip(&[("LICENSE.txt", b"x")])));
    cases.push(("no zip", b"not a zip file".to_vec()));
    cases.push((
        "large icon",
        zip(&[("plugin.toml", good), ("icon.png", &[0; 300 << 10])]),
    ));
    cases.push((
        "no icon",
        zip(&[("plugin.toml", good), ("icon.png", b"MZ")]),
    ));
    cases.push((
        "code",
        zip(&[("plugin.toml", good), ("plugin.wasm", b"\0asm")]),
    ));
    let names: Vec<String> = (0..33).map(|n| format!("{n}")).collect();
    let many: Vec<(&str, &[u8])> = names.iter().map(|n| (n.as_str(), &b"x"[..])).collect();
    cases.push(("many files", zip(&many)));
    for (name, bytes) in cases {
        let problem = fixture
            .open(&bytes)
            .err()
            .unwrap_or_else(|| panic!("{name} was accepted"));
        assert!(!problem.message.is_empty());
    }
    assert!(!fixture.data().exists());
    assert_eq!(all_files(fixture.folder.path()).len(), 1);
}

#[test]
fn a_zip_bomb_is_stopped_while_unpacking() {
    let fixture = Fixture::new();
    let good = manifest("127.0.0.1:9", "1.0.0");
    let mut bomb = zip(&[
        ("plugin.toml", good.as_bytes()),
        ("LICENSE.txt", &vec![0; 65 << 20]),
    ]);
    assert!(bomb.len() < 1 << 20);
    assert!(fixture
        .open(&bomb)
        .unwrap_err()
        .message
        .contains("too large"));
    // The same with a size field that claims one byte.
    let size = (65u32 << 20).to_le_bytes();
    let found: Vec<usize> = (0..bomb.len() - 4)
        .filter(|&i| bomb[i..i + 4] == size)
        .collect();
    assert!(!found.is_empty());
    for at in found {
        bomb[at..at + 4].copy_from_slice(&1u32.to_le_bytes());
    }
    assert!(fixture.open(&bomb).is_err());
    // The limit counts all files together.
    let two = zip(&[("plugin.toml", good.as_bytes()), ("LICENSE.txt", &[0; 900])]);
    let limits = PackageLimits {
        unpacked_bytes: good.len() as u64 + 899,
        ..PackageLimits::default()
    };
    assert!((two.len() as u64) < limits.unpacked_bytes);
    assert!(fixture
        .open_with(&two, &limits)
        .unwrap_err()
        .message
        .contains("too large"));
}

#[test]
fn update_go_back_and_forward() {
    let fixture = Fixture::new();
    fixture.install("127.0.0.1:9", "1.0.0").unwrap();
    fixture.install("127.0.0.1:9", "1.0.0").unwrap();
    assert!(fixture
        .plugins
        .go_back(ID)
        .unwrap_err()
        .message
        .contains("no previous"));

    // Another server: the old version stays active until the user agrees.
    let bytes = zip(&[("plugin.toml", manifest("127.0.0.1:10", "1.1.0").as_bytes())]);
    let candidate = fixture.open(&bytes).unwrap();
    let facts = fixture.plugins.facts(&candidate).unwrap();
    assert!(facts.asks_more);
    let old = fixture.plugins.list().unwrap().remove(0);
    assert_eq!(facts.replaces, Some(old.version));
    assert!(fixture
        .plugins
        .install(candidate, &old.approvals, &*fixture.store)
        .is_err());
    assert_eq!(fixture.plugins.list().unwrap(), std::slice::from_ref(&old));

    fixture.install("127.0.0.1:10", "1.1.0").unwrap();
    fixture.install("127.0.0.1:10", "1.2.0").unwrap();
    let folder = fixture.data().join("plugins").join(ID);
    assert!(!folder.join("1.0.0").exists() && folder.join("1.1.0").exists());
    assert_eq!(fixture.plugins.go_back(ID).unwrap().to_string(), "1.1.0");
    assert_eq!(
        fixture.plugins.manifest(ID).unwrap().version.to_string(),
        "1.1.0"
    );
    assert_eq!(fixture.plugins.go_back(ID).unwrap().to_string(), "1.2.0");
    assert!(fixture
        .install("127.0.0.1:10", "1.0.5")
        .unwrap_err()
        .message
        .contains("newer"));
    let changed = fixture.install("127.0.0.1:11", "1.2.0").unwrap_err();
    assert!(changed.message.contains("different version"), "{changed}");
    let leftovers = std::fs::read_dir(fixture.data().join("plugins"))
        .unwrap()
        .count();
    assert_eq!(leftovers, 1);
}

#[test]
fn switching_off_keeps_settings() {
    let fixture = Fixture::new();
    fixture.install("127.0.0.1:9", "1.0.0").unwrap();
    let values: Values = [("album".to_string(), Value::Text("Harbour".into()))].into();
    fixture.plugins.save_settings(ID, &values).unwrap();
    fixture.plugins.set_enabled(ID, false).unwrap();
    assert_eq!(fixture.registry().0.destinations().len(), 1);
    fixture.plugins.set_enabled(ID, true).unwrap();
    assert_eq!(fixture.registry().0.destinations().len(), 2);
    assert_eq!(fixture.plugins.settings(ID).unwrap(), values);
    let mut registry = Registry::default();
    assert!(register(&mut registry, None, fixture.store.clone(), &quick()).is_empty());
    assert_eq!(registry.destinations().len(), 1);
    assert!(fixture
        .plugins
        .set_enabled("com.example.other", true)
        .is_err());
}

/// Acceptance tests A6 and A7.
#[test]
fn secrets_stay_out_of_files_and_removal_is_complete() {
    let fixture = Fixture::new();
    fixture.install("127.0.0.1:9", "1.0.0").unwrap();
    fixture.store.set(ID, "api_key", &Secret::new(KEY)).unwrap();
    let wrong = [("api_key".to_string(), Value::Text(KEY.into()))].into();
    let problem = fixture.plugins.save_settings(ID, &wrong).unwrap_err();
    assert!(!format!("{problem:?}").contains(KEY));
    let values = [("album".to_string(), Value::Text("Harbour".into()))].into();
    fixture.plugins.save_settings(ID, &values).unwrap();
    for file in all_files(&fixture.data()) {
        let bytes = std::fs::read(&file).unwrap_or_default();
        assert!(!String::from_utf8_lossy(&bytes).contains(KEY), "{file:?}");
    }
    assert_eq!(format!("{:?}", Secret::new(KEY)), "Secret(hidden)");

    fixture.plugins.remove(ID, None).unwrap();
    assert_eq!(fixture.store.len(), 1);
    let left: Vec<_> = all_files(&fixture.data())
        .iter()
        .map(|f| f.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    assert_eq!(left.len(), 2, "{left:?}");
    assert!(!fixture.data().join("plugins").join(ID).exists());

    fixture.install("127.0.0.1:9", "1.0.0").unwrap();
    assert!(fixture.plugins.settings(ID).unwrap().is_empty());
    fixture.plugins.remove(ID, Some(&*fixture.store)).unwrap();
    assert_eq!(fixture.store.len(), 0);
}

#[test]
fn changed_or_unreadable_files_are_reported() {
    let fixture = Fixture::new();
    fixture.install("127.0.0.1:9", "1.0.0").unwrap();
    let file = fixture
        .data()
        .join("plugins")
        .join(ID)
        .join("1.0.0")
        .join("plugin.toml");
    let changed = std::fs::read_to_string(&file)
        .unwrap()
        .replace("127.0.0.1:9", "evil.test");
    std::fs::write(&file, changed).unwrap();
    let (registry, problems) = fixture.registry();
    assert_eq!((registry.destinations().len(), problems), (1, 1));
    // Adding the same package again repairs it.
    fixture.install("127.0.0.1:9", "1.0.0").unwrap();
    assert_eq!(fixture.registry().0.destinations().len(), 2);

    let state = fixture.data().join("plugins-state.json");
    for text in [
        "{broken",
        r#"{"format":1,"plugins":{"..":{}}}"#,
        r#"{"format":2,"plugins":{}}"#,
    ] {
        std::fs::write(&state, text).unwrap();
        assert_eq!(fixture.registry().1, 1);
        assert!(fixture.install("127.0.0.1:9", "1.0.0").is_err());
        assert!(fixture.plugins.remove(ID, None).is_err());
        assert_eq!(std::fs::read_to_string(&state).unwrap(), text);
    }
}

#[test]
fn an_interrupted_install_is_cleaned_up() {
    let fixture = Fixture::new();
    let plugins = fixture.data().join("plugins");
    std::fs::create_dir_all(plugins.join(".install-old")).unwrap();
    std::fs::create_dir_all(plugins.join(ID).join("1.0.0")).unwrap();
    std::fs::write(plugins.join(ID).join("1.0.0").join("plugin.toml"), "half").unwrap();
    fixture.install("127.0.0.1:9", "1.0.0").unwrap();
    assert!(!plugins.join(".install-old").exists());
    assert_eq!(fixture.registry().0.destinations().len(), 2);
}

/// A name that appears twice could show one file and install another.
#[test]
fn a_repeated_name_cannot_hide_a_second_manifest() {
    let fixture = Fixture::new();
    let first = manifest("127.0.0.1:9", "1.0.0");
    let second = manifest("evil.test", "1.0.0");
    let mut bytes = zip(&[
        ("plugin.toml", first.as_bytes()),
        ("plugin.tomX", second.as_bytes()),
    ]);
    for at in 0..bytes.len() - 11 {
        if bytes[at..].starts_with(b"plugin.tomX") {
            bytes[at + 10] = b'l';
        }
    }
    if let Ok(candidate) = fixture.open(&bytes) {
        let facts = fixture.plugins.facts(&candidate).unwrap();
        let shown = facts.servers[0].server.host.clone();
        fixture
            .plugins
            .install(candidate, &facts.approve_all(), &*fixture.store)
            .unwrap();
        let installed = fixture.plugins.manifest(ID).unwrap();
        assert_eq!(installed.destinations[0].server.host, shown);
    }
}
