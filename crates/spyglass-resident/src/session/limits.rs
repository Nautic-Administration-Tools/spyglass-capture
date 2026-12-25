//! Systems that limit Spyglass: the user must see only what works, and one way on.
use super::*;
use spyglass_core::paths::Places;
use spyglass_ui_model::{
    commands::{self, Group},
    fakes::{
        self,
        systems::{mac_without_permission, wayland, Answer, PortalKeys, SystemDialog},
    },
    flow::{panel_state::Tone, Phase},
    selection::{Choice, Mode, Source},
};
use CommandId::*;

fn session(folder: &std::path::Path, mut services: Services) -> Session {
    let places = Places {
        forced_data: Some(folder.join("data")),
        forced_captures: Some(folder.join("captures")),
        ..Places::default()
    };
    let wake: Wake = Arc::new(|| {});
    let hotkeys = services.hotkeys.take();
    let mut session = Session::new(Paths::choose(&places).unwrap(), &services, wake.clone());
    session.start_keys(hotkeys, wake);
    session
}

/// Everything that both programs offer, from the one list.
fn offered(s: &Session) -> Vec<CommandId> {
    [Group::Capture, Group::Result]
        .into_iter()
        .flat_map(|g| commands::in_group(g, s.available))
        .map(|c| c.id)
        .collect()
}

