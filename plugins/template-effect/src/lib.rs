//! A Spyglass image effect: blends the image with one colour.
mod spyglass;

/// The name is `effect_` plus the id in `plugin.toml`. Handle `count` rows, starting at `first`.
#[no_mangle]
pub extern "C" fn effect_warm(first: u32, count: u32) {
    let strength = spyglass::number("strength") as u32;
    let color = spyglass::color("color");
    let mut row = vec![0; spyglass::width() as usize * 4];
    for y in first..first + count {
        spyglass::read_rows(y, &mut row);
        for pixel in row.chunks_exact_mut(4) {
            // Alpha, the fourth byte, stays as it is.
            for channel in 0..3 {
                pixel[channel] = blend(pixel[channel], color[channel], strength);
            }
        }
        spyglass::write_rows(y, &row);
    }
}

fn blend(from: u8, to: u8, percent: u32) -> u8 {
    ((from as u32 * (100 - percent) + to as u32 * percent) / 100) as u8
}
