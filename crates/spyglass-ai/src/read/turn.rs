//! Which way up a page is. Scanners and phones often put it on its side, or upside down, and Windows
//! then reads single letters that mean nothing. So a page that makes no sense is turned until it does.
use super::Sorry;
use anyhow::Result;
use image::{imageops, RgbaImage};
use spyglass_core::Bitmap;
use spyglass_platform::{TextRecognition, Word};

type Lines = Vec<Vec<Word>>;

/// Letters and digits that were seen, and those in words as people write them.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Sense {
    letters: usize,
    clear: usize,
}

impl Sense {
    fn of(lines: &Lines) -> Self {
        let mut sense = Self::default();
        for word in lines.iter().flatten() {
            for part in word.text.split(|c: char| !c.is_alphanumeric()) {
                let long = part.chars().count();
                sense.letters += long;
                if long >= 3 && is_clear(part) {
                    sense.clear += long;
                }
            }
        }
        sense
    }

    /// Nothing to doubt. A few letters can look like a word by chance, so then the other directions
    /// get a look too.
    fn is_good(self) -> bool {
        self.clear >= 20 && self.clear * 4 >= self.letters * 3
    }
}

/// Not "mueSuo", which is a word upside down.
fn is_clear(part: &str) -> bool {
    let rest = || part.chars().skip(1);
    let digits = part.chars().filter(char::is_ascii_digit).count();
    if digits > 0 {
        return digits == part.len();
    }
    rest().all(|c| !c.is_uppercase()) || part.chars().all(|c| !c.is_lowercase())
}

/// The page as it must be read, and the words of a first look. `turn` is how often the page before
/// was turned to the right by a quarter: the pages of one file mostly lie the same way.
pub(super) fn upright(
    eyes: &dyn TextRecognition,
    image: Bitmap,
    turn: &mut u8,
) -> Result<(Bitmap, Lines)> {
    let mut best: Option<(Sense, u8, Bitmap, Lines)> = None;
    let mut plain = 0;
    for more in [0, 1, 3, 2] {
        let now = (*turn + more) % 4;
        let seen = turned(&image, now)?;
        let lines = eyes.glance(&seen)?;
        let sense = Sense::of(&lines);
        if sense.is_good() {
            *turn = now;
            return Ok((seen, lines));
        }
        if now == 0 {
            plain = sense.clear;
        }
        if best.as_ref().is_none_or(|b| sense.clear > b.0.clear) {
            best = Some((sense, now, seen, lines));
        }
    }
    match best {
        // A little more sense can be chance, as in a photo or in a script that Windows cannot read.
        Some((sense, now, seen, lines)) if now == 0 || sense.clear > plain * 3 / 2 + 10 => {
            if now != 0 {
                *turn = now;
            }
            Ok((seen, lines))
        }
        _ => {
            let lines = eyes.glance(&image)?;
            Ok((image, lines))
        }
    }
}

fn turned(image: &Bitmap, turn: u8) -> Result<Bitmap> {
    if turn == 0 {
        return Ok(image.clone());
    }
    let from: image::ImageBuffer<image::Rgba<u8>, &[u8]> =
        image::ImageBuffer::from_raw(image.width(), image.height(), image.pixels())
            .ok_or(Sorry("The picture has no pixels"))?;
    let to: RgbaImage = match turn {
        1 => imageops::rotate90(&from),
        2 => imageops::rotate180(&from),
        _ => imageops::rotate270(&from),
    };
    Bitmap::from_rgba(to.width(), to.height(), to.into_raw())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reads what the first pixel says about the direction: 0 is the right way up.
    struct Eyes(&'static [&'static str; 4], std::cell::Cell<u32>);

    // SAFETY: used by one thread only.
    unsafe impl Sync for Eyes {}
    unsafe impl Send for Eyes {}

    impl TextRecognition for Eyes {
        fn recognize(&self, _: &Bitmap) -> Result<String> {
            unreachable!()
        }
        fn glance(&self, image: &Bitmap) -> Result<Lines> {
            self.1.set(self.1.get() + 1);
            // The mark is in the corner at the left of the top of an upright page.
            let (right, bottom) = (image.width() - 1, image.height() - 1);
            let at = [(0, 0), (right, 0), (right, bottom), (0, bottom)];
            let marked = |p: &(u32, u32)| image.pixel(p.0, p.1).unwrap()[0] == 9;
            let way = at.iter().position(marked).unwrap();
            let word = |text: &str| Word {
                text: text.into(),
                x: 0.0,
                y: 0.0,
                width: 9.0,
                height: 9.0,
            };
            Ok(vec![self.0[way].split(' ').map(word).collect()])
        }
    }

    const PAGE: [&str; 4] = [
        "Berth planning for Friday, crew-104@example.test 14-11-2026",
        "o o E c 0.0 bD o c E E",
        "Kep!Jd bu!uueJd qyae8 mueSuo",
        "O Q.) c -c E o 00",
    ];

    fn page() -> Bitmap {
        let mut page = Bitmap::new(3, 2);
        page.pixels_mut()[0] = 9;
        page
    }

    #[test]
    fn a_page_is_turned_until_it_can_be_read_and_the_next_one_starts_that_way() {
        for lies in 0..4 {
            let eyes = Eyes(&PAGE, Default::default());
            let mut turn = 0;
            let on_its_side = turned(&page(), lies).unwrap();
            let (seen, lines) = upright(&eyes, on_its_side.clone(), &mut turn).unwrap();
            assert_eq!((&seen, turn), (&page(), (4 - lies) % 4));
            assert_eq!(lines[0][0].text, "Berth");
            let looks = eyes.1.replace(0);
            assert!(looks <= 4);
            upright(&eyes, on_its_side, &mut turn).unwrap();
            assert_eq!(eyes.1.get(), 1, "one look is enough for the next page");
        }
    }

    #[test]
    fn what_cannot_be_read_either_way_stays_as_it_is() {
        for none in [
            ["", "", "", ""],
            ["o c", "E o", "bD", "c"],
            ["o c Tide", "Fees o", "bD", "c"],
            ["Tide", "Fees oco", "bD", "c"],
        ] {
            let none = Box::leak(Box::new(none));
            let eyes = Eyes(none, Default::default());
            for before in 0..4 {
                let mut turn = before;
                let (seen, _) = upright(&eyes, page(), &mut turn).unwrap();
                assert_eq!(seen, page(), "{none:?} {before}");
            }
        }
    }
}
