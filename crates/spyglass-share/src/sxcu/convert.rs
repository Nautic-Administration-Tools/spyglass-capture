//! Both notations of the format, and its `%` name tokens.
use super::{refuse, secrets::Separator};
use crate::template::{
    syntax::{self, Node},
    Place,
};
use spyglass_core::registry::Problem;
use toml::Value;

const SUPPORTED: &[&str] = &[
    "json",
    "regex",
    "response",
    "responseurl",
    "header",
    "filename",
    "input",
    "base64",
    "random",
];
const LATER: &[&str] = &["xml", "select", "inputbox", "prompt", "outputbox"];

/// Token, our value and its argument.
const TOKENS: &[(&str, &str, &str)] = &[
    ("yy", "time", "year2"),
    ("y", "time", "year"),
    ("mo", "time", "month"),
    ("d", "time", "day"),
    ("h", "time", "hour"),
    ("mi", "time", "minute"),
    ("s", "time", "second"),
    ("ms", "time", "millisecond"),
    ("unix", "time", "unix"),
    ("rn", "random_text", "digits"),
    ("ra", "random_text", "letters"),
    ("rx", "random_text", "hex"),
    ("guid", "random_text", "uuid"),
];
const OTHER_TOKENS: &[&str] = &[
    "t",
    "pn",
    "mon",
    "mon2",
    "w",
    "w2",
    "wy",
    "pm",
    "i",
    "ia",
    "iAa",
    "ib",
    "ix",
    "rna",
    "radjective",
    "ranimal",
    "remoji",
    "rf",
    "width",
    "height",
    "un",
    "uln",
    "cn",
    "n",
];

/// Characters for private use that stand for inserted values while JSON is parsed.
const OPEN: char = '\u{E000}';
const CLOSE: char = '\u{E001}';

pub(super) struct Converter<'a> {
    pub old: bool,
    pub patterns: &'a [String],
}

impl Converter<'_> {
    /// `address`: a `%` with two hexadecimal digits is part of the address, not a name token.
    pub fn request(&self, part: &str, text: &str, address: bool) -> Result<Vec<Node>, Problem> {
        let nodes = self.functions(part, text)?;
        tokens(nodes, address).map_err(|e| refuse(part, e))
    }

    pub fn response(&self, part: &str, text: &str) -> Result<Vec<Node>, Problem> {
        self.functions(part, text)
    }

    fn functions(&self, part: &str, text: &str) -> Result<Vec<Node>, Problem> {
        let nodes = if self.old {
            old_notation(text)
        } else {
            syntax::parse(text)
        };
        let mut nodes = nodes.map_err(|e| refuse(part, e))?;
        self.check(&mut nodes).map_err(|e| refuse(part, e))?;
        Ok(nodes)
    }

    fn check(&self, nodes: &mut [Node]) -> Result<(), String> {
        for node in nodes {
            let Node::Call { name, arguments } = node else {
                continue;
            };
            if LATER.contains(&name.as_str()) {
                return Err(format!("uses \"{name}\", which is not supported yet"));
            }
            // A count such as %ra{10} looks like a value; tokens() handles it.
            let count = arguments.is_empty() && name.bytes().all(|b| b.is_ascii_digit());
            if !SUPPORTED.contains(&name.as_str()) && !count {
                return Err(format!("uses \"{name}\", which is not known"));
            }
            if self.old && name == "regex" && !self.patterns.is_empty() {
                self.listed_pattern(arguments)?;
            }
            for argument in arguments {
                self.check(argument)?;
            }
        }
        Ok(())
    }

    /// Older files keep patterns in a list and refer to them by number: `$regex:1|2$`.
    fn listed_pattern(&self, arguments: &mut Vec<Vec<Node>>) -> Result<(), String> {
        let text = arguments
            .iter()
            .map(|a| match a.as_slice() {
                [Node::Text(text)] => text.as_str(),
                _ => "",
            })
            .collect::<Vec<_>>()
            .join("|");
        let (number, group) = match text.split_once(['|', ',']) {
            Some((number, group)) => (number, Some(group.to_string())),
            None => (text.as_str(), None),
        };
        // A pattern written in place is possible too.
        let Ok(number) = number.trim().parse::<usize>() else {
            return Ok(());
        };
        let pattern = number.checked_sub(1).and_then(|n| self.patterns.get(n));
        let pattern = pattern.ok_or(format!("uses pattern {number}, which is not in RegexList"))?;
        *arguments = vec![vec![Node::Text(pattern.clone())]];
        arguments.extend(group.map(|g| vec![Node::Text(g)]));
        Ok(())
    }

    /// The JSON is parsed first, so an inserted value can only ever be part of a text in it.
    pub fn json(&self, data: &str, separator: &mut Separator) -> Result<Value, Problem> {
        if data.contains([OPEN, CLOSE]) {
            return Err(refuse("Data", "contains characters that are not supported"));
        }
        let mut calls = Vec::new();
        let mut text = String::new();
        for node in self.request("Data", data, false)? {
            match node {
                Node::Text(part) => text += &part,
                call => {
                    text += &format!("{OPEN}{}{CLOSE}", calls.len());
                    calls.push(call);
                }
            }
        }
        let json: serde_json::Value = serde_json::from_str(&text).map_err(|_| {
            refuse(
                "Data",
                "is not correct JSON, or uses a value outside quotation marks",
            )
        })?;
        value("", &json, &calls, separator)
    }
}

