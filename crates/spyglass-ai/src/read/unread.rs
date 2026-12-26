//! Finds what stands on a paper page and was not read, such as handwriting. Windows leaves it out
//! without a word. The pieces are cut out, so that the vision model reads them and not the page.
use spyglass_core::{Bitmap, Rect};
use spyglass_platform::Word;

/// More than these on one page is a drawing or a photo rather than a few notes.
const MOST: usize = 8;

/// The pieces from top to bottom. `letter` is the height of the common letters in pixels.
pub(super) fn find(image: &Bitmap, words: &[Word], letter: f32) -> Vec<Rect> {
    let (w, h) = (image.width() as usize, image.height() as usize);
    let letter = letter.clamp(10.0, 120.0);
    if w < 100 || h < 100 {
        return Vec::new();
    }
    let all_ink = marks(image);
    let mut ink = all_ink.clone();
    remove_lines(&mut ink, w, h, letter);
    for word in words {
        // Taller than its letters: the dots, and the edges that a scanner makes soft.
        let (x, y) = (word.height * 0.3, word.height * 0.35);
        let (left, right) = (word.x - x, word.x + word.width + x);
        let (top, bottom) = (word.y - y, word.y + word.height + y);
        let clip = |v: f32, most: usize| (v.max(0.0) as usize).min(most);
        for row in clip(top, h)..clip(bottom, h) {
            ink[row * w + clip(left, w)..row * w + clip(right, w).max(clip(left, w))].fill(false);
        }
    }
    let mut pieces = groups(&ink, w, h, letter);
    // A picture or a stamp of one colour is full, and handwriting is thin.
    pieces.retain(|p| {
        let (wide, high) = ((p.right - p.left) as f32, (p.bottom - p.top) as f32);
        let near_edge = |at: usize, side: usize| {
            let at = at as f32 / side as f32;
            !(0.012..=0.988).contains(&at)
        };
        // What is left of a dark bar with light letters.
        let dark = (p.top..p.bottom).map(|y| &all_ink[y * w + p.left..y * w + p.right]);
        let dark: usize = dark.map(|row| row.iter().filter(|m| **m).count()).sum();
        let middle = ((p.left + p.right) / 2, (p.top + p.bottom) / 2);
        wide >= letter * 1.2
            && high >= letter * 0.6
            && p.ink as f32 >= letter * letter * 0.4
            && (p.ink as f32) < wide * high * 0.45
            && (dark as f32) < wide * high * 0.5
            && !near_edge(middle.0, w)
            && !near_edge(middle.1, h)
    });
    join(&mut pieces, letter);
    let edge = (letter * 0.5) as usize;
    let mut all: Vec<Rect> = pieces
        .iter()
        .map(|p| {
            let (x, y) = (p.left.saturating_sub(edge), p.top.saturating_sub(edge));
            let (right, bottom) = ((p.right + edge).min(w), (p.bottom + edge).min(h));
            Rect::new(x as i32, y as i32, (right - x) as u32, (bottom - y) as u32)
        })
        .collect();
    all.sort_by_key(|r| (r.y, r.x));
    all
}

/// Whether these are a few notes on a page, which can be read one by one.
pub(super) fn are_notes(pieces: &[Rect], image: &Bitmap) -> bool {
    let area = |r: &Rect| u64::from(r.width) * u64::from(r.height);
    let page = u64::from(image.width()) * u64::from(image.height());
    !pieces.is_empty() && pieces.len() <= MOST && pieces.iter().map(area).sum::<u64>() * 2 < page
}

/// The piece without the words that were read, so that nobody reads them again.
pub(super) fn cut(image: &Bitmap, piece: Rect, words: &[Word]) -> Option<Bitmap> {
    let mut part = image.crop(piece)?;
    let (w, h) = (part.width(), part.height());
    for word in words {
        let clip = |v: f32, from: i32, most: u32| (v - from as f32).clamp(0.0, most as f32) as u32;
        let (left, right) = (word.x - 3.0, word.x + word.width + 3.0);
        let (top, bottom) = (word.y - 3.0, word.y + word.height + 3.0);
        let (from, to) = (clip(left, piece.x, w), clip(right, piece.x, w));
        for y in clip(top, piece.y, h)..clip(bottom, piece.y, h) {
            let row = (y * w) as usize;
            part.pixels_mut()[(row + from as usize) * 4..(row + to as usize) * 4].fill(255);
        }
    }
    Some(part)
}

