//! Completes a recording in place: `cargo run -p spyglass-core --example settle -- FILE`.
fn main() -> std::io::Result<()> {
    for file in std::env::args().skip(1) {
        let t = std::time::Instant::now();
        let ms = spyglass_core::mp4::settle(file.as_ref())?;
        println!(
            "{ms} ms long, done in {:.1} ms",
            t.elapsed().as_secs_f64() * 1000.0
        );
    }
    Ok(())
}
