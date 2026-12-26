//! The rows of one column into headings, paragraphs, lists and tables.
use super::{order::Row, table, Layout, Word};
use spyglass_core::ai::Block;
use std::collections::HashSet;

const BULLETS: &[char] = &['•', '·', '▪', '●', '◦', '‣', '■', '○'];

/// The words of the page, to decide whether a hyphen at the end of a line belongs to the word.
pub(super) fn known(words: &[Word]) -> HashSet<String> {
    words.iter().map(|w| bare(&w.text)).collect()
}

fn bare(word: &str) -> String {
    word.trim_matches(|c: char| !c.is_alphanumeric())
        .to_lowercase()
}

#[derive(Clone, Copy)]
struct Line {
    left: f32,
    right: f32,
    middle: f32,
    size: f32,
    /// The width of its first word with a space.
    first: f32,
    words: usize,
}

enum Open {
    Nothing,
    Heading(u8, String),
    Text(String),
    List(Vec<String>),
}

fn close(open: &mut Open, blocks: &mut Vec<Block>) {
    blocks.extend(match std::mem::replace(open, Open::Nothing) {
        Open::Nothing => None,
        Open::Heading(level, text) => Some(Block::Heading { level, text }),
        Open::Text(text) => Some(Block::Text { text }),
        Open::List(items) => Some(Block::List { items }),
    });
}

pub(super) fn add(rows: Vec<Row>, body: f32, known: &HashSet<String>, layout: &mut Layout) {
    let edge = |far: fn(f32, f32) -> f32, start: f32, x: fn(&Word) -> f32| {
        rows.iter()
            .flat_map(|r| &r.segments)
            .flat_map(|s| &s.words)
            .map(x)
            .fold(start, far)
    };
    let left = edge(f32::min, f32::MAX, |w| w.x);
    let right = edge(f32::max, 0.0, Word::right);
    let lines: Vec<Line> = rows.iter().map(|r| line(r, body)).collect();
    let mut pitches: Vec<f32> = lines
        .windows(2)
        .map(|p| p[1].middle - p[0].middle)
        .collect();
    pitches.sort_by(f32::total_cmp);
    let pitch = pitches.get(pitches.len() / 2).copied().unwrap_or(f32::MAX);

    let mut open = Open::Nothing;
    let mut before: Option<Line> = None;
    let mut item_left = 0.0;
    let mut at = 0;
    while at < rows.len() {
        if let Some((count, block)) = table::find(&rows[at..], body) {
            close(&mut open, &mut layout.blocks);
            for row in &rows[at..at + count] {
                note(row, &mut layout.words);
            }
            layout.blocks.push(block);
            before = None;
            at += count;
            continue;
        }
        let (row, now) = (&rows[at], lines[at]);
        at += 1;
        note(row, &mut layout.words);
        let words: Vec<&str> = row
            .segments
            .iter()
            .flat_map(|s| &s.words)
            .map(|w| w.text.as_str())
            .collect();
        let text = words.join(" ");
        // Further down than the usual line, or with other letters: something new starts.
        let apart = before.is_none_or(|b| {
            let usual = pitch.min(b.size.max(now.size) * 1.6);
            now.middle - b.middle > (usual * 1.35).max(b.size.max(now.size) * 1.45)
                || (now.size / b.size - 1.0).abs() > 0.25
        });
        let ratio = now.size / body;
        if ratio >= 1.25 && words.len() <= 15 && text.chars().any(char::is_alphabetic) {
            let level = match ratio {
                r if r >= 1.8 => 1,
                r if r >= 1.45 => 2,
                _ => 3,
            };
            match &mut open {
                Open::Heading(same, all) if *same == level && !apart => {
                    all.push(' ');
                    all.push_str(&text);
                }
                _ => {
                    close(&mut open, &mut layout.blocks);
                    open = Open::Heading(level, text);
                }
            }
        } else if let Some(item) = item(&text, &rows, at - 1, &open) {
            item_left = now.left;
            match &mut open {
                Open::List(items) if !apart => items.push(item),
                _ => {
                    close(&mut open, &mut layout.blocks);
                    open = Open::List(vec![item]);
                }
            }
        } else {
            match &mut open {
                Open::List(items) if !apart && now.left > item_left + body * 0.5 => {
                    let last = items.last_mut().expect("a list has items");
                    join(last, &text, known);
                }
                Open::Text(all) if !apart => {
                    let prior = before.expect("an open paragraph has a line");
                    // The next word would have fitted, so the line was ended on purpose.
                    // Lines of a word or two, as in a menu, are not running text.
                    let full = prior.words >= 4
                        && prior.right + now.first > right
                        && prior.right - prior.left > (right - left) * 0.5;
                    let code = all.ends_with([';', '{', '}']);
                    if full && !code && now.left < prior.left + body * 0.8 {
                        join(all, &text, known);
                    } else {
                        all.push('\n');
                        let indent = ((now.left - left) / (body * 0.5)).round() as usize;
                        if now.left - left > body {
                            all.push_str(&" ".repeat(indent));
                        }
                        all.push_str(&text);
                    }
                }
                _ => {
                    close(&mut open, &mut layout.blocks);
                    open = Open::Text(text);
                }
            }
        }
        before = Some(now);
    }
    close(&mut open, &mut layout.blocks);
}

