//! Blocks as Markdown and back. The user corrects text as Markdown, and the vision model answers in
//! it, so this reads headings, lists, tables and paragraphs, and leaves everything else as text.
use super::{checks, even, facts, file_name, Block, Result, MADE_BY};
use crate::recording::length_text;

pub(super) fn file(result: &Result) -> String {
    let shown = result.shown();
    let mut out = format!("---\nmade_by: {MADE_BY}\n");
    let mut line = |name: &str, value: String| out.push_str(&format!("{name}: {value}\n"));
    line("file", quoted(&file_name(&result.original)));
    line("made_at", super::time_text(result.made.time_ms));
    line("engines", list(&result.made.engines));
    line("reviewed", result.reviewed.to_string());
    let open = checks(result);
    if !open.is_empty() {
        line("checks", list(&open));
    }
    for (name, text) in facts(shown) {
        line(name, quoted(text));
    }
    if !shown.tags.is_empty() {
        line("tags", list(&shown.tags));
    }
    if !shown.fields.is_empty() {
        line("fields", String::new());
        for field in &shown.fields {
            // JSON is valid YAML.
            line(
                &format!("  {}", quoted(&field.name)),
                field.value.to_string(),
            );
        }
    }
    out.push_str("---\n\n");
    let many = shown.pages.len() > 1;
    for page in &shown.pages {
        if many {
            out.push_str(&format!("<!-- page {} -->\n\n", page.number));
        }
        let text = write(&page.blocks);
        if !text.is_empty() {
            out.push_str(&text);
            out.push('\n');
        }
    }
    for s in &shown.segments {
        out.push_str(&format!("**[{}]** ", length_text(s.from_ms)));
        if !s.speaker.is_empty() {
            out.push_str(&format!("*{}:* ", s.speaker));
        }
        out.push_str(&format!("{}\n\n", s.text));
    }
    out
}

/// A YAML string: JSON strings are valid YAML.
fn quoted(text: &str) -> String {
    serde_json::to_string(text).unwrap_or_default()
}

fn list(items: &[String]) -> String {
    let items: Vec<_> = items.iter().map(|i| quoted(i)).collect();
    format!("[{}]", items.join(", "))
}

pub fn write(blocks: &[Block]) -> String {
    let one = |block: &Block| match block {
        Block::Heading { level, text } => {
            let marks = "#".repeat(usize::from((*level).clamp(1, 6)));
            format!("{marks} {}\n", text.replace('\n', " "))
        }
        Block::Text { text } => format!("{}\n", text.trim_end()),
        Block::List { items } => {
            let item = |i: &String| format!("- {}\n", i.replace('\n', " "));
            items.iter().map(item).collect()
        }
        Block::Table { head, rows } => table(*head, rows),
    };
    blocks.iter().map(one).collect::<Vec<_>>().join("\n")
}

fn table(head: bool, rows: &[Vec<String>]) -> String {
    let rows = even(rows);
    let Some(width) = rows.first().map(Vec::len) else {
        return String::new();
    };
    let line = |cells: &[String]| {
        let cell = |c: &String| c.replace('|', "\\|").replace('\n', "<br>");
        format!(
            "| {} |\n",
            cells.iter().map(cell).collect::<Vec<_>>().join(" | ")
        )
    };
    // Markdown has no table without a head, so it gets an empty one.
    let (first, rest) = match head {
        true => (rows[0].clone(), &rows[1..]),
        false => (vec![String::new(); width], &rows[..]),
    };
    let mut out = line(&first);
    out.push_str(&format!("|{}\n", " --- |".repeat(width)));
    out.extend(rest.iter().map(|row| line(row)));
    out
}

pub fn read(text: &str) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut paragraph: Vec<&str> = Vec::new();
    let mut items: Vec<String> = Vec::new();
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut code = false;
    for line in text.lines() {
        let line = line.trim_end();
        let bare = line.trim_start();
        if bare.starts_with("```") {
            // The fence itself is not in the picture.
            end(&mut blocks, &mut paragraph, &mut items, &mut rows);
            code = !code;
            continue;
        }
        if code {
            paragraph.push(line);
        } else if let Some(row) = cells(bare) {
            end(&mut blocks, &mut paragraph, &mut items, &mut Vec::new());
            rows.push(row);
        } else if let Some(item) = item(bare) {
            end(&mut blocks, &mut paragraph, &mut Vec::new(), &mut rows);
            items.push(item.to_owned());
        } else if let Some((level, text)) = heading(bare) {
            end(&mut blocks, &mut paragraph, &mut items, &mut rows);
            let text = text.to_owned();
            blocks.push(Block::Heading { level, text });
        } else if bare.is_empty() {
            end(&mut blocks, &mut paragraph, &mut items, &mut rows);
        } else {
            end(&mut blocks, &mut Vec::new(), &mut items, &mut rows);
            paragraph.push(line);
        }
    }
    end(&mut blocks, &mut paragraph, &mut items, &mut rows);
    blocks
}

fn end(
    blocks: &mut Vec<Block>,
    paragraph: &mut Vec<&str>,
    items: &mut Vec<String>,
    rows: &mut Vec<Vec<String>>,
) {
    if !paragraph.is_empty() {
        let text = std::mem::take(paragraph).join("\n");
        blocks.push(Block::Text { text });
    }
    if !items.is_empty() {
        let items = std::mem::take(items);
        blocks.push(Block::List { items });
    }
    if !rows.is_empty() {
        let mut rows = std::mem::take(rows);
        let is_rule = |row: &Vec<String>| {
            let dashes = |c: &String| c.contains('-') && c.chars().all(|c| "-: ".contains(c));
            !row.is_empty() && row.iter().all(dashes)
        };
        let mut head = rows.get(1).is_some_and(is_rule);
        rows.retain(|row| !is_rule(row));
        if head && rows.first().is_some_and(|r| r.iter().all(String::is_empty)) {
            rows.remove(0);
            head = false;
        }
        let rows = even(&rows);
        if !rows.is_empty() {
            blocks.push(Block::Table { head, rows });
        }
    }
}

fn heading(line: &str) -> Option<(u8, &str)> {
    let level = line.bytes().take_while(|b| *b == b'#').count();
    let text = line[level..].strip_prefix(' ')?.trim();
    ((1..=6).contains(&level) && !text.is_empty()).then_some((level as u8, text))
}

fn item(line: &str) -> Option<&str> {
    ["- ", "* ", "• "]
        .iter()
        .find_map(|mark| line.strip_prefix(mark))
        .map(str::trim)
}

fn cells(line: &str) -> Option<Vec<String>> {
    let inside = line.strip_prefix('|')?.strip_suffix('|')?;
    let mut cells = vec![String::new()];
    let mut signs = inside.chars().peekable();
    while let Some(sign) = signs.next() {
        match sign {
            '\\' if signs.peek() == Some(&'|') => {
                signs.next();
                cells.last_mut()?.push('|');
            }
            '|' => cells.push(String::new()),
            _ => cells.last_mut()?.push(sign),
        }
    }
    Some(
        cells
            .iter()
            .map(|c| c.trim().replace("<br>", "\n"))
            .collect(),
    )
}
