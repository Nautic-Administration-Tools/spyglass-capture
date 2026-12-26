//! From words and their places to text as a person reads it: columns one after the other, then
//! headings, paragraphs, lists and tables. Pure, and no word is ever left out.
mod blocks;
mod order;
mod table;
#[cfg(test)]
mod tests;

use spyglass_core::ai::Block;

#[derive(Clone, Debug, Default)]
pub(super) struct Word {
    pub text: String,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    /// The height of its letters' design, comparable between words.
    pub size: f32,
}

impl Word {
    /// A word seen in a picture. Its box hugs the ink, so "some" is lower than "Sky" in the same
    /// letters; the size corrects for that.
    pub fn seen(text: String, x: f32, y: f32, width: f32, height: f32) -> Self {
        let tall = text
            .chars()
            .any(|c| c.is_uppercase() || c.is_ascii_digit() || "bdfhklti?!/\\|()[]{}".contains(c));
        let deep = text.chars().any(|c| "gjpqyQ,;()[]{}|".contains(c));
        let part = match (tall, deep) {
            (true, true) => 0.93,
            (true, false) => 0.72,
            (false, true) => 0.73,
            (false, false) => 0.53,
        };
        let size = match text.chars().any(char::is_alphanumeric) {
            true => height / part,
            false => 0.0,
        };
        Self {
            text,
            x,
            y,
            width,
            height,
            size,
        }
    }

    pub fn right(&self) -> f32 {
        self.x + self.width
    }

    pub fn bottom(&self) -> f32 {
        self.y + self.height
    }
}

#[derive(Debug, Default)]
pub(super) struct Layout {
    pub blocks: Vec<Block>,
    /// All words in reading order, one visual line per line.
    pub words: String,
    /// The height of the common letters.
    pub body: f32,
}

pub(super) fn lay_out(mut words: Vec<Word>) -> Layout {
    words.retain(|w| !w.text.trim().is_empty());
    if words.is_empty() {
        return Layout::default();
    }
    let body = body_size(&words);
    let known = blocks::known(&words);
    let mut layout = Layout {
        body,
        ..Layout::default()
    };
    for column in order::columns(order::segments(words, body), body) {
        blocks::add(order::rows(column), body, &known, &mut layout);
    }
    layout
}

/// The size of most letters on the page.
fn body_size(words: &[Word]) -> f32 {
    let mut sizes: Vec<(f32, usize)> = words
        .iter()
        .filter(|w| w.size > 0.0)
        .map(|w| (w.size, w.text.chars().count()))
        .collect();
    sizes.sort_by(|a, b| a.0.total_cmp(&b.0));
    let half = sizes.iter().map(|s| s.1).sum::<usize>() / 2;
    let mut before = 0;
    for (size, letters) in sizes {
        before += letters;
        if before > half {
            return size;
        }
    }
    words[0].height.max(1.0)
}

/// Says only what is clearly doubtful; Windows gives no certainty of its own.
pub(super) fn doubt(layout: &Layout) -> Option<String> {
    let all: Vec<&str> = layout.words.split_whitespace().collect();
    let garbled = |word: &&&str| {
        let letters = word.chars().count();
        let plain = word.chars().filter(|c| c.is_alphanumeric()).count();
        word.contains('\u{fffd}') || (letters >= 3 && plain * 2 < letters && !ruled(word))
    };
    if all.len() >= 10 && all.iter().filter(garbled).count() * 5 > all.len() {
        return Some("Few words were recognised with certainty".into());
    }
    (all.len() >= 10 && layout.body < 8.0)
        .then(|| "The letters are very small, so some words may be wrong".into())
}

/// A row of one sign, such as dots or a line.
fn ruled(word: &str) -> bool {
    let first = word.chars().next();
    word.chars().all(|c| Some(c) == first)
}