fn note(row: &Row, words: &mut String) {
    let all: Vec<&str> = row
        .segments
        .iter()
        .flat_map(|s| &s.words)
        .map(|w| w.text.as_str())
        .collect();
    if !words.is_empty() {
        words.push('\n');
    }
    words.push_str(&all.join(" "));
}

fn line(row: &Row, body: f32) -> Line {
    let words = || row.segments.iter().flat_map(|s| &s.words);
    let mut sizes: Vec<f32> = words().map(|w| w.size).filter(|s| *s > 0.0).collect();
    sizes.sort_by(f32::total_cmp);
    let top = words().map(|w| w.y).fold(f32::MAX, f32::min);
    let bottom = words().map(Word::bottom).fold(0.0, f32::max);
    Line {
        left: words().map(|w| w.x).fold(f32::MAX, f32::min),
        right: words().map(Word::right).fold(0.0, f32::max),
        middle: (top + bottom) / 2.0,
        size: sizes.get(sizes.len() / 2).copied().unwrap_or(body),
        first: words().next().map_or(0.0, |w| w.width) + body * 0.3,
        words: words().count(),
    }
}

/// The text of a list item: without its bullet, with its number.
fn item(text: &str, rows: &[Row], at: usize, open: &Open) -> Option<String> {
    if let Some(rest) = text.strip_prefix(BULLETS) {
        return Some(rest.trim_start().to_owned()).filter(|r| !r.is_empty());
    }
    let dash = ["- ", "– ", "* "].iter().find_map(|m| text.strip_prefix(m));
    if let Some(rest) = dash {
        return Some(rest.to_owned());
    }
    // One numbered line can be a date or a chapter; two make a list.
    let next = || {
        let row = rows.get(at + 1)?;
        Some(numbered(&row.segments[0].words[0].text))
    };
    let first = text.split(' ').next()?;
    let listed = matches!(open, Open::List(_)) || next() == Some(true);
    (numbered(first) && listed && first.len() < text.len()).then(|| text.to_owned())
}

fn numbered(word: &str) -> bool {
    let Some(mark) = word.strip_suffix(['.', ')']) else {
        return false;
    };
    (1..=2).contains(&mark.len()) && mark.chars().all(|c| c.is_ascii_digit())
        || mark.len() == 1 && word.ends_with(')') && mark.chars().all(char::is_alphabetic)
}

/// Adds the next line of the same paragraph.
fn join(text: &mut String, next: &str, known: &HashSet<String>) {
    let last = text.rsplit([' ', '\n']).next().unwrap_or_default();
    let split = last.ends_with('-') && last.len() > 1 && next.starts_with(char::is_lowercase);
    if !split {
        text.push(' ');
    } else {
        // The hyphen goes only when the page also has the word written as one.
        let whole = bare(&format!(
            "{}{}",
            &last[..last.len() - 1],
            next.split(' ').next().unwrap_or_default()
        ));
        if known.contains(&whole) {
            text.pop();
        }
    }
    text.push_str(next);
}
