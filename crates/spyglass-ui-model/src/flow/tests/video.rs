//! Countdown, stop, discard, the capture key during a recording, lock and quit.
use super::*;
use crate::flow::panel_state::{Content, PanelAction};
use spyglass_core::recording::{Report, Request};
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
    assert_eq!(actions, ["Play", "Show in folder", "Copy"]);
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
