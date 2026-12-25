use super::*;

#[test]
fn the_sound_switches_of_0_2_0_become_a_list() {
    let read = |text: &str| {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("settings.json");
        std::fs::write(&file, text).unwrap();
        Settings::load(&file).unwrap().video_sounds
    };
    use AudioSource::{DefaultMicrophone, DefaultSpeakers};
    assert_eq!(read("{}"), [DefaultSpeakers]);
    assert_eq!(
        read(r#"{"record_system_sound":false,"record_microphone":true}"#),
        [DefaultMicrophone]
    );
    assert_eq!(read(r#"{"record_microphone":true,"video_sounds":[]}"#), []);
}
use std::fs;

fn file(dir: &tempfile::TempDir) -> PathBuf {
    dir.path().join("data").join("settings.json")
}

#[test]
fn settings_survive_a_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let path = file(&dir);
    assert_eq!(Settings::load(&path).unwrap(), Settings::default());
    assert!(!path.exists(), "loading must not write");
    let mut settings = Settings {
        capture_folder: Some(dir.path().join("shots")),
        image_format: ImageFormat::WebP,
        theme: Theme::System,
        default_destination: Some("builtin.folder".into()),
        ..Settings::default()
    };
    settings.keys.region = None;
    settings.advanced.programs.push(RunProgram {
        name: "Viewer".into(),
        ..Default::default()
    });
    settings.save(&path).unwrap();
    settings.save(&path).unwrap();
    assert_eq!(Settings::load(&path).unwrap(), settings);
    assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
}

#[test]
fn a_file_from_an_earlier_version_keeps_its_values() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    fs::write(
        &path,
        "\u{FEFF}{\"theme\":\"Dark\",\"keys\":{\"region\":\"F9\"},\"gone\":1}",
    )
    .unwrap();
    let settings = Settings::load(&path).unwrap();
    assert_eq!(settings.theme, Theme::Dark);
    assert_eq!(settings.keys.region.as_deref(), Some("F9"));
    assert_eq!(settings.keys.window, CaptureKeys::default().window);
    assert_eq!(settings.version, VERSION);
}

#[test]
fn a_truncated_file_is_reported_and_left_intact() {
    let dir = tempfile::tempdir().unwrap();
    let path = file(&dir);
    Settings::default().save(&path).unwrap();
    let whole = fs::read(&path).unwrap();
    for length in [0, 1, whole.len() / 2, whole.len() - 1] {
        fs::write(&path, &whole[..length]).unwrap();
        for error in [
            Settings::load(&path).unwrap_err(),
            Settings::default().save(&path).unwrap_err(),
        ] {
            assert!(
                matches!(error, SettingsError::Unreadable { .. }),
                "{error:?}"
            );
            assert!(error.to_string().contains(&path.display().to_string()));
        }
        assert_eq!(fs::read(&path).unwrap(), &whole[..length]);
    }
    let damaged = fs::read(&path).unwrap();
    let backup = set_aside(&path).unwrap();
    assert_eq!(fs::read(backup).unwrap(), damaged);
    Settings::default().save(&path).unwrap();
}

#[test]
fn a_wrong_value_or_newer_file_is_not_replaced() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    for (text, newer) in [
        (r#"{"theme":"Purple"}"#, false),
        ("[]", false),
        (r#"{"version":999,"theme":{"new":true}}"#, true),
    ] {
        fs::write(&path, text).unwrap();
        let error = Settings::default().save(&path).unwrap_err();
        assert_eq!(
            matches!(error, SettingsError::Newer { .. }),
            newer,
            "{text}: {error:?}"
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), text);
    }
}

#[test]
fn numbers_are_kept_in_range() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    fs::write(
        &path,
        r#"{"advanced":{"jpeg_quality":0,"delay_seconds":200}}"#,
    )
    .unwrap();
    let advanced = Settings::load(&path).unwrap().advanced;
    assert_eq!((advanced.jpeg_quality, advanced.delay_seconds), (1, 60));
}

#[test]
fn shared_keys_are_found() {
    let mut keys = CaptureKeys::default();
    assert!(keys.conflicts().is_empty());
    keys.text = Some("shift + printscreen".into());
    keys.delayed = Some(String::new());
    assert_eq!(
        keys.conflicts(),
        [(CaptureMode::LastRegion, CaptureMode::Text)]
    );
    keys.window = Some("Ctrl+Alt+4".into());
    keys.screen = Some("Alt+Ctrl+4".into());
    assert_eq!(keys.conflicts().len(), 2);
}

#[test]
fn a_program_gets_the_file_as_one_argument() {
    let file = Path::new("my shot & more.png");
    let mut run = RunProgram::default();
    assert_eq!(run.arguments_for(file), ["my shot & more.png"]);
    run.arguments = vec!["--in={file}".into(), "-q".into()];
    assert_eq!(run.arguments_for(file), ["--in=my shot & more.png", "-q"]);
}

/// OneDrive or a virus scanner looks at the file.
#[cfg(windows)]
#[test]
fn a_file_held_by_another_program_for_a_moment_is_no_problem() {
    use std::os::windows::fs::OpenOptionsExt;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    let mut settings = Settings {
        show_panel: false,
        ..Settings::default()
    };
    settings.save(&path).unwrap();
    let hold = |ms: u64| {
        let file = fs::OpenOptions::new().read(true).share_mode(0).open(&path);
        let file = file.unwrap();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(ms));
            drop(file);
        })
    };
    let first = hold(120);
    assert_eq!(Settings::load(&path).unwrap(), settings);
    first.join().unwrap();
    settings.include_cursor = true;
    let second = hold(120);
    settings.save(&path).unwrap();
    second.join().unwrap();
    assert_eq!(Settings::load(&path).unwrap(), settings);

    // For longer: an error, and the file stays as it was.
    let third = hold(3_000);
    settings.include_cursor = false;
    assert!(settings.save(&path).is_err());
    third.join().unwrap();
    assert!(Settings::load(&path).unwrap().include_cursor);
}

#[test]
fn the_graphics_card_makes_videos_unless_the_user_turns_it_off() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("settings.json");
    assert!(Settings::default().video_on_graphics_card);
    let off = Settings {
        video_on_graphics_card: false,
        ..Settings::default()
    };
    off.save(&file).unwrap();
    assert!(!Settings::load(&file).unwrap().video_on_graphics_card);
    std::fs::write(&file, "{}").unwrap();
    assert!(Settings::load(&file).unwrap().video_on_graphics_card);
}
