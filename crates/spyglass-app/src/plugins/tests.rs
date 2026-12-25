use crate::{
    page::{Leave, Page},
    settings::SettingsPage,
    testing::{net::Server, views, wants_shots, Stage, World},
};
use spyglass_core::registry::Value;
use std::path::PathBuf;

const ID: &str = "com.example.images";

/// A plugin file is a ZIP archive. `store` writes one without compression.
fn package(world: &World, version: &str, host: &str, more: &str) -> PathBuf {
    let text = format!(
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
[[setting]]
id = "tidy"
type = "toggle"
label = "Tidy file names"
default = true
{more}"#
    );
    let file = world
        .folder
        .path()
        .join(format!("{version}.spyglass-plugin"));
    std::fs::write(&file, store("plugin.toml", text.as_bytes())).unwrap();
    file
}

fn crc(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(!0u32, |crc, byte| {
        (0..8).fold(crc ^ u32::from(*byte), |c, _| {
            (c >> 1) ^ (0xedb8_8320 & (c & 1).wrapping_neg())
        })
    })
}

fn store(name: &str, bytes: &[u8]) -> Vec<u8> {
    let (size, length) = (bytes.len() as u32, name.len() as u16);
    let mut common = Vec::new();
    for field in [20u16, 0, 0, 0, 0x5821] {
        common.extend(field.to_le_bytes());
    }
    for field in [crc(bytes), size, size] {
        common.extend(field.to_le_bytes());
    }
    common.extend(length.to_le_bytes());
    common.extend(0u16.to_le_bytes());
    let mut out = b"PK\x03\x04".to_vec();
    out.extend(&common);
    out.extend(name.as_bytes());
    out.extend(bytes);
    let start = out.len() as u32;
    out.extend(b"PK\x01\x02");
    out.extend(20u16.to_le_bytes());
    out.extend(&common);
    out.extend([0; 10]);
    out.extend(0u32.to_le_bytes());
    out.extend(name.as_bytes());
    let index = out.len() as u32 - start;
    out.extend(b"PK\x05\x06\0\0\0\0\x01\0\x01\0");
    out.extend(index.to_le_bytes());
    out.extend(start.to_le_bytes());
    out.extend([0; 2]);
    out
}

fn page(world: &World) -> Stage {
    let mut stage = world.open(SettingsPage::default());
    stage.click("Plugins");
    stage
}

fn add(stage: &mut Stage, world: &World, file: PathBuf, button: &str) {
    *world.desktop.file.lock().unwrap() = Some(file);
    stage.click("Add from file");
    stage.click(button);
    stage.wait_for("is ready. Nothing was sent.");
}

fn is_offered(world: &World) -> bool {
    let tools = world.services.tools();
    let id = format!("{ID}/upload");
    tools.registry.destination(&id).is_some()
}

#[test]
fn a_plugin_is_added_set_up_updated_taken_back_and_removed() {
    let server = Server::answering("200 OK", "", "x");
    let world = World::new();
    let mut stage = page(&world);
    stage.wait_for("No plugins yet");
    let first = package(&world, "1.0.0", &server.host(), "");
    *world.desktop.file.lock().unwrap() = Some(first.clone());
    stage.click("Add from file");
    stage.wait_for("Add \"Example Images\"?");
    // Exactly what the sharing crate states, and nothing that the author wrote about it.
    let limits = Default::default();
    let candidate = spyglass_share::package::Candidate::open(&first, &limits).unwrap();
    let facts = world.services.plugins.facts(&candidate).unwrap();
    for sentence in facts.sentences() {
        assert!(stage.has(&sentence), "{sentence}");
    }
    stage.click("Cancel");
    assert!(world.services.plugins.list().unwrap().is_empty());
    add(&mut stage, &world, first, "Add");
    assert!(is_offered(&world));

    stage.wait_for("API key");
    stage.type_in("Album", "Harbour");
    stage.type_in("API key", "fictional-key-4711");
    stage.click("Save API key");
    stage.wait_for("Saved in Windows Credential Manager.");
    let plugins = &world.services.plugins;
    stage.until("the album", |_| {
        let values = plugins.settings(ID).unwrap();
        values.get("album") == Some(&Value::Text("Harbour".into()))
    });
    assert_eq!(world.keys.len(), 1);

    let second = package(&world, "1.1.0", &server.host(), "");
    add(&mut stage, &world, second, "Update");
    stage.wait_for("Version 1.1.0");
    stage.click("Go back to version 1.0.0");
    stage.wait_for("is version 1.0.0 again");

    stage.click("Use Example Images");
    stage.wait_for("Example Images is off.");
    assert!(!is_offered(&world));
    stage.click("Use Example Images");
    stage.wait_for("Example Images is on.");
    assert!(is_offered(&world));

    stage.click("Turn all off for now");
    stage.wait_for("Plugins are off for now");
    assert!(!is_offered(&world));
    assert!(plugins.list().unwrap()[0].enabled, "only for this time");
    stage.click("Turn plugins on");
    stage.until("on again", |_| is_offered(&world));

    stage.click("Remove Example Images");
    stage.wait_for("Delete its saved passwords and API keys too");
    stage.click("Remove plugin");
    stage.wait_for("No plugins yet");
    assert_eq!(world.keys.len(), 0);
    assert_eq!(server.connections(), 0, "none of this sends anything");
}

