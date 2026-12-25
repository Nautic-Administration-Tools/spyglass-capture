//! Times 20 captures of the whole desktop. Prints numbers only and keeps no picture.
use spyglass_platform::{enable_high_dpi, screen_capture, CaptureOptions};
use std::time::{Duration, Instant};

fn main() -> anyhow::Result<()> {
    enable_high_dpi()?;
    let capture = screen_capture();
    for include_cursor in [false, true] {
        let mut times = Vec::new();
        let mut size = (0, 0);
        for _ in 0..20 {
            let start = Instant::now();
            let frame = capture.capture_desktop(CaptureOptions { include_cursor })?;
            times.push(start.elapsed().as_secs_f64() * 1000.0);
            size = (frame.image.width(), frame.image.height());
            std::thread::sleep(Duration::from_millis(80));
        }
        let first = times[0];
        times.sort_by(f64::total_cmp);
        println!(
            "{}x{} cursor={include_cursor}: median {:.1} ms, worst {:.1} ms, first {first:.1} ms",
            size.0,
            size.1,
            (times[9] + times[10]) / 2.0,
            times[19]
        );
    }
    Ok(())
}
