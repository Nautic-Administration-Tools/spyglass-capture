//! From a package file to a finished effect, with the real worker.
mod common;
use common::*;
use spyglass_core::{
    job::JobContext,
    registry::{Problem, Registry, Values},
};
use spyglass_plugin_client::{LoadedPlugin, PluginHost};
use spyglass_share::{
    package::{Candidate, PackageLimits, Plugins},
    register_effects, Secret, SecretStore,
};
use std::io::{Cursor, Write};

/// Effects have no secrets here.
struct NoSecrets;
impl SecretStore for NoSecrets {
    fn get(&self, _: &str, _: &str) -> Result<Option<Secret>, Problem> {
        Ok(None)
    }
    fn set(&self, _: &str, _: &str, _: &Secret) -> Result<(), Problem> {
        Ok(())
    }
    fn delete(&self, _: &str, _: &str) -> Result<(), Problem> {
        Ok(())
    }
}

const MANIFEST: &str = r#"
manifest = 1
id = "com.example.colours"
name = "Colours"
version = "1.0.0"
api = "0.1"
publisher = "Example"
wasm = "plugin.wasm"
[[effect]]
id = "invert"
label = "Invert colours"
parallel = true
"#;

fn open(
    folder: &std::path::Path,
    manifest: &str,
    wasm: Option<&[u8]>,
) -> Result<Candidate, Problem> {
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let files = [
        ("plugin.toml", Some(manifest.as_bytes())),
        ("plugin.wasm", wasm),
    ];
    for (name, bytes) in files {
        let Some(bytes) = bytes else { continue };
        let options = zip::write::SimpleFileOptions::default();
        writer.start_file(name, options).unwrap();
        writer.write_all(bytes).unwrap();
    }
    let path = folder.join("test.spyglass-plugin");
    std::fs::write(&path, writer.finish().unwrap().into_inner()).unwrap();
    Candidate::open(&path, &PackageLimits::default())
}

fn registry(plugins: &Plugins, host: &PluginHost) -> (Registry, Vec<LoadedPlugin>, usize) {
    let mut registry = Registry::default();
    let (loaded, problems) = register_effects(&mut registry, plugins, host);
    (registry, loaded, problems.len())
}

#[test]
fn a_package_is_checked_installed_and_used() {
    let folder = tempfile::tempdir().unwrap();
    let plugins = Plugins::new(folder.path().join("data"));
    let host = PluginHost::new(config());
    let bytes = wasm("invert.wat");
    let mut candidate = open(folder.path(), MANIFEST, Some(&bytes)).unwrap();
    let facts = plugins.facts(&candidate).unwrap();
    assert_eq!(facts.effects, ["Invert colours"]);
    assert_eq!(
        facts.sentences(),
        ["Can change the images you use it on. Cannot access the internet or your files"]
    );
    candidate.check_effects(&host).unwrap();
    plugins.install(candidate, &[], &NoSecrets).unwrap();
    host.stop();

    let (all, loaded, problems) = registry(&plugins, &host);
    assert_eq!((all.effects().len(), loaded.len(), problems), (1, 1, 0));
    assert_eq!(host.worker_id(), None, "registering started a worker");
    let effect = all.effect("com.example.colours/invert").unwrap();
    let input = picture(50, 130);
    let run = || effect.apply(&input, &Values::new(), &JobContext::default());
    assert!(run().unwrap() == invert(&input));

    // Another file than the installed one never runs, also when it changes while in use.
    let installed = folder
        .path()
        .join("data/plugins/com.example.colours/1.0.0/plugin.wasm");
    std::fs::write(&installed, wasm("blur.wat")).unwrap();
    let problem = run().unwrap_err();
    assert!(
        problem.message.contains("were changed or are missing"),
        "{problem}"
    );
    assert_eq!(registry(&plugins, &host).2, 1);
    std::fs::write(&installed, &bytes).unwrap();
    run().unwrap();

    plugins.set_enabled("com.example.colours", false).unwrap();
    assert!(registry(&plugins, &host).0.effects().is_empty());
    plugins.remove("com.example.colours", None).unwrap();
    assert!(!installed.exists());
}

#[test]
fn unsuitable_packages_leave_nothing_behind() {
    let folder = tempfile::tempdir().unwrap();
    let plugins = Plugins::new(folder.path().join("data"));
    let host = PluginHost::new(config());
    let good = wasm("invert.wat");
    assert!(open(folder.path(), MANIFEST, None).is_err());
    let later = MANIFEST.replace("\"0.1\"", "\"0.2\"");
    let problem = open(folder.path(), &later, Some(&good)).unwrap_err();
    assert!(problem.message.contains("newer version of Spyglass"));

    // Forgetting the check is not possible.
    let unchecked = open(folder.path(), MANIFEST, Some(&good)).unwrap();
    let problem = plugins.install(unchecked, &[], &NoSecrets).unwrap_err();
    assert!(problem.message.contains("not checked"), "{problem}");

    let foreign = wat::parse_str(r#"(module (import "env" "open" (func)))"#).unwrap();
    let other_effect = MANIFEST.replace("id = \"invert\"", "id = \"sharpen\"");
    for (manifest, wasm, detail) in [
        (MANIFEST, &foreign, "env.open"),
        (&other_effect, &good, "effect_sharpen"),
    ] {
        let mut candidate = open(folder.path(), manifest, Some(wasm)).unwrap();
        let problem = candidate.check_effects(&host).unwrap_err();
        assert!(problem.detail.contains(detail), "{problem:?}");
        assert!(plugins.install(candidate, &[], &NoSecrets).is_err());
    }
    assert!(!folder.path().join("data").exists());
}