#[test]
fn closing_keeps_the_last_setting() {
    let world = World::new();
    let mut stage = page(&world);
    let file = package(&world, "1.0.0", "127.0.0.1:9", "");
    add(&mut stage, &world, file, "Add");
    stage.click("Tidy file names");
    let (ctx, services) = (stage.h.ctx.clone(), world.services.clone());
    let page: &mut Box<dyn Page> = &mut stage.h.state_mut().page;
    while page.may_close(&ctx, &services) != Leave::Yes {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let values = world.services.plugins.settings(ID).unwrap();
    assert_eq!(values.get("tidy"), Some(&Value::Toggle(false)));
}

fn close(stage: &mut Stage, world: &World) -> Leave {
    let ctx = stage.h.ctx.clone();
    loop {
        match stage.h.state_mut().page.may_close(&ctx, &world.services) {
            Leave::Wait => std::thread::sleep(std::time::Duration::from_millis(5)),
            answer => return answer,
        }
    }
}

/// The program can end with this window, and with it everything that still runs.
#[test]
fn closing_waits_for_a_switch_and_for_a_new_plugin() {
    let world = World::new();
    let mut stage = page(&world);
    let file = package(&world, "1.0.0", "127.0.0.1:9", "");
    *world.desktop.file.lock().unwrap() = Some(file);
    stage.click("Add from file");
    let folder = world.services.paths.data().to_path_buf();
    std::fs::create_dir_all(&folder).unwrap();
    // Another program changes the plugins at this moment.
    let busy = |work: &mut dyn FnMut()| {
        let lock = std::fs::File::create(folder.join("plugins.lock")).unwrap();
        lock.lock().unwrap();
        work();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(150));
            drop(lock);
        });
    };
    busy(&mut || stage.click("Add"));
    assert_eq!(close(&mut stage, &world), Leave::Yes);
    assert_eq!(world.services.plugins.list().unwrap().len(), 1);

    let mut stage = page(&world);
    stage.wait_for("Use Example Images");
    busy(&mut || stage.click("Use Example Images"));
    assert_eq!(close(&mut stage, &world), Leave::Yes);
    assert!(!world.services.plugins.list().unwrap()[0].enabled);
}

/// Version 1.1.0 has no album any more, but the earlier choice is still in the file.
#[test]
fn settings_can_be_changed_after_an_update_took_one_away() {
    let world = World::new();
    let mut stage = page(&world);
    let file = package(&world, "1.0.0", "127.0.0.1:9", "");
    add(&mut stage, &world, file, "Add");
    let plugins = &world.services.plugins;
    let album = [("album".to_owned(), Value::Text("Harbour".into()))];
    plugins.save_settings(ID, &album.into()).unwrap();
    let newer = package(&world, "1.1.0", "127.0.0.1:9", "");
    let bytes = std::fs::read(&newer).unwrap();
    let text = String::from_utf8_lossy(&bytes).into_owned();
    let start = text.find("\nmanifest = 1").unwrap();
    let last = text.rfind("PK\u{1}\u{2}").unwrap();
    let toml = text[start..last].replace("\"album\"", "\"group\"");
    std::fs::write(&newer, store("plugin.toml", toml.as_bytes())).unwrap();
    add(&mut stage, &world, newer, "Update");
    stage.wait_for("Version 1.1.0");
    stage.settle();
    stage.click("Tidy file names");
    stage.until("the setting", |_| {
        plugins.settings(ID).unwrap().get("tidy") == Some(&Value::Toggle(false))
    });
    assert!(!stage.has("That did not work"));
}