struct Piece {
    left: usize,
    top: usize,
    right: usize,
    bottom: usize,
    ink: usize,
}

/// Dark, or the colour of a pen. Highlighters and paper are light.
fn marks(image: &Bitmap) -> Vec<bool> {
    let pixels = image.pixels().as_chunks::<4>().0;
    pixels
        .iter()
        .map(|[r, g, b, a]| {
            let light = (u32::from(*r) * 3 + u32::from(*g) * 6 + u32::from(*b)) / 10;
            let colour = r.max(g).max(b) - r.min(g).min(b);
            *a > 128 && (light < 120 || (light < 185 && colour > 60))
        })
        .collect()
}

/// The lines of a table, dark bars and the shadow of the edge of the paper.
fn remove_lines(ink: &mut [bool], w: usize, h: usize, letter: f32) {
    let whole = ink.to_vec();
    let mut clear = |from: usize, to: usize, fixed: usize, along: bool| {
        // The soft edge of the line goes along.
        let (lines, long) = if along { (h, w) } else { (w, h) };
        for line in fixed.saturating_sub(2)..(fixed + 3).min(lines) {
            for at in from.saturating_sub(2)..(to + 2).min(long) {
                ink[if along { line * w + at } else { at * w + line }] = false;
            }
        }
    };
    for (along, lines, long, least) in [(true, h, w, letter * 3.5), (false, w, h, letter * 2.5)] {
        for line in 0..lines {
            let marked = |at: usize| whole[if along { line * w + at } else { at * w + line }];
            let mut start = None;
            for at in 0..=long {
                match (at < long && marked(at), start) {
                    (true, None) => start = Some(at),
                    (false, Some(from)) => {
                        if (at - from) as f32 >= least {
                            clear(from, at, line, along);
                        }
                        start = None;
                    }
                    _ => {}
                }
            }
        }
    }
}

/// Marks that lie as close together as the letters of one word.
fn groups(ink: &[bool], w: usize, h: usize, letter: f32) -> Vec<Piece> {
    let side = ((letter / 2.0) as usize).max(4);
    let (across, down) = (w.div_ceil(side), h.div_ceil(side));
    let mut cells = vec![0usize; across * down];
    for (row, line) in ink.chunks(w).enumerate() {
        for (x, _) in line.iter().enumerate().filter(|(_, marked)| **marked) {
            cells[row / side * across + x / side] += 1;
        }
    }
    let least = (side * side / 40).max(2);
    let mut pieces = Vec::new();
    for start in 0..cells.len() {
        if cells[start] < least {
            continue;
        }
        let (x, y) = (start % across, start / across);
        let mut piece = Piece {
            left: x,
            top: y,
            right: x,
            bottom: y,
            ink: std::mem::take(&mut cells[start]),
        };
        let mut next = vec![(x, y)];
        while let Some((x, y)) = next.pop() {
            piece.left = piece.left.min(x);
            piece.right = piece.right.max(x);
            piece.top = piece.top.min(y);
            piece.bottom = piece.bottom.max(y);
            for near_y in y.saturating_sub(1)..(y + 2).min(down) {
                for near_x in x.saturating_sub(3)..(x + 4).min(across) {
                    let cell = &mut cells[near_y * across + near_x];
                    if *cell >= least {
                        piece.ink += std::mem::take(cell);
                        next.push((near_x, near_y));
                    }
                }
            }
        }
        pieces.push(Piece {
            left: piece.left * side,
            top: piece.top * side,
            right: ((piece.right + 1) * side).min(w),
            bottom: ((piece.bottom + 1) * side).min(h),
            ink: piece.ink,
        });
    }
    pieces
}

