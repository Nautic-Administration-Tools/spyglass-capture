mod promises;
mod video;

use super::{panel_state::Tone, runner::Runner, *};
use crate::{
    backend::Services,
    commands::Available,
    fakes::{self, Copied, FakeClipboard, FakeScreen, FakeStore, FakeText},
    hooks::Extensions,
    selection::Source,
};
use spyglass_core::Rect;
use spyglass_platform::{CaptureOptions, ScreenCapture};
use std::{
    sync::{
        atomic::{AtomicUsize, Ordering},
        Mutex,
    },
    time::{Duration, Instant},
};

struct Bench {
    flow: Flow,
    runner: Runner,
    clipboard: Arc<FakeClipboard>,
    store: Arc<FakeStore>,
    /// Effects for the windows, by name.
    shown: Vec<String>,
    woken: Arc<AtomicUsize>,
}

fn bench(store: FakeStore, change: impl FnOnce(&mut Services)) -> Bench {
    let clipboard = Arc::new(FakeClipboard::default());
    let mut services = Services {
        clipboard: clipboard.clone(),
        ..fakes::services()
    };
    change(&mut services);
    let store = Arc::new(store);
    let extensions = Extensions {
        store: Some(store.clone()),
        ..Extensions::default()
    };
    let woken = Arc::new(AtomicUsize::new(0));
    let count = woken.clone();
    let wake = Arc::new(move || {
        count.fetch_add(1, Ordering::Relaxed);
    });
    let runner = Runner::new(&services, &extensions, wake);
    Bench {
        flow: Flow::new(Behaviour::default()),
        runner,
        clipboard,
        store,
        shown: Vec::new(),
        woken,
    }
}

