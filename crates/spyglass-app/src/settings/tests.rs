use super::*;
use crate::testing::{views, wants_shots, Stage, World};
use eframe::egui::{Key, Modifiers};
use egui_kittest::kittest::Queryable;
use spyglass_core::{
    settings::Settings,
    video::{VideoQuality, VideoSize},
};
use spyglass_ui_model::{commands::CommandId, hotkeys::Binding};
use std::path::Path;

fn file(world: &World) -> Settings {
    Settings::load(&world.services.paths.settings_file()).unwrap()
}

fn saved(stage: &mut Stage, world: &World, what: &str, done: impl Fn(&Settings) -> bool) {
    stage.until(what, |_| done(&file(world)));
}

#[test]
fn a_change_is_saved_at_once_and_the_resident_hears_of_it() {
    let world = World::new();
    let mut stage = world.open(SettingsPage::default());
    stage.click("Theme: Dark");
    saved(&mut stage, &world, "the theme", |s| s.theme == Theme::Dark);
    stage.click("Include the mouse pointer");
    saved(&mut stage, &world, "the pointer", |s| s.include_cursor);
    stage.until("the message", |_| {
        let asked = world.asked.lock().unwrap();
        asked
            .iter()
            .filter(|q| **q == Question::ReloadSettings)
            .count()
            == 2
    });
    assert!(stage.has("Changes are saved at once."));
}

#[test]
fn the_page_is_short_and_advanced_only_shows_more() {
    let world = World::new();
    let mut stage = world.open(SettingsPage::default());
    stage.steps(3);
    let before = file(&world);
    let labels = |stage: &Stage| {
        let offered = catalogue().iter().filter(|i| is_offered(i));
        offered.filter(|i| stage.has(i.label)).count()
    };
    let basic = labels(&stage);
    assert!((8..=13).contains(&basic), "{basic} settings");
    assert!(!stage.has("JPEG quality"));
    stage.click("Advanced: show more settings");
    assert!(stage.has("JPEG quality"));
    assert!(labels(&stage) > basic);
    stage.settle();
    assert_eq!(file(&world), before);
}

#[test]
fn the_tip_link_opens_the_ko_fi_page() {
    let world = World::new();
    let mut stage = world.open(SettingsPage::default());
    stage.click("Leave a tip on Ko-fi");
    let opened = world.desktop.opened.lock().unwrap().clone();
    assert_eq!(opened, [std::path::PathBuf::from(TIPS)]);
}

#[test]
fn older_captures_are_read_on_request_and_only_on_this_computer() {
    use spyglass_core::ai::{Asked, State};
    let world = World::new();
    let folder = world.folder.path().join("captures");
    std::fs::create_dir_all(folder.join("2026")).unwrap();
    for name in ["2026/a.png", "b.mp4", "c.recording-1.mp4", "d.txt"] {
        std::fs::write(folder.join(name), b"x").unwrap();
    }
    let mut stage = world.open(SettingsPage::default());
    stage.click("Text and AI");
    assert!(!stage.has("Read the captures I already have"));
    stage.click("Read new captures by themselves: Get the text");
    stage.click("Read the captures I already have");
    stage.wait_for("1 file is waiting. It is read in the background.");
    let jobs = crate::ai::queue(&world.services).list(State::Waiting);
    assert_eq!(jobs.len(), 1);
    let work = &jobs[0].work;
    assert!(work.file.ends_with("a.png"));
    assert_eq!((work.asked, work.online), (Asked::Automatic, Some(false)));
}

#[test]
fn the_header_is_one_row_in_every_window() {
    let world = World::new();
    for (view, name) in views() {
        let stage = world.open_as(SettingsPage::default(), view);
        let place = |label: &str| stage.h.get_by_label(label).rect();
        let (word, tab) = (place("Advanced"), place("Settings"));
        assert!(word.height() < 24.0, "{name}: {word:?}");
        assert!(tab.y_range().contains(word.center().y), "{name}: {word:?}");
    }
}

#[test]
fn everyday_words_find_every_offered_setting() {
    let world = World::new();
    for item in catalogue().iter().filter(|item| is_offered(item)) {
        let mut stage = world.open(SettingsPage::default());
        stage.steps(1);
        stage.type_in("Search all settings", item.synonyms[0]);
        assert!(
            stage.has(item.label),
            "{} by {}",
            item.label,
            item.synonyms[0]
        );
    }
    let mut stage = world.open(SettingsPage::default());
    stage.steps(1);
    stage.type_in("Search all settings", "sxcu");
    stage.click("Show the plugins");
    stage.wait_for("No plugins yet");
    stage.type_in("Search all settings", "zebra");
    assert!(stage.has("Nothing found for"));
}