fn value(
    name: &str,
    json: &serde_json::Value,
    calls: &[Node],
    separator: &mut Separator,
) -> Result<Value, Problem> {
    Ok(match json {
        serde_json::Value::Null => {
            return Err(refuse("Data", "contains null, which is not supported"))
        }
        serde_json::Value::Bool(flag) => (*flag).into(),
        serde_json::Value::Number(number) => match (number.as_i64(), number.as_f64()) {
            (Some(n), _) => n.into(),
            (None, Some(n)) if !number.is_u64() => n.into(),
            _ => return Err(refuse("Data", "contains a number that is too large")),
        },
        serde_json::Value::String(text) => {
            let mut nodes = restore(text, calls);
            separator.field(name, &mut nodes);
            super::checked("Data", &nodes, Place::Body)?
        }
        serde_json::Value::Array(items) => Value::Array(
            items
                .iter()
                .map(|i| value(name, i, calls, separator))
                .collect::<Result<_, _>>()?,
        ),
        serde_json::Value::Object(items) => {
            let mut table = toml::Table::new();
            for (key, item) in items {
                if key.contains(OPEN) {
                    return Err(refuse("Data", "uses a value in the name of a field"));
                }
                table.insert(key.clone(), value(key, item, calls, separator)?);
            }
            table.into()
        }
    })
}

fn restore(text: &str, calls: &[Node]) -> Vec<Node> {
    let mut nodes = Vec::new();
    for (index, piece) in text.split(OPEN).enumerate() {
        let rest = match piece.split_once(CLOSE) {
            Some((number, rest)) if index > 0 => {
                nodes.extend(
                    number
                        .parse()
                        .ok()
                        .and_then(|n: usize| calls.get(n))
                        .cloned(),
                );
                rest
            }
            _ => piece,
        };
        if !rest.is_empty() {
            nodes.push(Node::Text(rest.into()));
        }
    }
    nodes
}

pub(super) fn encode_literals(nodes: &mut [Node]) {
    for node in nodes {
        match node {
            Node::Text(text) => *text = crate::text::percent(text),
            Node::Call { name, arguments } if name == "random" => {
                arguments.iter_mut().for_each(|a| encode_literals(a))
            }
            Node::Call { .. } => {}
        }
    }
}

