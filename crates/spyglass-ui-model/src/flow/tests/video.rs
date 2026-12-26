//! Countdown, stop, discard, the capture key during a recording, lock and quit.
use super::*;
use crate::flow::panel_state::{Content, PanelAction};
use spyglass_core::{
    audio::AudioSource,
    recording::{Report, Request},
    settings::Settings,
    video::{Camera, Corner, VideoOptions, VideoQuality, VideoSize, WebcamSize},
};
use CommandId::CaptureVideo;

fn choose(flow: &mut Flow) -> Vec<Effect> {
    flow.phase = Phase::Choosing(Arc::new(Frozen {
        frame: FakeScreen::default().frame,
        monitors: FakeScreen::default().monitors,
        windows: Vec::new(),
    }));
    flow.handle(Event::Chosen(Choice {
        window: None,
        area: Rect::new(10, 10, 200, 100),
        source: Source::Window {
            title: "Berth plan".into(),
            app: "quay".into(),
        },
        mode: Mode::Video,
    }))
}

fn recording() -> Flow {
    let mut flow = Flow::new(Behaviour::default());
    choose(&mut flow);
    flow.handle(Event::CountedDown);
    assert!(flow.recording().is_some());
    flow
}

fn saved() -> Event {
    Event::Recorder(Report::Saved {
        path: "a.mp4".into(),
        width: 200,
        height: 100,
        ms: 12_300,
    })
}

fn stops(effects: &[Effect]) -> bool {
    matches!(effects, [Effect::Record(Request::Stop)])
}

#[test]
fn a_choice_counts_down_and_then_records() {
    let mut flow = Flow::new(Behaviour::default());
    let effects = choose(&mut flow);
    assert!(matches!(
        effects[..],
        [
            Effect::HideOverlay,
            Effect::StartCountdown,
            Effect::PrepareRecording(_)
        ]
    ));
    assert_eq!(flow.last_region, None, "a video is not the last picture");
    let Effect::PrepareRecording(target) = effects[2].clone() else {
        panic!("{effects:?}")
    };
    // Nothing is in the way of the recording: the countdown leaves, and the recorder goes on.
    let effects = flow.handle(Event::CountedDown);
    assert!(matches!(
        effects[..],
        [Effect::StopCountdown, Effect::Record(Request::Go)]
    ));
    assert_eq!(target.window_title, "Berth plan");
    assert_eq!(target.area, Rect::new(10, 10, 200, 100));
    // Escape and a second countdown do not end it.
    assert!(flow.handle(Event::Cancelled).is_empty());
    assert!(flow.recording().is_some());
}

#[test]
fn a_countdown_can_be_taken_back_by_button_or_key() {
    for event in [
        Event::Cancelled,
        Event::Run(CaptureVideo),
        Event::Run(CommandId::CaptureRegion),
        Event::Interrupted,
    ] {
        let mut flow = Flow::new(Behaviour::default());
        choose(&mut flow);
        let effects = flow.handle(event);
        assert!(
            matches!(
                effects[..],
                [Effect::Record(Request::Discard), Effect::StopCountdown]
            ),
            "{effects:?}"
        );
        assert!(flow.is_idle());
    }
}

#[test]
fn a_recorder_that_fails_during_the_countdown_ends_it_and_says_why() {
    let failed = Report::Failed {
        message: "No screen".into(),
    };
    for event in [Event::Recorder(failed), Event::RecorderLost { kept: None }] {
        let mut flow = Flow::new(Behaviour::default());
        choose(&mut flow);
        assert!(flow.handle(Event::Recorder(Report::Ready)).is_empty());
        let effects = flow.handle(event);
        assert!(
            matches!(effects[..], [Effect::StopCountdown]),
            "{effects:?}"
        );
        assert!(flow.is_idle() && flow.panel_visible);
        let title = flow.panel.as_ref().unwrap().status().1;
        assert_eq!(title, "The video could not be recorded");
        assert!(flow.handle(Event::CountedDown).len() == 1);
    }
}

