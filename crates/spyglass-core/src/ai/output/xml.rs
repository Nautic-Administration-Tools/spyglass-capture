//! The same content as the JSON, as XML 1.0.
use super::{checks, facts, file_name, time_text, Block, Result, MADE_BY};
use serde_json::Value;

pub(super) fn file(result: &Result) -> String {
    let shown = result.shown();
    let mut x = Xml(String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n"));
    x.open("document", &[("made_by", MADE_BY), ("version", "1")]);
    x.leaf("file", &file_name(&result.original));
    x.leaf("sha256", &result.sha256);
    x.leaf("made_at", &time_text(result.made.time_ms));
    x.all("engines", "engine", &result.made.engines);
    x.leaf("reviewed", if result.reviewed { "true" } else { "false" });
    x.all("checks", "check", &checks(result));
    for (name, text) in facts(shown) {
        x.leaf(name, text);
    }
    x.all("tags", "tag", &shown.tags);
    if !shown.fields.is_empty() {
        x.open("fields", &[]);
        for field in &shown.fields {
            x.open("field", &[("name", &field.name)]);
            x.value(&field.value);
            x.close("field");
        }
        x.close("fields");
    }
    for page in &shown.pages {
        x.open("page", &[("number", &page.number.to_string())]);
        page.blocks.iter().for_each(|b| x.block(b));
        x.close("page");
    }
    if !shown.segments.is_empty() {
        x.open("transcript", &[]);
        for s in &shown.segments {
            let (from, to) = (s.from_ms.to_string(), s.to_ms.to_string());
            let at = [
                ("from_ms", from.as_str()),
                ("to_ms", &to),
                ("speaker", &s.speaker),
            ];
            x.with("said", &at, &s.text);
        }
        x.close("transcript");
    }
    x.close("document");
    x.0
}

struct Xml(String);

impl Xml {
    fn open(&mut self, name: &str, attributes: &[(&str, &str)]) {
        self.start(name, attributes);
        self.0.push('\n');
    }
    fn start(&mut self, name: &str, attributes: &[(&str, &str)]) {
        self.0.push_str(&format!("<{name}"));
        for (key, value) in attributes {
            self.0.push_str(&format!(" {key}=\"{}\"", safe(value)));
        }
        self.0.push('>');
    }
    fn close(&mut self, name: &str) {
        self.0.push_str(&format!("</{name}>\n"));
    }
    fn leaf(&mut self, name: &str, text: &str) {
        self.with(name, &[], text);
    }
    fn with(&mut self, name: &str, attributes: &[(&str, &str)], text: &str) {
        self.start(name, attributes);
        self.0.push_str(&safe(text));
        self.close(name);
    }
    fn all(&mut self, name: &str, each: &str, items: &[String]) {
        if !items.is_empty() {
            self.open(name, &[]);
            items.iter().for_each(|i| self.leaf(each, i));
            self.close(name);
        }
    }

    fn block(&mut self, block: &Block) {
        match block {
            Block::Heading { level, text } => {
                self.with("heading", &[("level", &level.to_string())], text)
            }
            Block::Text { text } => self.leaf("text", text),
            Block::List { items } => self.all("list", "item", items),
            Block::Table { head, rows } => {
                self.open("table", &[("head", if *head { "true" } else { "false" })]);
                rows.iter().for_each(|row| self.all("row", "cell", row));
                self.close("table");
            }
        }
    }

    fn value(&mut self, value: &Value) {
        match value {
            Value::Null => {}
            Value::String(text) => self.leaf("value", text),
            Value::Array(items) => items.iter().for_each(|item| self.value(item)),
            Value::Object(parts) => {
                self.open("row", &[]);
                for (name, part) in parts {
                    self.open("cell", &[("name", name)]);
                    self.value(part);
                    self.close("cell");
                }
                self.close("row");
            }
            other => self.leaf("value", &other.to_string()),
        }
    }
}

/// Without the signs that XML 1.0 forbids: one of them makes the whole file unreadable.
fn safe(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for sign in text.chars() {
        match sign {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\n' | '\t' => out.push(sign),
            '\r' | '\u{0}'..='\u{1f}' | '\u{fffe}' | '\u{ffff}' => {}
            _ => out.push(sign),
        }
    }
    out
}