/// `$name$` and `$name:argument|argument$`. A lone `$` is ordinary text.
fn old_notation(source: &str) -> Result<Vec<Node>, String> {
    let mut nodes = Vec::new();
    let mut text = String::new();
    let mut rest = source;
    while let Some(at) = rest.find('$') {
        let (before, after) = (&rest[..at], &rest[at + 1..]);
        if let Some(before) = before.strip_suffix('\\') {
            text = text + before + "$";
            rest = after;
            continue;
        }
        text += before;
        let inner = after
            .split('$')
            .next()
            .filter(|i| i.len() < after.len())
            .unwrap_or("");
        let (name, argument) = match inner.split_once(':') {
            Some((name, argument)) => (name, Some(argument)),
            None => (inner, None),
        };
        let word = name.starts_with(|c: char| c.is_ascii_alphabetic())
            && name.bytes().all(|b| b.is_ascii_alphanumeric());
        if !word {
            text.push('$');
            rest = after;
            continue;
        }
        if !text.is_empty() {
            nodes.push(Node::Text(std::mem::take(&mut text)));
        }
        let plain = |t: &str| {
            if t.is_empty() {
                vec![]
            } else {
                vec![Node::Text(t.into())]
            }
        };
        let arguments = argument.map_or_else(Vec::new, |a| a.split('|').map(plain).collect());
        nodes.push(Node::Call {
            name: name.to_ascii_lowercase(),
            arguments,
        });
        rest = &after[inner.len() + 1..];
    }
    text += rest;
    if !text.is_empty() {
        nodes.push(Node::Text(text));
    }
    Ok(nodes)
}

fn tokens(nodes: Vec<Node>, address: bool) -> Result<Vec<Node>, String> {
    let mut out: Vec<Node> = Vec::new();
    for node in nodes {
        match node {
            Node::Text(text) => text_tokens(&text, address, &mut out)?,
            Node::Call { name, arguments } if name.bytes().all(|b| b.is_ascii_digit()) => {
                // Only correct directly after a random token that has no count yet.
                match out.last_mut() {
                    Some(Node::Call {
                        name: token,
                        arguments: kind,
                    }) if token == "random_text" && kind.len() == 1 && arguments.is_empty() => {
                        kind.push(vec![Node::Text(name)])
                    }
                    _ => return Err(format!("uses \"{name}\", which is not known")),
                }
            }
            Node::Call { name, arguments } => {
                let arguments = arguments
                    .into_iter()
                    .map(|a| tokens(a, address))
                    .collect::<Result<_, _>>()?;
                out.push(Node::Call { name, arguments });
            }
        }
    }
    Ok(out)
}

fn text_tokens(source: &str, address: bool, out: &mut Vec<Node>) -> Result<(), String> {
    let mut text = String::new();
    let mut rest = source;
    while let Some(at) = rest.find('%') {
        text += &rest[..at];
        rest = &rest[at + 1..];
        let encoded = rest.len() >= 2 && rest.bytes().take(2).all(|b| b.is_ascii_hexdigit());
        let names = TOKENS
            .iter()
            .map(|t| t.0)
            .chain(OTHER_TOKENS.iter().copied());
        let longest = names
            .filter(|n| rest.starts_with(n))
            .max_by_key(|n| n.len());
        let Some(name) = longest.filter(|_| !(address && encoded)) else {
            text.push('%');
            continue;
        };
        let Some((_, value, argument)) = TOKENS.iter().find(|t| t.0 == name) else {
            return Err(format!(
                "uses the name token %{name}, which is not supported"
            ));
        };
        rest = &rest[name.len()..];
        let mut arguments = vec![vec![Node::Text(argument.to_string())]];
        if let Some((count, after)) = rest.strip_prefix('{').and_then(|r| r.split_once('}')) {
            if *value == "random_text" && count.bytes().all(|b| b.is_ascii_digit()) {
                arguments.push(vec![Node::Text(count.into())]);
                rest = after;
            }
        }
        if !text.is_empty() {
            out.push(Node::Text(std::mem::take(&mut text)));
        }
        out.push(Node::Call {
            name: value.to_string(),
            arguments,
        });
    }
    text += rest;
    if !text.is_empty() {
        out.push(Node::Text(text));
    }
    Ok(())
}
