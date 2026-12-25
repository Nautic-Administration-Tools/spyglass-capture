//! Looks at the real screen, but only at sizes and whether anything is there. No content is kept.
#![cfg(windows)]
use spyglass_platform::{
    capabilities, enable_high_dpi, screen_capture, screen_is_locked, window_list, CaptureOptions,
};

#[test]
fn desktop_is_frozen_in_physical_pixels() {
    enable_high_dpi().unwrap();
    enable_high_dpi().unwrap(); // a second call is harmless
    assert!(capabilities().capture_screen);
    let capture = screen_capture();
    let monitors = capture.monitors().unwrap();
    assert_eq!(monitors.iter().filter(|m| m.primary).count(), 1);
    assert!(monitors[0].primary && (monitors[0].area.x, monitors[0].area.y) == (0, 0));
    assert!(monitors
        .iter()
        .all(|m| m.scale >= 1.0 && !m.area.is_empty() && !m.id.is_empty()));

    // Not skipped: a green result must mean that a real picture was checked.
    assert!(
        !screen_is_locked(),
        "THE PC IS LOCKED, so Windows gives no picture of the screen. Unlock it and run this test again"
    );
    for include_cursor in [false, true] {
        let frame = capture
            .capture_desktop(CaptureOptions { include_cursor })
            .unwrap();
        assert_eq!(
            (frame.image.width(), frame.image.height()),
            (frame.area.width, frame.area.height)
        );
        for monitor in &monitors {
            assert_eq!(frame.area.intersect(&monitor.area), Some(monitor.area));
        }
        let pixels = frame.image.pixels();
        assert!(
            pixels.as_chunks::<4>().0.iter().all(|p| p[3] == 255),
            "a pixel is not opaque"
        );
        let blank = pixels.as_chunks::<4>().0.iter().all(|p| p == &pixels[..4]);
        assert!(!blank, "the capture is blank");
    }

    let windows = window_list().windows().unwrap();
    println!("{} monitors, {} windows", monitors.len(), windows.len());
    assert!(windows
        .iter()
        .all(|w| !w.title.trim().is_empty() && !w.area.is_empty()));
}