#[test]
fn every_capture_key_stops_and_the_video_comes_to_the_panel() {
    for command in [
        CaptureVideo,
        CommandId::CaptureRegion,
        CommandId::CaptureLastRegion,
        CommandId::CaptureAllScreens,
        CommandId::CaptureDelayed,
        CommandId::StopRecording,
    ] {
        let mut flow = recording();
        assert!(stops(&flow.handle(Event::Run(command))), "{command:?}");
        assert!(flow.handle(Event::Run(command)).is_empty(), "asked once");
    }
    let mut flow = recording();
    flow.handle(Event::Recorder(Report::Started {
        notice: Some("Recording without the microphone".into()),
    }));
    assert!(flow.handle(saved()).is_empty());
    assert!(flow.is_idle() && flow.panel_visible && flow.has_result());
    let panel = flow.panel.as_ref().unwrap();
    let (tone, title, body) = panel.status();
    assert_eq!((tone, title.as_str()), (Tone::Good, "Video saved"));
    assert_eq!(body, "0:12. Recording without the microphone.");
    let actions: Vec<_> = panel
        .actions(Available::ALL)
        .iter()
        .map(|c| c.label)
        .collect();
    assert_eq!(actions, ["Edit", "Play", "Show in folder", "Copy"]);
    let _ = PanelAction::Close;

    let file = std::path::PathBuf::from("a.mp4");
    let effects = flow.handle(Event::Run(CommandId::Play));
    assert!(matches!(&effects[..], [Effect::PlayFile(f)] if *f == file));
    let effects = flow.handle(Event::Run(CommandId::ShowInFolder));
    assert!(matches!(&effects[..], [Effect::ShowFile(f)] if *f == file));
    let effects = flow.handle(Event::Run(CommandId::Copy));
    let [Effect::CopyFile { id, .. }] = effects[..] else {
        panic!("{effects:?}")
    };
    flow.handle(Event::Copied { id, result: Ok(()) });
    assert_eq!(flow.panel.as_ref().unwrap().status().1, "Video copied");
    assert!(flow.current().is_none(), "nothing to edit or share");
    assert!(flow.handle(Event::Run(CommandId::Edit)).is_empty());
}

#[test]
fn pause_resume_and_discard_that_asks_again() {
    let mut flow = recording();
    let bar = |flow: &mut Flow, action| flow.handle(Event::Bar(action));
    assert!(matches!(
        bar(&mut flow, BarAction::Pause)[..],
        [Effect::Record(Request::Pause)]
    ));
    assert!(flow.recording().unwrap().paused);
    assert!(matches!(
        bar(&mut flow, BarAction::Resume)[..],
        [Effect::Record(Request::Resume)]
    ));
    assert!(bar(&mut flow, BarAction::ReallyDiscard).is_empty());
    assert!(bar(&mut flow, BarAction::Discard).is_empty());
    assert!(flow.recording().unwrap().asking_discard);
    bar(&mut flow, BarAction::KeepRecording);
    assert!(!flow.recording().unwrap().asking_discard);
    bar(&mut flow, BarAction::Discard);
    assert!(matches!(
        bar(&mut flow, BarAction::ReallyDiscard)[..],
        [Effect::Record(Request::Discard)]
    ));
    assert!(bar(&mut flow, BarAction::Stop).is_empty());
    flow.handle(Event::Recorder(Report::Discarded));
    assert!(flow.is_idle() && flow.panel.is_none());
}

