//! What the panel says must be true, and no order of events may cost a capture.
use super::*;
use crate::{flow::panel_state::STILL_SAVING, hooks::SaveAs};
use spyglass_core::{job::JobContext, library::Saved, registry::Problem, Bitmap};
use spyglass_platform::Clipboard;
use std::path::PathBuf;

fn not_copied(flow: &mut Flow) {
    flow.behaviour.copies = false;
}

#[test]
fn a_failed_file_is_not_called_copied_when_copying_is_off() {
    let mut b = bench(full(), |_| {});
    not_copied(&mut b.flow);
    b.capture(CommandId::CaptureRegion);
    let (tone, title, body) = b.panel().status();
    assert_eq!((tone, title.as_str()), (Tone::Bad, "Not saved"));
    assert!(!body.contains("on the clipboard"), "{body}");
}

#[test]
fn saving_by_hand_ends_the_warning_and_a_late_failure_does_not_bring_it_back() {
    let mut b = bench(full(), |_| {});
    b.capture(CommandId::CaptureRegion);
    let id = b.flow.current().unwrap().id;
    b.send(Event::SavedAs {
        id,
        result: Ok(Some("D:/berth.png".into())),
    });
    for _ in 0..2 {
        let (tone, title, _) = b.panel().status();
        assert_eq!((tone, title.as_str()), (Tone::Good, "Saved as berth.png"));
        assert_eq!(b.flow.current().unwrap().file, Some("D:/berth.png".into()));
        // Another attempt was still on its way.
        let result = Err("The disk is full".into());
        b.send(Event::Saved { id, result });
    }
}

#[test]
fn still_saving_is_only_said_while_it_is_true() {
    let mut b = bench(FakeStore::default(), |_| {});
    b.capture(CommandId::CaptureRegion);
    let panel = b.flow.panel.as_mut().unwrap();
    (panel.save, panel.message) = (Step::Working, Some(Ok(STILL_SAVING.into())));
    let id = b.flow.current().unwrap().id;
    let saved = Saved {
        path: "a.png".into(),
        problem: None,
    };
    let result = Ok(saved);
    b.send(Event::Saved { id, result });
    assert_eq!(b.panel().status().1, "Copied and saved");
}

#[test]
fn quitting_warns_again_when_an_older_capture_is_still_only_in_memory() {
    let mut b = bench(full(), |_| {});
    b.capture(CommandId::CaptureRegion);
    b.capture(CommandId::CaptureRegion);
    assert!(b.flow.may_quit().is_err());
    let (_, _, body) = b.panel().status();
    assert!(body.contains("one more"), "{body}");
    let id = b.flow.current().unwrap().id;
    b.send(Event::SavedAs {
        id,
        result: Ok(Some("D:/berth.png".into())),
    });
    assert!(b.flow.may_quit().is_err(), "the first one would be lost");
    assert_ne!(b.flow.current().unwrap().id, id);
    assert!(b.flow.may_quit().is_ok(), "the user decides");
}

/// The warning was about the first capture only.
#[test]
fn a_capture_that_fails_after_the_warning_gets_its_own() {
    let mut b = bench(full(), |_| {});
    b.capture(CommandId::CaptureRegion);
    assert!(b.flow.may_quit().is_err());
    b.capture(CommandId::CaptureRegion);
    assert!(b.flow.may_quit().is_err());
    assert!(b.flow.may_quit().is_ok());
}

#[test]
fn a_second_press_on_save_as_opens_no_second_dialog() {
    struct Asks(AtomicUsize);
    impl SaveAs for Asks {
        fn save_as(&self, _: &Capture, _: &JobContext) -> Result<Option<PathBuf>, Problem> {
            self.0.fetch_add(1, Ordering::Relaxed);
            std::thread::sleep(Duration::from_millis(100));
            Ok(None)
        }
    }
    let asks = Arc::new(Asks(AtomicUsize::new(0)));
    let mut b = bench(FakeStore::default(), |_| {});
    let extensions = Extensions {
        store: Some(b.store.clone()),
        save_as: Some(asks.clone()),
    };
    b.runner = Runner::new(&fakes::services(), &extensions, Arc::new(|| {}));
    b.capture(CommandId::CaptureRegion);
    b.send(Event::Run(CommandId::SaveAs));
    b.send(Event::Run(CommandId::SaveAs));
    b.settle();
    assert_eq!(asks.0.load(Ordering::Relaxed), 1);
    b.send(Event::Run(CommandId::SaveAs));
    b.settle();
    assert_eq!(asks.0.load(Ordering::Relaxed), 2, "after closing the first");
}

/// A large picture takes longer to prepare than the small one after it.
#[test]
fn the_newest_capture_stays_on_the_clipboard() {
    #[derive(Default)]
    struct Slow(Mutex<Vec<u32>>);
    impl Clipboard for Slow {
        fn set_image(&self, image: &Bitmap) -> anyhow::Result<()> {
            if image.width() > 100 {
                std::thread::sleep(Duration::from_millis(300));
            }
            self.0.lock().unwrap().push(image.width());
            Ok(())
        }
        fn set_text(&self, _: &str) -> anyhow::Result<()> {
            Ok(())
        }
        fn image(&self) -> anyhow::Result<Option<Bitmap>> {
            Ok(None)
        }
    }
    let slow = Arc::new(Slow::default());
    let mut b = bench(FakeStore::default(), |s| s.clipboard = slow.clone());
    b.capture(CommandId::CaptureRegion);
    let mut capture = b.flow.current().unwrap().clone();
    slow.0.lock().unwrap().clear();
    for width in [200, 20] {
        capture.image = Some(Arc::new(Bitmap::new(width, 10)));
        b.runner.run(Effect::CopyImage(capture.clone()));
    }
    b.settle();
    assert_eq!(*slow.0.lock().unwrap(), [200, 20]);
}

/// The program sleeps until a wake call, so one that comes before the result is one for nothing.
#[test]
fn work_that_panics_is_reported_with_its_own_wake_call() {
    struct Broken;
    impl ScreenCapture for Broken {
        fn monitors(&self) -> anyhow::Result<Vec<Monitor>> {
            Ok(FakeScreen::default().monitors)
        }
        fn capture_desktop(&self, _: CaptureOptions) -> anyhow::Result<Frame> {
            panic!("the driver")
        }
    }
    let services = Services {
        capture: Arc::new(Broken),
        ..fakes::services()
    };
    let (called, calls) = std::sync::mpsc::channel();
    // Slow, so that a call before the result is noticed.
    let wake = Arc::new(move || {
        let _ = called.send(());
        std::thread::sleep(Duration::from_millis(100));
    });
    let mut runner = Runner::new(&services, &Extensions::default(), wake);
    runner.run(Effect::Freeze {
        settle: false,
        include_cursor: false,
    });
    let mut events = Vec::new();
    while calls.recv_timeout(Duration::from_secs(5)).is_ok() {
        events.extend(runner.poll());
        if !events.is_empty() {
            break;
        }
    }
    assert!(matches!(events[..], [Event::Frozen(Err(_))]), "{events:?}");
}