impl Bench {
    fn send(&mut self, event: Event) {
        for effect in self.flow.handle(event) {
            if let Some(effect) = self.runner.run(effect) {
                let text = format!("{effect:?}");
                self.shown
                    .push(text.split([' ', '(', '{']).next().unwrap().to_owned());
            }
        }
    }
    fn settle(&mut self) {
        let end = Instant::now() + Duration::from_secs(10);
        while self.runner.is_busy() {
            assert!(Instant::now() < end, "still busy");
            for event in self.runner.poll() {
                self.send(event);
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    fn capture(&mut self, command: CommandId) {
        self.send(Event::Run(command));
        self.settle();
        self.send(Event::Chosen(Choice {
            window: None,
            area: Rect::new(10, 10, 50, 40),
            source: Source::Region,
            mode: mode_of(command).unwrap(),
        }));
        self.settle();
    }
    fn panel(&self) -> &PanelState {
        self.flow.panel.as_ref().unwrap()
    }
}

#[test]
fn a_capture_is_saved_copied_and_shown() {
    let mut b = bench(FakeStore::default(), |_| {});
    b.capture(CommandId::CaptureRegion);
    assert_eq!(b.shown, ["ShowOverlay", "HideOverlay"]);
    assert_eq!(b.clipboard.content(), Some(Copied::Image(50, 40)));
    assert_eq!(*b.store.saved.lock().unwrap(), [Rect::new(10, 10, 50, 40)]);
    assert!(b.flow.is_idle() && b.flow.panel_visible);
    let (tone, title, _) = b.panel().status();
    assert_eq!((tone, title.as_str()), (Tone::Good, "Copied and saved"));
    assert!(b.flow.current().unwrap().file.is_some());
    assert!(
        b.woken.load(Ordering::Relaxed) >= 4,
        "every result wakes the main thread"
    );
}

#[test]
fn the_panel_and_clipboard_do_not_wait_for_the_file() {
    let slow = FakeStore {
        delay: Duration::from_millis(300),
        ..FakeStore::default()
    };
    let mut b = bench(slow, |_| {});
    b.send(Event::Run(CommandId::CaptureRegion));
    b.settle();
    let area = Rect::new(0, 0, 9, 9);
    b.send(Event::Chosen(Choice {
        window: None,
        area,
        source: Source::Region,
        mode: Mode::Region,
    }));
    let end = Instant::now() + Duration::from_secs(5);
    while b.clipboard.content().is_none() && Instant::now() < end {
        for event in b.runner.poll() {
            b.send(event);
        }
    }
    assert!(b.flow.panel_visible);
    assert!(b.store.saved.lock().unwrap().is_empty());
    assert_eq!(b.panel().save, Step::Working);
    assert!(
        b.runner.has_important_work(),
        "quitting must wait for the file"
    );
    let Bench { flow, runner, .. } = &mut b;
    assert!(runner.finish(Duration::from_secs(5), |e| flow.handle(e)));
    assert_eq!(b.store.saved.lock().unwrap().len(), 1);
}

#[test]
fn quitting_right_after_the_choice_still_saves() {
    let mut b = bench(FakeStore::default(), |_| {});
    b.send(Event::Run(CommandId::CaptureRegion));
    b.settle();
    let area = Rect::new(0, 0, 9, 9);
    b.send(Event::Chosen(Choice {
        window: None,
        area,
        source: Source::Region,
        mode: Mode::Region,
    }));
    let Bench { flow, runner, .. } = &mut b;
    assert!(runner.finish(Duration::from_secs(5), |e| flow.handle(e)));
    assert_eq!(b.store.saved.lock().unwrap().len(), 1);
}

#[test]
fn a_failed_file_is_reported_and_stays_on_screen() {
    let full = FakeStore {
        error: Mutex::new(Some("The disk is full".into())),
        ..FakeStore::default()
    };
    let mut b = bench(full, |_| {});
    b.capture(CommandId::CaptureRegion);
    let (tone, title, body) = b.panel().status();
    assert_eq!((tone, title.as_str()), (Tone::Bad, "Copied, but not saved"));
    assert!(body.contains("The disk is full"), "{body}");
    assert!(b.panel().stays());
    b.send(Event::PanelClosed);
    assert!(
        b.flow.current().unwrap().image.is_some(),
        "the only copy must stay in memory"
    );
}

#[test]
fn a_failed_clipboard_can_be_tried_again() {
    let mut b = bench(FakeStore::default(), |_| {});
    *b.clipboard.error.lock().unwrap() = Some("Another program uses the clipboard.".into());
    b.capture(CommandId::CaptureRegion);
    let (_, title, body) = b.panel().status();
    assert_eq!(title, "Not copied");
    assert!(body.contains("The capture is saved"), "{body}");
    *b.clipboard.error.lock().unwrap() = None;
    b.send(Event::Run(CommandId::Copy));
    b.settle();
    assert_eq!(b.panel().status().1, "Copied and saved");
}

#[test]
fn closing_frees_the_pixels_and_the_file_brings_them_back() {
    let mut b = bench(FakeStore::default(), |_| {});
    b.capture(CommandId::CaptureRegion);
    b.send(Event::PanelClosed);
    assert!(b.flow.current().unwrap().image.is_none());
    *b.clipboard.content.lock().unwrap() = None;
    b.send(Event::Run(CommandId::ShowPanel));
    assert!(b.flow.panel_visible);
    b.send(Event::Run(CommandId::Copy));
    b.send(Event::Run(CommandId::Pin));
    b.settle();
    assert_eq!(b.clipboard.content(), Some(Copied::Image(50, 40)));
    assert_eq!(b.shown.last().unwrap(), "ShowPin");
}

#[test]
fn text_goes_to_the_clipboard_and_no_file_is_made() {
    let mut b = bench(FakeStore::default(), |_| {});
    b.capture(CommandId::CaptureText);
    let text = "Harbour master: berth 12 is free";
    assert_eq!(b.clipboard.content(), Some(Copied::Text(text.into())));
    assert_eq!(
        b.panel().status(),
        (Tone::Good, "Text copied".into(), text.into())
    );
    let actions = b.panel().actions(Available::ALL);
    assert_eq!(
        actions.iter().map(|c| c.id).collect::<Vec<_>>(),
        [CommandId::Copy]
    );
    assert!(b.store.saved.lock().unwrap().is_empty());
}

#[test]
fn no_text_leaves_the_clipboard_alone() {
    let mut b = bench(FakeStore::default(), |s| {
        s.text = Some(Arc::new(FakeText("  ".into())))
    });
    b.capture(CommandId::CaptureText);
    assert_eq!(b.panel().status().1, "No text found");
    assert_eq!(b.clipboard.content(), None);
}

#[test]
fn a_failed_capture_says_what_to_do() {
    let screen = FakeScreen {
        error: Some("The screen is locked.".into()),
        ..FakeScreen::default()
    };
    let mut b = bench(FakeStore::default(), |s| s.capture = Arc::new(screen));
    b.send(Event::Run(CommandId::CaptureRegion));
    b.settle();
    let (tone, title, body) = b.panel().status();
    assert_eq!(
        (tone, title.as_str()),
        (Tone::Bad, "The screen could not be captured")
    );
    assert_eq!(
        body,
        "The screen is locked. Press the capture key to try again."
    );
    assert!(b.flow.is_idle() && b.flow.panel_visible);
}

#[test]
fn a_second_key_switches_the_mode() {
    let mut flow = Flow::new(Behaviour::default());
    let first = flow.handle(Event::Run(CommandId::CaptureRegion));
    assert!(matches!(first[..], [Effect::Freeze { settle: false, .. }]));
    assert!(flow.handle(Event::Run(CommandId::CaptureText)).is_empty());
    assert!(matches!(flow.phase, Phase::Freezing(Mode::Text)));
    let mut b = bench(FakeStore::default(), |_| {});
    b.send(Event::Run(CommandId::CaptureRegion));
    b.settle();
    b.send(Event::Run(CommandId::CaptureWindow));
    assert_eq!(b.shown, ["ShowOverlay", "SwitchMode"]);
}

#[test]
fn cancelling_changes_nothing_and_a_visible_panel_leaves_the_screen_first() {
    let mut b = bench(FakeStore::default(), |_| {});
    b.capture(CommandId::CaptureRegion);
    let effects = b.flow.handle(Event::Run(CommandId::CaptureRegion));
    assert!(matches!(effects[..], [Effect::Freeze { settle: true, .. }]));
    assert!(!b.flow.panel_visible);
    b.flow.handle(Event::Cancelled);
    assert!(b.flow.is_idle());
    assert_eq!(b.store.saved.lock().unwrap().len(), 1);
}

#[test]
fn without_a_store_nothing_claims_to_be_saved() {
    let mut flow = Flow::new(Behaviour {
        saves: false,
        ..Behaviour::default()
    });
    let capture = work::cut(
        1,
        &Frozen {
            frame: FakeScreen::default().frame,
            monitors: FakeScreen::default().monitors,
            windows: vec![],
        },
        Choice {
            window: None,
            area: Rect::new(0, 0, 5, 5),
            source: Source::Region,
            mode: Mode::Region,
        },
    )
    .unwrap();
    let effects = flow.handle(Event::Cut {
        mode: Mode::Region,
        result: Ok(capture),
    });
    assert!(matches!(effects[..], [Effect::CopyImage(_)]));
    flow.handle(Event::Copied {
        id: 1,
        result: Ok(()),
    });
    assert_eq!(flow.panel.as_ref().unwrap().status().1, "Copied");
    flow.handle(Event::PanelClosed);
    assert!(flow.current().unwrap().image.is_some());
}

#[test]
fn a_rescued_file_is_reported() {
    let away = FakeStore {
        rescued: Some("It is safe in D:/rescue.".into()),
        ..Default::default()
    };
    let mut b = bench(away, |_| {});
    b.capture(CommandId::CaptureRegion);
    let (tone, title, body) = b.panel().status();
    assert_eq!(
        (tone, title.as_str()),
        (Tone::Bad, "Saved in another folder")
    );
    assert!(body.contains("D:/rescue"));
}

#[test]
fn settings_can_turn_off_copying_and_the_panel_but_not_problems() {
    let quiet = Behaviour {
        copies: false,
        shows_panel: false,
        ..Behaviour::default()
    };
    let mut b = bench(FakeStore::default(), |_| {});
    b.flow.behaviour = quiet;
    b.capture(CommandId::CaptureRegion);
    assert_eq!((b.clipboard.content(), b.flow.panel_visible), (None, false));
    assert_eq!(b.panel().status().1, "Saved");
    assert!(
        b.flow.current().unwrap().image.is_none(),
        "nothing stays in memory"
    );

    let full = FakeStore {
        error: Mutex::new(Some("The disk is full".into())),
        ..FakeStore::default()
    };
    let mut b = bench(full, |_| {});
    b.flow.behaviour = quiet;
    b.capture(CommandId::CaptureRegion);
    assert!(b.flow.panel_visible);
}

#[test]
fn the_last_region_is_captured_again_without_the_overlay() {
    let mut b = bench(FakeStore::default(), |_| {});
    // Nothing to repeat: the user chooses, and that becomes the last region.
    b.send(Event::Run(CommandId::CaptureLastRegion));
    b.settle();
    assert_eq!(b.shown, ["ShowOverlay"]);
    b.send(Event::Chosen(Choice {
        window: None,
        area: Rect::new(10, 10, 50, 40),
        source: Source::Region,
        mode: Mode::Region,
    }));
    b.settle();
    let area = Rect::new(10, 10, 50, 40);
    assert_eq!(b.flow.last_region, Some(area));
    b.shown.clear();
    b.send(Event::Run(CommandId::CaptureLastRegion));
    b.settle();
    assert!(b.shown.is_empty(), "{:?}", b.shown);
    assert_eq!(*b.store.saved.lock().unwrap(), [area, area]);
    assert!(b.flow.is_idle() && b.flow.panel_visible);

    // Also from the open overlay, with the picture that is already frozen.
    b.send(Event::Run(CommandId::CaptureRegion));
    b.settle();
    b.send(Event::Run(CommandId::CaptureLastRegion));
    b.settle();
    assert_eq!(b.store.saved.lock().unwrap().len(), 3);

    // On a monitor that is gone: choose a new one.
    b.shown.clear();
    b.flow.last_region = Some(Rect::new(9000, 0, 10, 10));
    b.send(Event::Run(CommandId::CaptureLastRegion));
    b.settle();
    assert_eq!(b.shown, ["ShowOverlay"]);
}

#[test]
fn all_screens_are_one_picture_and_do_not_replace_the_last_region() {
    let mut b = bench(FakeStore::default(), |_| {});
    b.send(Event::Run(CommandId::CaptureAllScreens));
    b.settle();
    let whole = FakeScreen::default().frame.area;
    assert_eq!(*b.store.saved.lock().unwrap(), [whole]);
    assert_eq!(b.flow.last_region, None);
    assert!(b.shown.is_empty());
}

#[test]
fn a_failed_freeze_without_overlay_is_explained() {
    let mut b = bench(FakeStore::default(), |s| {
        s.capture = Arc::new(FakeScreen {
            error: Some("The screen is locked".into()),
            ..FakeScreen::default()
        });
    });
    b.send(Event::Run(CommandId::CaptureAllScreens));
    b.settle();
    assert!(b.flow.is_idle() && b.flow.panel_visible);
}

#[test]
fn a_delayed_capture_counts_down_and_can_be_cancelled() {
    let mut b = bench(FakeStore::default(), |_| {});
    b.send(Event::Run(CommandId::CaptureDelayed));
    assert!(!b.flow.is_idle() && !b.runner.is_busy());
    b.send(Event::Cancelled);
    assert!(b.flow.is_idle());
    // The same command again cancels too.
    b.send(Event::Run(CommandId::CaptureDelayed));
    b.send(Event::Run(CommandId::CaptureDelayed));
    assert!(b.flow.is_idle());
    // A timer that was already on its way starts nothing.
    b.send(Event::CountedDown);
    assert!(b.flow.is_idle() && !b.runner.is_busy());
    b.shown.clear();

    b.send(Event::Run(CommandId::CaptureDelayed));
    let effects = b.flow.handle(Event::CountedDown);
    let [Effect::StopCountdown, freeze @ Effect::Freeze { settle: true, .. }] = &effects[..] else {
        panic!("{effects:?}");
    };
    b.runner.run(freeze.clone());
    b.settle();
    assert_eq!(b.shown, ["StartCountdown", "ShowOverlay"]);

    // From the open overlay, and then another capture instead of waiting.
    b.shown.clear();
    b.send(Event::Run(CommandId::CaptureDelayed));
    b.send(Event::Run(CommandId::CaptureAllScreens));
    b.settle();
    assert_eq!(b.shown, ["HideOverlay", "StartCountdown", "StopCountdown"]);
    assert_eq!(b.store.saved.lock().unwrap().len(), 1);
}

#[test]
fn a_picture_from_before_the_countdown_is_not_used() {
    let mut b = bench(FakeStore::default(), |_| {});
    b.send(Event::Run(CommandId::CaptureRegion));
    b.send(Event::Run(CommandId::CaptureDelayed));
    b.settle();
    assert!(matches!(b.flow.phase, Phase::Counting));
    assert_eq!(b.shown, ["StartCountdown"]);
}

fn full() -> FakeStore {
    FakeStore {
        error: Mutex::new(Some("The disk is full".into())),
        ..FakeStore::default()
    }
}

#[test]
fn a_capture_that_could_not_be_saved_is_saved_with_the_next_one() {
    let mut b = bench(full(), |_| {});
    b.capture(CommandId::CaptureRegion);
    b.capture(CommandId::CaptureRegion);
    assert!(b.store.saved.lock().unwrap().is_empty());
    // The newest result stays in the panel, not a message about a capture that failed before.
    assert_eq!(b.panel().status().1, "Copied, but not saved");
    assert!(b.flow.has_unsaved());

    // Two captures right after each other must not save the earlier ones twice.
    assert_eq!(b.flow.save_again().len(), 2);
    assert!(b.flow.save_again().is_empty());
    for id in [1, 2] {
        let result = Err("The disk is full".into());
        b.send(Event::Saved { id, result });
    }

    // The user made room.
    *b.store.error.lock().unwrap() = None;
    b.capture(CommandId::CaptureRegion);
    assert_eq!(b.store.saved.lock().unwrap().len(), 3);
    assert_eq!(b.panel().status().1, "Copied and saved");
    assert!(!b.flow.has_unsaved());
}

#[test]
fn quitting_with_an_unsaved_capture_asks_once() {
    let mut b = bench(full(), |_| {});
    assert!(b.flow.may_quit().is_ok());
    b.capture(CommandId::CaptureRegion);
    b.send(Event::PanelClosed);
    let again = b.flow.may_quit().unwrap_err();
    assert!(matches!(again[..], [Effect::Save(_)]), "{again:?}");
    assert!(b.flow.panel_visible && b.panel().stays());
    let (_, title, body) = b.panel().status();
    assert_eq!(title, "Not saved");
    assert!(body.contains("Save as") && body.contains("quit"), "{body}");
    let actions = b.panel().actions(Available::ALL);
    assert!(actions.iter().any(|c| c.id == CommandId::SaveAs));
    assert!(b.flow.may_quit().is_ok(), "the user decides");

    // Saved by hand: nothing to warn about.
    let id = b.flow.current().unwrap().id;
    b.send(Event::SavedAs {
        id,
        result: Ok(Some("D:/berth.png".into())),
    });
    assert!(!b.flow.has_unsaved());
}

#[test]
fn a_black_screen_is_explained_and_not_saved() {
    for command in [CommandId::CaptureAllScreens, CommandId::CaptureRegion] {
        let mut screen = FakeScreen::default();
        for p in screen.frame.image.pixels_mut().as_chunks_mut().0 {
            *p = [0, 0, 0, 255];
        }
        let mut b = bench(FakeStore::default(), |s| s.capture = Arc::new(screen));
        b.send(Event::Run(command));
        b.settle();
        assert!(b.store.saved.lock().unwrap().is_empty() && b.shown.is_empty());
        assert_eq!(b.clipboard.content(), None);
        let (_, title, body) = b.panel().status();
        assert_eq!(title, "The screen could not be captured");
        assert!(body.contains("locked"), "{body}");
    }
}

/// A monitor goes away or comes back while the screen is copied.
#[test]
fn a_change_of_screens_during_the_copy_is_copied_again() {
    struct Changing {
        calls: AtomicUsize,
        settles: bool,
    }
    impl ScreenCapture for Changing {
        fn monitors(&self) -> anyhow::Result<Vec<Monitor>> {
            Ok(FakeScreen::default().monitors)
        }
        fn capture_desktop(&self, _: CaptureOptions) -> anyhow::Result<Frame> {
            let first = self.calls.fetch_add(1, Ordering::Relaxed) == 0;
            let mut frame = FakeScreen::default().frame;
            if first || !self.settles {
                // Without the left monitor.
                let area = Rect::new(0, 0, 320, 180);
                let image = frame.image.crop(Rect::new(160, 0, 320, 180)).unwrap();
                frame = Frame { image, area };
            }
            Ok(frame)
        }
    }
    for settles in [true, false] {
        let screen = Changing {
            calls: AtomicUsize::new(0),
            settles,
        };
        let frozen = work::freeze(&screen, None, false, CaptureOptions::default());
        assert_eq!(frozen.is_ok(), settles);
        if let Ok(frozen) = frozen {
            assert_eq!(frozen.frame.area, FakeScreen::default().frame.area);
        }
    }
}

/// The laptop is away from its dock for a day.
#[test]
fn a_missing_monitor_does_not_change_the_last_region() {
    let mut b = bench(FakeStore::default(), |_| {});
    // The left part lies on a monitor that is gone.
    let area = Rect::new(-400, 10, 500, 40);
    b.flow.last_region = Some(area);
    b.send(Event::Run(CommandId::CaptureLastRegion));
    b.settle();
    assert_eq!(b.shown, ["ShowOverlay"], "a part of it is a surprise");
    assert_eq!(b.flow.last_region, Some(area));
}
