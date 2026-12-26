//! Words into pieces of lines, and the pieces into the order in which they are read.
use super::Word;

/// Words on one line without a wide gap between them.
#[derive(Clone, Debug)]
pub(super) struct Segment {
    pub words: Vec<Word>,
}

impl Segment {
    pub fn left(&self) -> f32 {
        self.words[0].x
    }

    pub fn right(&self) -> f32 {
        self.words.iter().map(Word::right).fold(0.0, f32::max)
    }

    pub fn top(&self) -> f32 {
        self.words.iter().map(|w| w.y).fold(f32::MAX, f32::min)
    }

    pub fn bottom(&self) -> f32 {
        self.words.iter().map(Word::bottom).fold(0.0, f32::max)
    }

    fn middle(&self) -> f32 {
        (self.top() + self.bottom()) / 2.0
    }
}

/// Segments side by side, from left to right.
#[derive(Debug)]
pub(super) struct Row {
    pub segments: Vec<Segment>,
}

/// Puts things whose middles lie within each other's height together, from top to bottom.
fn lines<T>(mut things: Vec<T>, span: impl Fn(&T) -> (f32, f32)) -> Vec<Vec<T>> {
    things.sort_by(|a, b| {
        let middle = |t: &T| span(t).0 + span(t).1;
        middle(a).total_cmp(&middle(b))
    });
    let mut all: Vec<(f32, f32, Vec<T>)> = Vec::new();
    for thing in things {
        let (top, bottom) = span(&thing);
        let middle = (top + bottom) / 2.0;
        match all.last_mut() {
            Some((from, to, line))
                if (middle >= *from && middle <= *to)
                    || ((*from + *to) / 2.0 >= top && (*from + *to) / 2.0 <= bottom) =>
            {
                // The mean, so that a slope or two columns cannot chain lines together.
                let n = line.len() as f32;
                *from = (*from * n + top) / (n + 1.0);
                *to = (*to * n + bottom) / (n + 1.0);
                line.push(thing);
            }
            _ => all.push((top, bottom, vec![thing])),
        }
    }
    all.into_iter().map(|(_, _, line)| line).collect()
}

pub(super) fn segments(words: Vec<Word>, body: f32) -> Vec<Segment> {
    let mut segments = Vec::new();
    for mut line in lines(words, |w| (w.y, w.bottom())) {
        line.sort_by(|a, b| a.x.total_cmp(&b.x));
        let mut words: Vec<Word> = Vec::new();
        for word in line {
            if let Some(last) = words.last_mut() {
                // Windows can split one word, as "Ruth .Araya". A real space is twice as wide.
                let gap = word.x - last.right();
                if gap.abs() < last.size.min(word.size) * 0.17 {
                    let (bottom, right) = (last.bottom().max(word.bottom()), word.right());
                    last.text.push_str(&word.text);
                    last.y = last.y.min(word.y);
                    (last.width, last.height) = (right - last.x, bottom - last.y);
                    continue;
                }
                // Large letters have large spaces.
                if word.x - last.right() > body.max(last.size.min(word.size)) {
                    segments.push(Segment {
                        words: std::mem::take(&mut words),
                    });
                }
            }
            words.push(word);
        }
        segments.push(Segment { words });
    }
    segments
}

pub(super) fn rows(segments: Vec<Segment>) -> Vec<Row> {
    lines(segments, |s| (s.top(), s.bottom()))
        .into_iter()
        .map(|mut segments| {
            segments.sort_by(|a, b| a.left().total_cmp(&b.left()));
            Row { segments }
        })
        .collect()
}

/// The parts of a page in reading order. Something wide, such as a title, divides the columns
/// above it from those below.
pub(super) fn columns(segments: Vec<Segment>, body: f32) -> Vec<Vec<Segment>> {
    let Some(gap) = gutter(&segments, body) else {
        return parts(segments, body);
    };
    let (mut across, rest): (Vec<_>, Vec<_>) = segments
        .into_iter()
        .partition(|s| s.left() < gap && s.right() > gap);
    across.sort_by(|a, b| a.middle().total_cmp(&b.middle()));
    let mut all = Vec::new();
    let mut left_over = rest;
    let band = |above: f32, left_over: &mut Vec<Segment>, all: &mut Vec<Vec<Segment>>| {
        let (now, later): (Vec<_>, Vec<_>) = std::mem::take(left_over)
            .into_iter()
            .partition(|s| s.middle() < above);
        *left_over = later;
        let (left, right): (Vec<_>, Vec<_>) = now.into_iter().partition(|s| s.right() <= gap);
        for side in [left, right] {
            if !side.is_empty() {
                all.extend(columns(side, body));
            }
        }
    };
    let mut wide: Vec<Segment> = Vec::new();
    for segment in across {
        // Wide lines that follow each other stay together.
        if left_over.iter().any(|s| s.middle() < segment.middle()) && !wide.is_empty() {
            all.push(std::mem::take(&mut wide));
        }
        band(segment.middle(), &mut left_over, &mut all);
        wide.push(segment);
    }
    if !wide.is_empty() {
        all.push(wide);
    }
    band(f32::MAX, &mut left_over, &mut all);
    all
}