/// Turning the plugin off reads the list again, which took the old values back.
#[test]
fn a_setting_survives_a_switch_right_after_it() {
    let world = World::new();
    let mut stage = page(&world);
    let file = package(&world, "1.0.0", "127.0.0.1:9", "");
    add(&mut stage, &world, file, "Add");
    stage.settle();
    // The clock of the window moves 0.05 seconds in each pass, so nothing is written yet.
    use egui_kittest::kittest::Queryable;
    let switch = eframe::egui::accesskit::Role::CheckBox;
    let find = |stage: &Stage, name: &str| {
        stage.h.get_by_role_and_label(switch, name).click();
    };
    find(&stage, "Tidy file names");
    stage.steps(1);
    find(&stage, "Use Example Images");
    stage.steps(1);
    std::thread::sleep(std::time::Duration::from_millis(400));
    stage.steps(1);
    std::thread::sleep(std::time::Duration::from_millis(400));
    stage.settle();
    let plugins = &world.services.plugins;
    stage.until("the setting", |_| {
        plugins.settings(ID).unwrap().get("tidy") == Some(&Value::Toggle(false))
    });
}

/// A list from before the last click showed the switch as it was, so the next click did the
/// opposite of what the user wanted.
#[test]
fn an_older_list_does_not_turn_a_switch_back() {
    use egui_kittest::kittest::{NodeT, Queryable};
    let world = World::new();
    let mut stage = page(&world);
    let file = package(&world, "1.0.0", "127.0.0.1:9", "");
    add(&mut stage, &world, file, "Add");
    stage.settle();
    // The password store is slow, so the list that is read after the first click waits.
    let slow = world.keys.0.lock().unwrap();
    stage.click("Use Example Images");
    stage.wait_for("Example Images is off.");
    stage.settle();
    let lock = world.services.paths.data().join("plugins.lock");
    let lock = std::fs::File::create(lock).unwrap();
    lock.lock().unwrap();
    stage.click("Use Example Images");
    drop(slow);
    stage.settle();
    let switch = eframe::egui::accesskit::Role::CheckBox;
    let node = stage.h.get_by_role_and_label(switch, "Use Example Images");
    let on = Some(eframe::egui::accesskit::Toggled::True);
    assert_eq!(node.accesskit_node().toggled(), on);
    drop(lock);
    stage.wait_for("Example Images is on.");
}

#[test]
fn closing_says_when_a_setting_cannot_be_saved() {
    let world = World::new();
    let mut stage = page(&world);
    let file = package(&world, "1.0.0", "127.0.0.1:9", "");
    add(&mut stage, &world, file, "Add");
    // A file where the folder must be.
    let folder = world.services.paths.data().join("plugin-settings");
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::write(&folder, "x").unwrap();
    stage.click("Tidy file names");
    let (ctx, services) = (stage.h.ctx.clone(), world.services.clone());
    let close = |stage: &mut Stage| loop {
        match stage.h.state_mut().page.may_close(&ctx, &services) {
            Leave::Wait => std::thread::sleep(std::time::Duration::from_millis(5)),
            answer => return answer,
        }
    };
    assert_eq!(close(&mut stage), Leave::No);
    stage.wait_for("The settings could not be saved");
    assert_eq!(close(&mut stage), Leave::Yes, "the user decides");
}

#[derive(Debug)]
struct Dropped(PathBuf);