/// Settings that no program uses stay hidden until one does.
#[test]
fn what_does_nothing_yet_is_not_offered() {
    for id in NOT_YET {
        assert!(catalogue().iter().any(|i| i.id == *id), "{id} is unknown");
    }
}

#[test]
fn a_key_is_recorded_and_a_conflict_is_explained() {
    let world = World::new();
    let mut stage = world.open(SettingsPage::default());
    stage.click("Change the key for Capture an area, now Print Screen");
    stage.key(Modifiers::NONE, Key::A);
    assert!(stage.has("You need A for typing."));
    stage.key(Modifiers::CTRL | Modifiers::SHIFT, Key::Num4);
    saved(&mut stage, &world, "the key", |s| {
        s.keys.region.as_deref() == Some("Ctrl+Shift+4")
    });
    // Another capture has this one.
    stage.click("Change the key for Capture a window, now Alt + Print Screen");
    stage.key(Modifiers::CTRL | Modifiers::SHIFT, Key::Num4);
    assert!(stage.has("Ctrl + Shift + 4 is already the key for “Capture an area”."));
    assert_eq!(file(&world).keys.window.as_deref(), Some("Alt+PrintScreen"));
    stage.click("Use it here instead");
    saved(&mut stage, &world, "the exchange", |s| {
        s.keys.region.is_none() && s.keys.window.as_deref() == Some("Ctrl+Shift+4")
    });
    // Windows does not pass Print Screen on, so there is a list.
    stage.click("Change the key for Capture an area, now No key");
    // Also without a mouse.
    stage.key(Modifiers::NONE, Key::Tab);
    stage.key(Modifiers::NONE, Key::Enter);
    stage.click("Print Screen");
    saved(&mut stage, &world, "the listed key", |s| {
        s.keys.region.as_deref() == Some("PrintScreen")
    });
    stage.click("Remove the key for Capture an area");
    saved(&mut stage, &world, "no key", |s| s.keys.region.is_none());
    stage.click("Change the key for Capture an area, now No key");
    stage.key(Modifiers::NONE, Key::Escape);
    assert!(stage.has("Change the key for Capture an area, now No key"));
}

fn taken() -> Status {
    let keys = "PrintScreen";
    Status {
        keys: vec![Binding {
            command: CommandId::CaptureRegion,
            keys: keys.into(),
            problem: Some(format!("{keys} is already used by another program")),
        }],
        ..Status::default()
    }
}

/// It may be used, but the user hears what it does already.
#[test]
fn a_well_known_shortcut_is_named_as_soon_as_it_is_chosen() {
    let world = World::new();
    let mut stage = world.open(SettingsPage::default());
    stage.click("Change the key for Capture an area, now Print Screen");
    stage.key(Modifiers::CTRL, Key::W);
    assert!(stage.has("Most programs use Ctrl + W to close a tab."));
    saved(&mut stage, &world, "the key", |s| {
        s.keys.region.as_deref() == Some("Ctrl+W")
    });
}

#[test]
fn a_key_of_another_program_is_named() {
    let world = World::with(taken(), |_| {});
    let mut stage = world.open(SettingsPage::default());
    stage.wait_for("Print Screen is already used by another program. Choose another key.");
}

fn broken() -> World {
    World::with(Status::default(), |paths| {
        std::fs::create_dir_all(paths.data()).unwrap();
        std::fs::write(paths.settings_file(), "{ \"theme\": \"Dark\", ").unwrap();
    })
}

#[test]
fn an_unreadable_file_is_kept_when_the_user_starts_fresh() {
    let world = broken();
    let path = world.services.paths.settings_file();
    let mut stage = world.open(SettingsPage::default());
    stage.wait_for("Your settings cannot be read");
    stage.click("Theme: Dark");
    stage.settle();
    assert!(Settings::load(&path).is_err(), "it was changed");
    stage.click("Keep the old file and start fresh");
    stage.wait_for("You have new settings");
    let old = std::fs::read_to_string(path.with_file_name("settings.unreadable.json"));
    assert!(old.unwrap().contains("Dark"));
    stage.click("Theme: Dark");
    stage.until("saving", |_| {
        Settings::load(&path).is_ok_and(|s| s.theme == Theme::Dark)
    });
}

