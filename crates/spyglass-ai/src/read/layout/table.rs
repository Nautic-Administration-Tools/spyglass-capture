//! Three or more rows whose short cells stand under each other. When unsure it stays text.
use super::order::{Row, Segment};
use spyglass_core::ai::Block;

/// A table that starts at the first row: how many rows it takes, and the block.
pub(super) fn find(rows: &[Row], body: f32) -> Option<(usize, Block)> {
    let mut count = 0;
    let mut bottom = f32::MAX;
    for row in rows {
        let top = row
            .segments
            .iter()
            .map(Segment::top)
            .fold(f32::MAX, f32::min);
        if row.segments.len() < 2 || top - bottom > body * 2.5 {
            break;
        }
        bottom = row.segments.iter().map(Segment::bottom).fold(0.0, f32::max);
        count += 1;
    }
    // Rows that do not fit end the table rather than spoil it.
    (3..=count)
        .rev()
        .find_map(|n| table(&rows[..n], body).map(|t| (n, t)))
}

/// Where each column starts. One long cell can bridge the space to the next column, but the other
/// cells of that column still start under each other.
fn starts(rows: &[Row], columns: &[(f32, f32)], body: f32) -> Vec<f32> {
    let mut starts: Vec<f32> = columns.iter().map(|c| c.0).collect();
    let mut lefts: Vec<f32> = rows
        .iter()
        .flat_map(|r| &r.segments)
        .map(Segment::left)
        .collect();
    lefts.sort_by(f32::total_cmp);
    for group in lefts.chunk_by(|a, b| b - a < body * 0.25) {
        let left = group[0];
        let known = starts.iter().any(|s| (s - left).abs() < body);
        if group.len() * 2 >= rows.len().max(6) && !known {
            starts.push(left);
        }
    }
    starts.sort_by(f32::total_cmp);
    starts
}

fn table(rows: &[Row], body: f32) -> Option<Block> {
    let mut spans: Vec<(f32, f32)> = rows
        .iter()
        .flat_map(|r| &r.segments)
        .map(|s| (s.left(), s.right()))
        .collect();
    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut columns: Vec<(f32, f32)> = Vec::new();
    for (from, to) in spans {
        match columns.last_mut() {
            Some(column) if from - column.1 < body * 0.8 => column.1 = column.1.max(to),
            _ => columns.push((from, to)),
        }
    }
    let starts = starts(rows, &columns, body);
    let mut words: Vec<usize> = rows
        .iter()
        .flat_map(|r| &r.segments)
        .map(|s| s.words.len())
        .collect();
    words.sort_unstable();
    if starts.len() < 2 || words[words.len() / 2] > 4 {
        return None;
    }
    let mut cells = Vec::new();
    for row in rows {
        let mut line = vec![String::new(); starts.len()];
        let mut filled = 0;
        for segment in &row.segments {
            let of = |x: f32| starts.iter().rposition(|s| *s <= x + body * 0.4);
            let mut at = of(segment.left())?;
            for word in &segment.words {
                // A long cell can touch the next column, whose cells start under each other.
                let next = of(word.x).unwrap_or(at);
                if next > at && (word.x - starts[next]).abs() <= body * 0.4 {
                    at = next;
                }
                filled += usize::from(line[at].is_empty());
                if !line[at].is_empty() {
                    line[at].push(' ');
                }
                line[at].push_str(&word.text);
            }
        }
        // Two columns that merged into one leave rows with a single cell.
        if filled < 2 {
            return None;
        }
        cells.push(line);
    }
    // A few cells that stand at the other side of their column look like a column of their own.
    let mut at = 1;
    while at < cells[0].len() && cells[0].len() > 2 {
        let filled = |row: &&Vec<String>, at: usize| !row[at].is_empty();
        let few = cells.iter().filter(|row| filled(row, at)).count() * 5 <= cells.len();
        let both = |row: &Vec<String>| filled(&row, at) && filled(&row, at - 1);
        if !few || cells.iter().any(both) {
            at += 1;
            continue;
        }
        for row in &mut cells {
            let cell = row.remove(at);
            row[at - 1].push_str(&cell);
        }
    }
    // A list with a wide space after its marks is not a table.
    let mark = |cell: &String| !cell.chars().any(char::is_alphabetic) && cell.len() <= 3;
    if starts.len() == 2 && cells.iter().all(|row| mark(&row[0])) {
        return None;
    }
    let number = |cell: &String| cell.starts_with(|c: char| c.is_ascii_digit());
    let head = !cells[0].iter().any(number);
    Some(Block::Table { head, rows: cells })
}