impl eframe::egui::DroppedFile for Dropped {
    fn path(&self) -> &std::path::Path {
        &self.0
    }
    fn bytes(&self) -> Result<Vec<u8>, String> {
        std::fs::read(&self.0).map_err(|e| e.to_string())
    }
}

#[test]
fn a_file_can_be_dropped_while_the_search_is_in_use() {
    let world = World::new();
    let mut stage = page(&world);
    stage.type_in("Search all settings", "folder");
    let file = package(&world, "1.0.0", "127.0.0.1:9", "");
    stage.h.input_mut().dropped_files = vec![std::sync::Arc::new(Dropped(file))];
    stage.steps(1);
    stage.h.input_mut().dropped_files.clear();
    stage.wait_for("Add \"Example Images\"?");
}

/// Two switches in a row reload everything twice at the same time. The older one must not win.
#[test]
fn the_newest_state_of_the_plugins_is_loaded_last() {
    let world = World::new();
    let mut stage = page(&world);
    let file = package(&world, "1.0.0", "127.0.0.1:9", "");
    add(&mut stage, &world, file, "Add");
    for round in 0..60 {
        let on = round % 2 == 0;
        std::thread::scope(|scope| {
            let services = &world.services;
            scope.spawn(move || {
                std::thread::sleep(std::time::Duration::from_micros(round * 30));
                services.reload_tools();
            });
            services.plugins.set_enabled(ID, on).unwrap();
            services.reload_tools();
        });
        assert_eq!(is_offered(&world), on, "round {round}");
    }
}

#[test]
fn a_changed_plugin_file_is_reported_and_does_not_stop_the_page() {
    let world = World::new();
    let mut stage = page(&world);
    let file = package(&world, "1.0.0", "127.0.0.1:9", "");
    add(&mut stage, &world, file, "Add");
    let installed = world.services.paths.data().join("plugins").join(ID);
    std::fs::write(installed.join("1.0.0").join("plugin.toml"), "x").unwrap();
    world.services.reload_tools();
    let mut stage = page(&world);
    stage.wait_for("were changed or are missing");
    assert!(!is_offered(&world));
    stage.shot("plugins-changed-light");
}

#[test]
fn pictures_of_plugins() {
    if !wants_shots() {
        return;
    }
    for (view, end) in views() {
        let world = World::new();
        let mut stage = world.open_as(SettingsPage::default(), view);
        stage.click("Plugins");
        stage.wait_for("No plugins yet");
        stage.shot(&format!("plugins-empty-{end}"));
        let choice = r#"
[[setting]]
id = "size"
type = "choice"
label = "Largest size"
options = ["As it is", "Large", "Small"]
default = "As it is"
[[setting]]
id = "quality"
type = "slider"
label = "Quality"
min = 1
max = 100
default = 80
"#;
        let file = package(&world, "1.0.0", "api.images.example", "");
        let secure = |file: &PathBuf, more: &str, version: &str| {
            let path = package(&world, version, "api.images.example", more);
            let bytes = std::fs::read(&path).unwrap();
            // The archive must stay correct, so the text is written again.
            let text = String::from_utf8_lossy(&bytes).into_owned();
            let start = text.find("\nmanifest = 1").unwrap();
            let last = text.rfind("PK\u{1}\u{2}").unwrap();
            let toml = text[start..last].replace("http://", "https://");
            std::fs::write(file, store("plugin.toml", toml.as_bytes())).unwrap();
        };
        secure(&file, "", "1.0.0");
        add(&mut stage, &world, file.clone(), "Add");
        secure(&file, choice, "1.1.0");
        *world.desktop.file.lock().unwrap() = Some(file);
        stage.click("Add from file");
        stage.wait_for("Update \"Example Images\"?");
        stage.shot(&format!("plugins-permission-{end}"));
        stage.click("Update");
        stage.wait_for("Quality");
        stage.settle();
        stage.shot(&format!("plugins-{end}"));
        stage.click("Remove Example Images");
        stage.shot(&format!("plugins-remove-{end}"));
        stage.click("Cancel");
        stage.click("Turn all off for now");
        stage.wait_for("off for now");
        stage.settle();
        stage.shot(&format!("plugins-off-{end}"));
    }
}