#[test]
fn closing_waits_for_the_last_change() {
    let world = World::new();
    let mut stage = world.open(SettingsPage::default());
    stage.steps(3);
    stage.click("Picture type: JPEG");
    let (ctx, services) = (stage.h.ctx.clone(), world.services.clone());
    let page = &mut stage.h.state_mut().page;
    while page.may_close(&ctx, &services) != Leave::Yes {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let format = file(&world).image_format;
    assert_eq!(format, spyglass_core::settings::ImageFormat::Jpeg);
}

#[test]
fn the_choices_for_videos_are_saved() {
    let world = World::new();
    let advanced = SettingsPage {
        advanced: true,
        ..SettingsPage::default()
    };
    let tall = crate::testing::View {
        size: Some(vec2(720.0, 2000.0)),
        ..views()[0].0
    };
    let mut stage = world.open_as(advanced, tall);
    stage.settle();
    for (label, done) in [
        (
            "Ask before each video",
            (|s: &Settings| !s.video_ask_first) as fn(&Settings) -> bool,
        ),
        ("Webcam in videos", |s| s.video.webcam.on),
        ("Video quality: High", |s| {
            s.video.quality == VideoQuality::High
        }),
        ("Video frame rate: 60", |s| s.video.frame_rate == 60),
        ("Largest video size: 720p", |s| {
            s.video.size == VideoSize::P720
        }),
        ("Mouse pointer in videos", |s| !s.video.cursor),
    ] {
        stage.click(label);
        saved(&mut stage, &world, label, done);
    }
    assert!(stage.has("Countdown before a video"));
}

#[test]
fn a_chosen_folder_is_used() {
    let world = World::new();
    let folder = world.folder.path().join("elsewhere");
    *world.desktop.folder.lock().unwrap() = Some(folder.clone());
    let mut stage = world.open(SettingsPage::default());
    stage.click("Choose folder");
    saved(&mut stage, &world, "the folder", |s| {
        s.capture_folder.as_deref() == Some(Path::new(&folder))
    });
    stage.click("Use the standard folder");
    saved(&mut stage, &world, "the standard", |s| {
        s.capture_folder.is_none()
    });
}

#[test]
fn pictures_of_the_settings() {
    if !wants_shots() {
        return;
    }
    for (view, end) in views() {
        let world = World::with(taken(), |paths| {
            // A fictional place, because the page shows it.
            let settings = Settings {
                capture_folder: Some("D:\\Harbour office\\Captures".into()),
                ..Settings::default()
            };
            settings.save(&paths.settings_file()).unwrap();
        });
        let dark = end == "dark";
        world.services.settings.change(|s| {
            s.theme = if dark { Theme::Dark } else { Theme::Light };
        });
        let mut stage = world.open_as(SettingsPage::default(), view);
        stage.settle();
        stage.shot(&format!("settings-{end}"));
        stage.click("Change the key for Capture a window, now Alt + Print Screen");
        stage.shot(&format!("settings-key-{end}"));
        stage.key(Modifiers::NONE, Key::PrintScreen);
        stage.shot(&format!("settings-conflict-{end}"));
        stage.click("Keep it as it was");
        stage.type_in("Search all settings", "jpg");
        stage.settle();
        stage.shot(&format!("settings-search-{end}"));
        let mut stage = world.open_as(
            SettingsPage {
                advanced: true,
                text: "file".into(),
                ..SettingsPage::default()
            },
            view,
        );
        stage.settle();
        stage.shot(&format!("settings-names-{end}"));
        let tall = crate::testing::View {
            size: Some(vec2(720.0, 1500.0)),
            ..view
        };
        let advanced = SettingsPage {
            advanced: true,
            ..SettingsPage::default()
        };
        let mut stage = world.open_as(advanced, tall);
        stage.settle();
        stage.shot(&format!("settings-advanced-{end}"));
        let world = broken();
        let mut stage = world.open_as(SettingsPage::default(), view);
        stage.settle();
        stage.shot(&format!("settings-unreadable-{end}"));
    }
}

/// Otherwise the capture keys stay off in the other program, and a press there becomes the new key.
#[test]
fn recording_ends_when_the_user_goes_to_another_program() {
    let world = World::new();
    let mut stage = world.open(SettingsPage::default());
    stage.click("Change the key for Capture a window, now Alt + Print Screen");
    assert!(stage.has("Press the new keys now."));
    let input = stage.h.input_mut();
    let id = input.viewport_id;
    input.viewports.entry(id).or_default().focused = Some(false);
    stage.steps(3);
    assert!(!stage.has("Press the new keys now."));
}

#[test]
fn print_screen_is_recorded_through_the_resident_which_then_gets_its_keys_back() {
    let status = Status {
        recorded: Some("Ctrl+Alt+PrintScreen".into()),
        ..Status::default()
    };
    let world = World::with(status, |_| {});
    let mut stage = world.open(SettingsPage::default());
    stage.steps(2);
    let asked = |world: &World, q: Question| world.asked.lock().unwrap().contains(&q);
    assert!(!asked(&world, Question::PauseKeys));
    stage.click("Change the key for Capture a window, now Alt + Print Screen");
    saved(&mut stage, &world, "the key", |s| {
        s.keys.window.as_deref() == Some("Ctrl+Alt+PrintScreen")
    });
    stage.until("the keys to come back", |_| {
        asked(&world, Question::ResumeKeys)
    });
}

#[test]
fn starting_at_sign_in_comes_first_and_says_when_it_cannot_work() {
    let status = Status {
        start_with_system_problem: Some(
            "Starting at sign-in was switched off in Task Manager. Switch this setting off and on \
             again."
                .into(),
        ),
        ..Status::default()
    };
    let world = World::with(status, |_| {});
    let mut stage = world.open(SettingsPage::default());
    stage.wait_for("switched off in Task Manager");
    stage.settle();
    stage.shot("settings-start-problem");
    let top = |label: &str| stage.h.get_all_by_label(label).next().unwrap().rect().top();
    assert!(top("Start Spyglass when I sign in") < top("Theme"));
    stage.click("Start Spyglass when I sign in");
    saved(&mut stage, &world, "the start", |s| s.start_with_system);
}

#[test]
fn the_lists_of_sources_open_in_place_and_listen_only_then() {
    let world = World::new();
    let mut stage = world.open(SettingsPage::default());
    stage.click("Advanced: show more settings");
    stage.wait_for("Not chosen yet.");
    assert_eq!(world.sounds.room().listening, 0);
    stage.click("Change: Sound in videos");
    stage.wait_for("Headset microphone");
    assert_eq!(world.sounds.room().listening, 1);
    stage.click("My microphone");
    saved(&mut stage, &world, "the microphone", |s| {
        s.video_sounds.len() == 2
    });
    stage.click("Change: Sources of audio recordings");
    stage.click("Teams");
    saved(&mut stage, &world, "teams", |s| s.audio.sources.len() == 1);
    assert_eq!(world.sounds.room().listening, 1, "one list at a time");
    stage.click("Done choosing: Sources of audio recordings");
    stage.until("closed", |_| world.sounds.room().listening == 0);
    stage.click("Change: Sound in videos");
    stage.type_in("Search all settings", "folder");
    stage.until("closed", |_| world.sounds.room().listening == 0);
}

#[test]
fn the_recording_keys_can_be_set_removed_and_clash() {
    let world = World::new();
    let mut stage = world.open(SettingsPage::default());
    stage.click("Advanced: show more settings");
    for (label, at) in [
        ("Record a video", 0),
        ("Record audio", 1),
        ("Start or stop audio at once", 2),
        ("Stop recording", 3),
    ] {
        let change = format!("Change the key for {label}, now ");
        stage.until(label, |s| s.has(&change));
        let name = stage
            .usable()
            .into_iter()
            .find(|name| name.starts_with(&change))
            .unwrap();
        stage.click(&name);
        let key = [Key::F6, Key::F7, Key::F8, Key::F9][at];
        stage.key(Modifiers::CTRL | Modifiers::ALT, key);
        let wanted = format!("Ctrl+Alt+F{}", 6 + at);
        let of = |s: &Settings| {
            let k = &s.keys;
            [&k.video, &k.audio, &k.audio_now, &k.stop_recording][at].clone()
        };
        saved(&mut stage, &world, label, |s| of(s) == Some(wanted.clone()));
        stage.click(&format!("Remove the key for {label}"));
        saved(&mut stage, &world, "no key", |s| of(s).is_none());
    }
    let name = stage
        .usable()
        .into_iter()
        .find(|name| name.starts_with("Change the key for Record audio, now "))
        .unwrap();
    stage.click(&name);
    stage.key(Modifiers::NONE, Key::PrintScreen);
    stage.wait_for("is already the key for");
}

#[test]
fn pictures_of_the_sound_settings() {
    if !wants_shots() {
        return;
    }
    for (view, name) in views().into_iter().take(2) {
        let world = World::new();
        let mut stage = world.open_as(SettingsPage::default(), view);
        stage.settle();
        stage.shot(&format!("settings-general-{name}"));
        stage.click("Advanced: show more settings");
        stage.click("Change: Sound in videos");
        stage.wait_for("Headset microphone");
        stage.settle();
        stage.shot(&format!("settings-sounds-{name}"));
        stage.click("Done choosing: Sound in videos");
        let mut page = SettingsPage::showing(true, None);
        page.show_keys();
        let mut stage = world.open_as(page, view);
        stage.settle();
        stage.shot(&format!("settings-keys-{name}"));
    }
}

#[test]
fn text_and_ai_asks_before_anything_goes_online() {
    let world = World::new();
    world.ai.answers.lock().unwrap().extend([
        (
            "online status".into(),
            r#"{"service":"chatgpt","installed":true,"signed_in":false,"detail":""}"#.into(),
        ),
        ("mcp-setup print".into(), "{\"mcpServers\":{}}".into()),
        ("mcp-setup claude-code".into(), String::new()),
    ]);
    let mut stage = world.open(SettingsPage::default());
    stage.click("Text and AI");
    stage.wait_for("Transcripts");
    crate::ai::samples::pictures(&world, "settings-ai", SettingsPage::default, |s| {
        s.click("Text and AI");
        s.wait_for("Transcripts");
    });
    stage.click("Online service: ChatGPT");
    stage.wait_for("Sound is never sent.");
    stage.shot("settings-ai-consent");
    stage.click("Not now");
    assert!(file(&world).ai.online.service.is_none());
    stage.click("Online service: ChatGPT");
    stage.click("Use ChatGPT");
    saved(&mut stage, &world, "the service", |s| {
        s.ai.online.service.is_some()
    });
    stage.wait_for("You are not signed in yet.");
    stage.shot("settings-ai-chatgpt");

    stage.click("Online service: Claude");
    stage.click("Use Claude");
    stage.type_in("Claude key", "made-up-key");
    stage.settle();
    stage.click("Store the key");
    stage.settle();
    stage.wait_for("Remove the key");
    stage.shot("settings-ai-claude");
    stage.click("Copy the configuration");
    stage.until("copied", |_| world.clipboard.text.lock().unwrap().is_some());
    stage.click("Add to Claude Code");
    stage.wait_for("Start your assistant again");
    stage.shot("settings-ai-assistants");
}

#[test]
fn known_voices_get_another_name_or_are_forgotten() {
    use spyglass_core::ai::{voices::Print, NamedBy, Voice, VoiceStore};
    let world = World::new();
    let store = VoiceStore::new(world.services.paths.ai());
    for (name, values) in [("Robin", [1.0, 0.0]), ("Sam", [0.0, 1.0])] {
        let voice = Voice {
            name: name.into(),
            seconds: 30,
            named_by: NamedBy::User,
            print: Print::new(&values),
        };
        store.learn("r", &voice, true).unwrap();
    }
    let names = || {
        let people = store.read().unwrap().people;
        people.into_iter().map(|p| p.name).collect::<Vec<_>>()
    };
    let mut stage = world.open(SettingsPage::showing(true, None));
    stage.type_in("Search all settings", "voices");
    stage.wait_for("Forget Sam");
    stage.shot("settings-voices");
    stage.click("Rename Sam");
    stage.type_in("New name of Sam", "");
    stage.key(Modifiers::COMMAND, Key::A);
    stage.type_in("New name of Sam", "Kim");
    stage.click("Save name");
    stage.wait_for("Forget Kim");
    assert_eq!(names(), ["Kim", "Robin"]);
    stage.click("Forget Robin");
    stage.until("one voice", |_| names() == ["Kim"]);
    stage.click("Forget all voices");
    assert_eq!(names(), ["Kim"], "asked first");
    stage.click("Forget them");
    stage.until("no voices", |_| names().is_empty());
}