/// Words of one line, and lines of one note, belong together.
fn join(pieces: &mut Vec<Piece>, letter: f32) {
    let near = |a: &Piece, b: &Piece| {
        let apart = |a: (usize, usize), b: (usize, usize)| {
            b.0.saturating_sub(a.1).max(a.0.saturating_sub(b.1)) as f32
        };
        let across = apart((a.left, a.right), (b.left, b.right));
        let down = apart((a.top, a.bottom), (b.top, b.bottom));
        (down == 0.0 && across < letter * 8.0) || (across == 0.0 && down < letter * 1.5)
    };
    let mut at = 0;
    while at < pieces.len() {
        let other = (at + 1..pieces.len()).find(|other| near(&pieces[at], &pieces[*other]));
        match other {
            Some(other) => {
                let b = pieces.swap_remove(other);
                let a = &mut pieces[at];
                a.left = a.left.min(b.left);
                a.top = a.top.min(b.top);
                a.right = a.right.max(b.right);
                a.bottom = a.bottom.max(b.bottom);
                a.ink += b.ink;
                at = 0;
            }
            None => at += 1,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paper() -> Bitmap {
        let mut paper = Bitmap::new(1600, 1100);
        paper.pixels_mut().fill(250);
        paper
    }

    fn dot(paper: &mut Bitmap, x: f32, y: f32, size: usize, colour: [u8; 4]) {
        let width = paper.width() as usize;
        for row in y as usize..y as usize + size {
            for at in x as usize..x as usize + size {
                paper.pixels_mut()[(row * width + at) * 4..][..4].copy_from_slice(&colour);
            }
        }
    }

    const BLUE: [u8; 4] = [60, 90, 190, 255];
    const BLACK: [u8; 4] = [20, 20, 20, 255];

    /// A wave, as thin as a pen.
    fn scribble(paper: &mut Bitmap, x: f32, y: f32, long: f32) {
        for i in 0..(long as usize * 4) {
            let at = i as f32 / 4.0;
            dot(paper, x + at, y + (at / 7.0).sin() * 20.0, 3, BLUE);
        }
    }

    fn printed(paper: &mut Bitmap, x: f32, y: f32) -> Word {
        for i in 0..6 {
            for step in 0..20 {
                dot(paper, x + i as f32 * 14.0, y + step as f32, 4, BLACK);
            }
        }
        Word {
            text: "Berths".into(),
            x,
            y,
            width: 74.0,
            height: 23.0,
        }
    }

    #[test]
    fn notes_are_found_beside_print_and_lines() {
        let mut page = paper();
        let mut words = Vec::new();
        for row in 0..12 {
            let y = 300.0 + row as f32 * 40.0;
            for x in [200.0, 600.0, 1000.0] {
                words.push(printed(&mut page, x, y));
            }
            // A line of the table, and a highlighter.
            for x in 190..1200 {
                dot(&mut page, x as f32, y + 30.0, 2, BLACK);
            }
            for x in (180..300).step_by(9) {
                let below = [250, 240, 90, 255];
                dot(&mut page, x as f32, y - 9.0, 8, below);
            }
        }
        for y in 290..780 {
            dot(&mut page, 188.0, y as f32, 2, BLACK);
        }
        assert_eq!(find(&page, &words, 28.0), []);
        scribble(&mut page, 200.0, 120.0, 300.0);
        scribble(&mut page, 560.0, 125.0, 200.0);
        scribble(&mut page, 210.0, 900.0, 260.0);
        let found = find(&page, &words, 28.0);
        assert_eq!(found.len(), 2, "{found:?}");
        assert!(found[0].x < 200 && found[0].right() > 750, "{found:?}");
        assert!(found[0].bottom() < 290 && found[1].y > 780, "{found:?}");
        assert!(are_notes(&found, &page));
    }

    #[test]
    fn a_piece_holds_no_printed_words() {
        let mut page = paper();
        let word = printed(&mut page, 300.0, 200.0);
        let piece = Rect::new(330, 190, 200, 60);
        let dark = |b: &Bitmap| b.pixels().as_chunks::<4>().0.iter().any(|p| p[0] < 100);
        assert!(dark(&page.crop(piece).unwrap()));
        assert!(!dark(&cut(&page, piece, &[word]).unwrap()));
    }

    #[test]
    fn dirt_dark_edges_and_pictures_are_no_notes() {
        let mut page = paper();
        for i in 0..60 {
            dot(
                &mut page,
                (i * 131 % 1580) as f32,
                (i * 97 % 1080) as f32,
                3,
                BLACK,
            );
        }
        for y in 0..1097 {
            dot(&mut page, 4.0 + (y % 7) as f32, y as f32, 3, BLACK);
        }
        for y in 400..600 {
            for x in 500..700 {
                dot(&mut page, x as f32, y as f32, 1, BLUE);
            }
        }
        assert_eq!(find(&page, &[], 28.0), []);
    }
}
