//! The characters of a PDF page as words with their places, and whether they can be trusted.
use super::ffi::Character;
use crate::read::layout::Word;

pub(super) struct Text {
    pub words: Vec<Word>,
    letters: usize,
    broken: usize,
}

impl Text {
    /// Not usable: nothing, mostly rubbish, or hardly anything on a page that is one big picture.
    pub fn usable(&self, objects: u32, covered: f32) -> bool {
        let broken = self.broken * 10 > self.letters;
        let scanned = covered >= 0.5 && self.letters < 50;
        let empty = self.letters == 0 && objects > 0;
        !(broken || scanned || empty)
    }
}

pub(super) fn of(mut all: Vec<Character>, size: (f32, f32)) -> Text {
    // Text that runs up or down the page is turned until it can be read from left to right.
    let mut turns = [0; 4];
    for c in all.iter().filter(|c| !space(c.sign)) {
        turns[usize::from(c.turn % 4)] += 1;
    }
    let turn = (0..4).max_by_key(|t| (turns[*t], 4 - t)).unwrap_or(0);
    for c in &mut all {
        let (x, y, w, h) = (c.x, c.y, c.width, c.height);
        (c.x, c.y, c.width, c.height) = match turn {
            1 => (y, size.0 - x - w, h, w),
            2 => (size.0 - x - w, size.1 - y - h, w, h),
            3 => (size.1 - y - h, x, h, w),
            _ => (x, y, w, h),
        };
    }

    let mut text = Text {
        words: Vec::new(),
        letters: 0,
        broken: 0,
    };
    let mut word: Option<Word> = None;
    let mut last = (0.0, 0.0, 0);
    let mut high = None;
    for c in all {
        if (0xd800..0xdc00).contains(&c.sign) {
            high = Some(c.sign);
            continue;
        }
        let code = match high.take() {
            Some(high) if (0xdc00..0xe000).contains(&c.sign) => {
                0x10000 + ((high - 0xd800) << 10) + (c.sign - 0xdc00)
            }
            // pdfium's mark for a hyphen that splits a word at the end of a line.
            _ if c.sign == 2 => u32::from('-'),
            _ => c.sign,
        };
        if space(code) {
            text.words.extend(word.take());
            continue;
        }
        let sign = char::from_u32(code).unwrap_or('\u{fffd}');
        text.letters += 1;
        let private = ('\u{e000}'..='\u{f8ff}').contains(&sign);
        if c.broken || sign == '\u{fffd}' || sign.is_control() || private {
            text.broken += 1;
        }
        // Bold that is made by writing a letter twice.
        if word.is_some()
            && (c.x - last.0).abs() < 0.3
            && (c.y - last.1).abs() < 0.3
            && last.2 == code
        {
            continue;
        }
        last = (c.x, c.y, code);
        let letter = c.height / 1.15;
        if let Some(w) = &word {
            let apart = c.x - w.right() > letter * 0.2
                || c.x < w.x - letter
                || (c.y + c.height / 2.0 - w.y - w.height / 2.0).abs() > letter * 0.5;
            if apart {
                text.words.extend(word.take());
            }
        }
        match &mut word {
            Some(w) => {
                let (right, bottom) =
                    (w.right().max(c.x + c.width), w.bottom().max(c.y + c.height));
                w.y = w.y.min(c.y);
                w.width = right - w.x;
                w.height = bottom - w.y;
                w.size = w.size.max(letter);
                w.text.push(sign);
            }
            None => {
                word = Some(Word {
                    text: sign.into(),
                    x: c.x,
                    y: c.y,
                    width: c.width,
                    height: c.height,
                    size: letter,
                });
            }
        }
    }
    text.words.extend(word);
    text
}

fn space(code: u32) -> bool {
    char::from_u32(code).is_some_and(char::is_whitespace) || code == 0
}
