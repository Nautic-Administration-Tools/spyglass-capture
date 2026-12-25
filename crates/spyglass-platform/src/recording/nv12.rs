//! BGRA to NV12, the form the video encoder reads: BT.709 in the limited range. Doing it here
//! keeps the converter of Windows out, which costs more and repeats still pictures 30 times a
//! second.

/// Bytes of a picture in NV12. `width` and `height` are even.
pub fn nv12_bytes(width: usize, height: usize) -> usize {
    width * height / 2 * 3
}

/// Converts the top-left `width` x `height` of a BGRA picture whose rows are `pitch` bytes apart.
/// `into` holds `nv12_bytes`. Large pictures are shared between two threads.
pub fn nv12_from_bgra(source: &[u8], pitch: usize, width: usize, into: &mut [u8]) {
    let height = into.len() / 3 * 2 / width;
    let (luma, chroma) = into.split_at_mut(width * height);
    let band = |first: usize, luma: &mut [u8], chroma: &mut [u8]| {
        let pairs = luma.chunks_exact_mut(width * 2);
        for (i, (luma, chroma)) in pairs.zip(chroma.chunks_exact_mut(width)).enumerate() {
            let top = &source[(first + i * 2) * pitch..][..width * 4];
            let bottom = &source[(first + i * 2 + 1) * pitch..][..width * 4];
            let (upper, lower) = luma.split_at_mut(width);
            rows(top, bottom, upper, lower, chroma);
        }
    };
    if width * height < 1_000_000 {
        return band(0, luma, chroma);
    }
    let half = height / 4 * 2;
    let (luma, rest) = luma.split_at_mut(width * half);
    let (chroma, other) = chroma.split_at_mut(width * half / 2);
    std::thread::scope(|scope| {
        scope.spawn(|| band(half, rest, other));
        band(0, luma, chroma);
    });
}

fn brightness(p: &[u8]) -> u8 {
    let (b, g, r) = (u32::from(p[0]), u32::from(p[1]), u32::from(p[2]));
    ((47 * r + 157 * g + 16 * b + 128 + (16 << 8)) >> 8) as u8
}

/// Two rows of pixels, and the colour that each square of four shares.
fn rows(top: &[u8], bottom: &[u8], upper: &mut [u8], lower: &mut [u8], chroma: &mut [u8]) {
    for (to, from) in upper.iter_mut().zip(top.as_chunks::<4>().0) {
        *to = brightness(from);
    }
    for (to, from) in lower.iter_mut().zip(bottom.as_chunks::<4>().0) {
        *to = brightness(from);
    }
    let squares = top.as_chunks::<8>().0.iter().zip(bottom.as_chunks::<8>().0);
    for (to, (a, b)) in chroma.as_chunks_mut::<2>().0.iter_mut().zip(squares) {
        let sum = |i: usize| {
            i32::from(a[i]) + i32::from(a[i + 4]) + i32::from(b[i]) + i32::from(b[i + 4])
        };
        let (b, g, r) = (sum(0), sum(1), sum(2));
        // Four pixels are summed, so the shift is two more.
        let middle = (128 << 10) + 512;
        to[0] = ((-26 * r - 86 * g + 112 * b + middle) >> 10) as u8;
        to[1] = ((112 * r - 102 * g - 10 * b + middle) >> 10) as u8;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_become_the_numbers_of_bt709_in_the_limited_range() {
        let of = |bgra: [u8; 4]| {
            let source = bgra.repeat(4);
            let mut out = [0; 6];
            nv12_from_bgra(&source, 8, 2, &mut out);
            (out[0], out[4], out[5])
        };
        assert_eq!(of([0, 0, 0, 255]), (16, 128, 128));
        assert_eq!(of([255, 255, 255, 255]), (235, 128, 128));
        assert_eq!(of([0, 0, 255, 255]), (63, 102, 240));
        assert_eq!(of([255, 0, 0, 255]), (32, 240, 118));
    }
}