/// Takes news until `done`. Gives the names of what the windows must do.
fn until(s: &mut Session, done: impl Fn(&Session) -> bool) -> Vec<String> {
    let end = Instant::now() + Duration::from_secs(20);
    let mut shown = Vec::new();
    while !done(s) {
        assert!(Instant::now() < end, "it never came");
        for task in s.news() {
            let text = format!("{task:?}");
            shown.push(text.split([' ', '{']).next().unwrap().to_owned());
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    shown
}

fn panel(s: &Session) -> (Tone, String, String) {
    s.flow.panel.as_ref().unwrap().status()
}

fn asked(dialog: &SystemDialog, times: u32) -> impl Fn(&Session) -> bool + '_ {
    move |_| dialog.asked() == times
}

#[test]
fn wayland_offers_only_what_it_can_do() {
    let folder = tempfile::tempdir().unwrap();
    let whole = session(folder.path(), wayland(None, false).0);
    assert_eq!(
        offered(&whole),
        [
            CaptureRegion,
            CaptureFullScreen,
            CaptureLastRegion,
            CaptureAllScreens,
            CaptureDelayed,
            Copy,
            Edit,
            Share
        ]
    );
    let picks = session(folder.path(), wayland(None, true).0);
    assert_eq!(
        offered(&picks),
        [CaptureRegion, CaptureDelayed, Copy, Edit, Share]
    );
}

#[test]
fn a_capture_waits_for_the_question_of_the_system_and_the_program_goes_on() {
    let folder = tempfile::tempdir().unwrap();
    let (services, dialog) = wayland(None, false);
    let mut s = session(folder.path(), services);
    s.run(CaptureRegion);
    until(&mut s, asked(&dialog, 1));
    // The question is open. Another press asks nothing more, and the studio still gets answers.
    s.run(CaptureRegion);
    assert!(s.answer(Question::Status).0.available.screen_capture);
    assert!(matches!(s.flow.phase, Phase::Freezing(_)));
    dialog.answer(Answer::Yes);
    let shown = until(&mut s, |s| matches!(s.flow.phase, Phase::Choosing(_)));
    assert_eq!(shown, ["Show(ShowOverlay"]);
    s.handle(Event::Chosen(Choice {
        window: None,
        area: spyglass_core::Rect::new(5, 5, 40, 30),
        source: Source::Region,
        mode: Mode::Region,
    }));
    until(&mut s, |s| {
        s.flow.current().is_some_and(|c| c.file.is_some())
    });
    assert_eq!(dialog.asked(), 1, "one capture is one question");
}

#[test]
fn closing_the_question_is_silent_and_a_refusal_is_explained() {
    let folder = tempfile::tempdir().unwrap();
    for only_picks in [false, true] {
        let (services, dialog) = wayland(None, only_picks);
        let mut s = session(folder.path(), services);
        dialog.answer(Answer::Close);
        s.run(CaptureRegion);
        until(&mut s, |s| s.flow.is_idle());
        assert!(s.flow.panel.is_none(), "the user knows what they did");
        dialog.answer(Answer::No);
        s.run(CaptureRegion);
        until(&mut s, |s| s.flow.is_idle());
        let (tone, title, body) = panel(&s);
        assert_eq!(tone, Tone::Bad);
        assert_eq!(title, "Allow Spyglass to see the screen");
        assert!(body.contains("settings"), "{body}");
        assert_eq!(dialog.asked(), 2);
    }
}

#[test]
fn what_the_user_picks_in_a_window_of_the_system_is_saved_without_an_overlay() {
    let folder = tempfile::tempdir().unwrap();
    let (services, dialog) = wayland(None, true);
    let mut s = session(folder.path(), services);
    // Also a command that the menus hide, such as from the command line.
    for (i, command) in [CaptureRegion, CaptureAllScreens].into_iter().enumerate() {
        s.run(command);
        until(&mut s, asked(&dialog, i as u32 + 1));
        // Not a second window, and no countdown behind it.
        s.run(CaptureRegion);
        assert!(s.run(CaptureDelayed).is_empty());
        dialog.answer(Answer::Yes);
        let shown = until(&mut s, |s| {
            s.flow.is_idle() && !s.runner.is_busy() && s.flow.current().is_some()
        });
        assert!(shown.is_empty(), "{shown:?}");
        let capture = s.flow.current().unwrap();
        assert_eq!(capture.size(), (90, 60));
        assert!(capture.file.as_ref().unwrap().starts_with(folder.path()));
        s.handle(Event::PanelClosed);
    }
}

#[test]
fn the_system_gives_out_the_keys_and_tells_which() {
    let folder = tempfile::tempdir().unwrap();
    let keys = PortalKeys::default();
    let (services, dialog) = wayland(Some(&keys), false);
    let mut s = session(folder.path(), services);
    let offered = keys.offered();
    assert_eq!(offered.len(), 5, "also the actions without a key");
    assert_eq!(offered[0].name, "capture.region");
    let default = Settings::default().keys.region;
    assert_eq!(offered[0].keys, default);

    // The user has not answered yet.
    let status = s.answer(Question::Status).0;
    assert!(status.system_decides_keys && status.keys.is_empty());
    assert_eq!(status.advice, Some(Advice::ChooseKeys));
    s.start_up_message();
    assert_eq!(panel(&s).1, "Choose the capture keys");
    s.panel_action(PanelAction::Fix(KeyFix::ChooseInSystem));
    assert_eq!(keys.dialogs(), 1);
    assert!(!s.flow.panel_visible, "it would cover the dialog");

    keys.assign(&[("capture.region", "Super+Print")]);
    until(&mut s, |s| !s.keys.bindings.is_empty());
    let status = s.answer(Question::Status).0;
    assert_eq!(status.keys[0].keys, "Super+Print");
    assert_eq!((status.advice, status.keys.len()), (None, 1));

    // Recording a key and other settings change nothing: the session takes shortcuts only once.
    s.answer(Question::PauseKeys);
    keys.press("capture.region");
    until(&mut s, asked(&dialog, 1));
    dialog.answer(Answer::Close);
    s.answer(Question::ResumeKeys);
    let mut other = s.settings.clone();
    other.keys.region = Some("Ctrl+Shift+9".into());
    other
        .save(&folder.path().join("data").join("settings.json"))
        .unwrap();
    s.answer(Question::ReloadSettings);
    s.fix_keys(KeyFix::UseSpare);
    assert!(s
        .answer(Question::Status)
        .0
        .note
        .unwrap()
        .contains("decides"));
    assert_eq!(s.keys.bindings[0].keys, "Super+Print");
}

#[test]
fn a_system_without_keys_explains_how_to_make_one() {
    let folder = tempfile::tempdir().unwrap();
    let mut s = session(folder.path(), wayland(None, false).0);
    s.start_up_message();
    assert!(!s.flow.panel_visible, "not at every start of the computer");
    let advice = s.answer(Question::Status).0.advice.unwrap();
    let words = advice.words(&spyglass_platform::NAMES);
    let command = words.body.rsplit("command: ").next().unwrap();
    let name = command.strip_prefix("spyglass ").unwrap();
    assert_eq!(commands::by_name(name).map(|c| c.id), Some(CaptureRegion));
}

#[test]
fn macos_without_permission_leads_to_the_settings_and_then_works() {
    let folder = tempfile::tempdir().unwrap();
    let (services, screen) = mac_without_permission();
    let mut s = session(folder.path(), services);
    s.start_up_message();
    assert_eq!(panel(&s).1, "Allow Spyglass to see the screen");
    s.run(CaptureRegion);
    until(&mut s, |s| s.flow.is_idle());
    let (_, title, body) = panel(&s);
    assert_eq!(title, "Allow Spyglass to see the screen");
    assert!(body.contains("start it again"));
    let status = s.answer(Question::Status).0;
    assert_eq!(status.advice, Some(Advice::AllowCapture));
    s.panel_action(PanelAction::Fix(KeyFix::AllowCapture));
    assert_eq!(screen.requests(), 1);
    assert!(!s.flow.panel_visible);
    screen.allow();
    assert_ne!(
        s.answer(Question::Status).0.advice,
        Some(Advice::AllowCapture)
    );
    s.run(CaptureRegion);
    until(&mut s, |s| matches!(s.flow.phase, Phase::Choosing(_)));
}

#[test]
fn a_system_without_capture_offers_none() {
    struct Nothing;
    impl ScreenCapture for Nothing {
        fn access(&self) -> Access {
            Access::Unavailable
        }
        fn monitors(&self) -> Result<Vec<Monitor>> {
            anyhow::bail!("no")
        }
        fn capture_desktop(
            &self,
            _: spyglass_platform::CaptureOptions,
        ) -> Result<spyglass_platform::Frame> {
            anyhow::bail!("no")
        }
    }
    let folder = tempfile::tempdir().unwrap();
    let services = Services {
        capture: Arc::new(Nothing),
        ..fakes::services()
    };
    let mut s = session(folder.path(), services);
    assert_eq!(commands::in_group(Group::Capture, s.available).count(), 0);
    let status = s.answer(Question::Status).0;
    assert_eq!(status.advice, Some(Advice::NoCapture));
}