#[test]
fn lock_quit_and_a_lost_recorder() {
    assert!(stops(&recording().handle(Event::Interrupted)));

    let mut flow = recording();
    assert!(stops(&flow.stop_to_quit().unwrap()));
    assert!(matches!(flow.handle(saved())[..], [Effect::QuitNow]));
    assert!(flow.stop_to_quit().is_none());

    let mut flow = recording();
    flow.handle(Event::RecorderLost { kept: None });
    assert!(flow.is_idle());
    let status = flow.panel.as_ref().unwrap().status();
    assert_eq!(status.1, "The recording stopped unexpectedly");

    let mut flow = recording();
    flow.handle(Event::RecorderLost {
        kept: Some("a.mp4".into()),
    });
    let panel = flow.panel.as_ref().unwrap();
    assert!(matches!(&panel.content, Content::Video(v) if v.early));
    assert!(panel.stays());

    let mut flow = recording();
    let message = "No H.264 encoder".into();
    flow.handle(Event::Recorder(Report::Failed { message }));
    assert!(flow.is_idle());
    assert!(flow.panel.as_ref().unwrap().status().2.contains("H.264"));
}

#[test]
fn a_choice_across_two_screens_records_the_larger_part() {
    let mut flow = Flow::new(Behaviour::default());
    let mut monitors = FakeScreen::default().monitors;
    let mut second = monitors[0].clone();
    monitors[0].area = Rect::new(0, 0, 100, 100);
    second.area = Rect::new(100, 0, 100, 100);
    monitors.push(second);
    flow.phase = Phase::Choosing(Arc::new(Frozen {
        frame: FakeScreen::default().frame,
        monitors,
        windows: Vec::new(),
    }));
    let effects = flow.handle(Event::Chosen(Choice {
        window: None,
        area: Rect::new(80, 10, 100, 50),
        source: Source::Region,
        mode: Mode::Video,
    }));
    assert!(matches!(
        &effects[2],
        Effect::PrepareRecording(t) if t.area == Rect::new(100, 10, 80, 50)
    ));
}

fn camera(id: &str) -> Camera {
    Camera {
        id: id.into(),
        name: format!("Camera {id}"),
    }
}

/// The window before a video, with these remembered settings.
fn setting_up(change: impl FnOnce(&mut Settings)) -> Flow {
    let mut settings = Settings::default();
    change(&mut settings);
    let mut flow = Flow::new(Behaviour::default());
    flow.video = VideoChoices::from(&settings);
    let effects = choose(&mut flow);
    assert!(
        matches!(effects[..], [Effect::HideOverlay, Effect::ListCameras]),
        "nothing is prepared yet: {effects:?}"
    );
    flow
}

fn press(flow: &mut Flow, action: SetupAction) -> Vec<Effect> {
    flow.handle(Event::Setup(action))
}

fn options(flow: &Flow) -> VideoOptions {
    flow.video_setup().unwrap().choices.options.clone()
}

#[test]
fn record_remembers_the_choices_and_only_then_prepares() {
    let mut flow = setting_up(|_| {});
    flow.handle(Event::Cameras(vec![camera("a"), camera("b")]));
    for action in [
        SetupAction::Sound(1),
        SetupAction::Webcam,
        SetupAction::NextCamera,
        SetupAction::Corner(Corner::TopLeft),
        SetupAction::WebcamSize(WebcamSize::Large),
        SetupAction::Quality(VideoQuality::High),
        SetupAction::FrameRate(60),
        SetupAction::Size(VideoSize::P720),
        SetupAction::Cursor,
        SetupAction::Countdown(5),
    ] {
        assert!(press(&mut flow, action).is_empty(), "{action:?}");
    }
    let effects = press(&mut flow, SetupAction::Record);
    let [Effect::RememberVideo(choices), Effect::StartCountdown, Effect::PrepareRecording(_)] =
        &effects[..]
    else {
        panic!("{effects:?}")
    };
    let mut settings = Settings::default();
    choices.apply(&mut settings);
    assert_eq!(
        settings.video_sounds,
        [AudioSource::DefaultSpeakers, AudioSource::DefaultMicrophone]
    );
    let video = &settings.video;
    assert_eq!(
        (video.webcam.on, video.webcam.camera.as_deref()),
        (true, Some("b"))
    );
    assert_eq!(
        (video.webcam.corner, video.webcam.size),
        (Corner::TopLeft, WebcamSize::Large)
    );
    assert_eq!(
        (video.quality, video.frame_rate, video.size, video.cursor),
        (VideoQuality::High, 60, VideoSize::P720, false)
    );
    assert_eq!(settings.video_countdown, 5);
    assert!(settings.video_ask_first);
    assert_eq!(flow.video, *choices, "kept for the next video");
}