/// A bar above a page can cross the strip between its columns, so the parts above and below the
/// largest empty band are tried on their own. Without columns there, they stay together.
fn parts(mut segments: Vec<Segment>, body: f32) -> Vec<Vec<Segment>> {
    segments.sort_by(|a, b| a.top().total_cmp(&b.top()));
    let mut reach = f32::MAX;
    let mut widest = (body * 1.8, 0);
    for (i, segment) in segments.iter().enumerate() {
        if segment.top() - reach > widest.0 {
            widest = (segment.top() - reach, i);
        }
        reach = match i {
            0 => segment.bottom(),
            _ => reach.max(segment.bottom()),
        };
    }
    if widest.1 == 0 {
        return vec![segments];
    }
    let below = segments.split_off(widest.1);
    let (above, below) = (columns(segments, body), columns(below, body));
    if above.len() == 1 && below.len() == 1 {
        return vec![above.into_iter().chain(below).flatten().collect()];
    }
    above.into_iter().chain(below).collect()
}

/// An empty strip from top to bottom with running text on both sides. A table has short cells and
/// is not divided.
fn gutter(segments: &[Segment], body: f32) -> Option<f32> {
    let left = segments.iter().map(Segment::left).fold(f32::MAX, f32::min);
    let right = segments.iter().map(Segment::right).fold(0.0, f32::max);
    let narrow: Vec<&Segment> = segments
        .iter()
        .filter(|s| s.right() - s.left() <= (right - left) * 0.55)
        .collect();
    let mut spans: Vec<(f32, f32)> = narrow.iter().map(|s| (s.left(), s.right())).collect();
    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut gaps = Vec::new();
    let mut reach = spans.first()?.1;
    for (from, to) in spans {
        if from - reach >= body {
            gaps.push((from - reach, (from + reach) / 2.0));
        }
        reach = reach.max(to);
    }
    gaps.sort_by(|a, b| b.0.total_cmp(&a.0));
    gaps.into_iter().map(|g| g.1).find(|&at| {
        let (a, b): (Vec<&Segment>, Vec<&Segment>) =
            narrow.iter().copied().partition(|s| s.right() <= at);
        let prose = |side: &[&Segment]| {
            let mut words: Vec<usize> = side.iter().map(|s| s.words.len()).collect();
            words.sort_unstable();
            side.len() >= 3 && words[words.len() / 2] >= 4
        };
        let span = |side: &[&Segment]| {
            let top = side.iter().map(|s| s.top()).fold(f32::MAX, f32::min);
            (top, side.iter().map(|s| s.bottom()).fold(0.0, f32::max))
        };
        let beside = |right: bool| -> Vec<&Segment> {
            let all = segments.iter();
            all.filter(|s| {
                if right {
                    s.left() >= at
                } else {
                    s.right() <= at
                }
            })
            .collect()
        };
        let (before, after) = (beside(false), beside(true));
        if side_bar(&before, &after, at, body) || side_bar(&after, &before, at, body) {
            return true;
        }
        if !prose(&a) || !prose(&b) {
            return false;
        }
        let ((a_top, a_bottom), (b_top, b_bottom)) = (span(&a), span(&b));
        let shared = a_bottom.min(b_bottom) - a_top.max(b_top);
        shared > (a_bottom - a_top).min(b_bottom - b_top) * 0.5
    })
}

/// A menu beside a page: short entries, and most lines of the page have no entry next to them.
/// The first column of a table has one on every row.
fn side_bar(menu: &[&Segment], page: &[&Segment], at: f32, body: f32) -> bool {
    let near = |s: &&Segment| (s.left() - at).abs().min((s.right() - at).abs());
    let room = menu.iter().map(near).fold(f32::MAX, f32::min)
        + page.iter().map(near).fold(f32::MAX, f32::min);
    let short = menu.len() >= 3 && menu.iter().all(|s| s.words.len() <= 3);
    let beside = |s: &&&Segment| {
        let middle = s.middle();
        menu.iter()
            .any(|o| middle >= o.top() && middle <= o.bottom())
    };
    room >= body * 2.0
        && short
        && page.len() >= menu.len() * 2
        && page.iter().filter(beside).count() * 2 < page.len()
}
