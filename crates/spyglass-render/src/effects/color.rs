use super::{check, Settings};
use spyglass_core::{job::JobContext, registry::Problem, Bitmap};

pub fn greyscale(input: &Bitmap, set: &Settings, job: &JobContext) -> Result<Bitmap, Problem> {
    let strength = (set.number("strength") * 2.56) as i32;
    let mut out = input.clone();
    let row = input.width() as usize * 4;
    for line in out.pixels_mut().chunks_exact_mut(row) {
        check(job)?;
        for px in line.as_chunks_mut::<4>().0.iter_mut() {
            let [r, g, b] = [px[0] as i32, px[1] as i32, px[2] as i32];
            let grey = (r * 299 + g * 587 + b * 114 + 500) / 1000;
            for c in &mut px[..3] {
                *c = (*c as i32 + (grey - *c as i32) * strength / 256) as u8;
            }
        }
    }
    Ok(out)
}