#[test]
fn cancel_the_keys_and_a_changed_screen_change_nothing() {
    for event in [
        Event::Cancelled,
        Event::Setup(SetupAction::Cancel),
        Event::Run(CaptureVideo),
        Event::Run(CommandId::CaptureRegion),
        Event::Run(CommandId::CaptureDelayed),
        Event::Run(CommandId::CaptureAllScreens),
        Event::Run(CommandId::StopRecording),
        Event::Interrupted,
    ] {
        let mut flow = setting_up(|_| {});
        let before = flow.video.clone();
        press(&mut flow, SetupAction::Quality(VideoQuality::Small));
        assert!(flow.handle(event).is_empty());
        assert!(flow.is_idle() && flow.video_setup().is_none());
        assert_eq!(flow.video, before);
        assert!(press(&mut flow, SetupAction::Record).is_empty());
    }
}

#[test]
fn the_webcam_needs_a_camera() {
    let mut flow = setting_up(|_| {});
    let note = |f: &Flow| f.video_setup().unwrap().webcam_note();
    assert_eq!(note(&flow), Some("Looking for cameras..."));
    press(&mut flow, SetupAction::Webcam);
    assert!(!options(&flow).webcam.on, "off unless there is one");
    flow.handle(Event::Cameras(Vec::new()));
    assert_eq!(note(&flow), Some("No webcam found"));
    press(&mut flow, SetupAction::Webcam);
    assert!(!options(&flow).webcam.on);

    let remembered = |s: &mut Settings| {
        s.video.webcam.on = true;
        s.video.webcam.camera = Some("gone".into());
    };
    let mut flow = setting_up(remembered);
    flow.handle(Event::Cameras(vec![camera("a")]));
    assert!(options(&flow).webcam.on);
    assert_eq!(options(&flow).webcam.camera, None);
    assert_eq!(flow.video_setup().unwrap().camera().unwrap().id, "a");

    let mut flow = setting_up(remembered);
    flow.handle(Event::Cameras(Vec::new()));
    assert!(!options(&flow).webcam.on);
}

#[test]
fn other_sources_can_be_left_out() {
    let app = |name: &str| AudioSource::App {
        program: format!("{name}.exe"),
        name: name.into(),
    };
    let mut flow = setting_up(|s| s.video_sounds = vec![app("teams"), app("player")]);
    let kept = |flow: &Flow| {
        let mut settings = Settings::default();
        flow.video_setup().unwrap().choices.apply(&mut settings);
        settings.video_sounds
    };
    assert_eq!(kept(&flow), [app("teams"), app("player")]);
    press(&mut flow, SetupAction::Sound(0));
    assert_eq!(kept(&flow), [app("player")]);
    press(&mut flow, SetupAction::SoundsFrom(0));
    assert_eq!(kept(&flow), []);
    press(&mut flow, SetupAction::SoundsFrom(0));
    assert_eq!(kept(&flow), [app("teams"), app("player")]);
}

#[test]
fn without_a_countdown_the_recording_starts_at_once() {
    let mut flow = Flow::new(Behaviour::default());
    flow.video.countdown = 0;
    let effects = choose(&mut flow);
    assert!(
        matches!(
            effects[..],
            [
                Effect::HideOverlay,
                Effect::PrepareRecording(_),
                Effect::Record(Request::Go)
            ]
        ),
        "{effects:?}"
    );
    assert!(flow.recording().is_some());

    let mut flow = setting_up(|s| s.video_countdown = 0);
    let effects = press(&mut flow, SetupAction::Record);
    assert!(
        matches!(
            effects[..],
            [
                Effect::RememberVideo(_),
                Effect::PrepareRecording(_),
                Effect::Record(Request::Go)
            ]
        ),
        "{effects:?}"
    );
}
