//! Finds likely keys in an uploader file and replaces them with `{secret:...}`.
//! A wrong guess is harmless: the value is then stored more safely than needed.
use super::ImportedSecret;
use crate::{secret::Secret, template::syntax::Node, text::one_line};
use percent_encoding::percent_decode_str;
use toml::{Table, Value};

const NAMES: &[&str] = &[
    "key",
    "token",
    "secret",
    "auth",
    "pass",
    "pwd",
    "credential",
    "session",
    "cookie",
    "signature",
    "bearer",
    "client-id",
    "client_id",
    "clientid",
    "webhook",
];
const SCHEMES: &[&str] = &[
    "bearer",
    "basic",
    "token",
    "client-id",
    "key",
    "apikey",
    "bot",
    "digest",
];
const ORDINARY: &[&str] = &[
    "true", "false", "yes", "no", "on", "off", "0", "1", "null", "none",
];

/// The same limit as for settings in a manifest.
const MOST: usize = 50;

#[derive(Default)]
pub(super) struct Separator {
    found: Vec<ImportedSecret>,
    /// There were more than a plugin can have. The import must stop.
    pub overfull: bool,
}

fn is_secret_name(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    NAMES.iter().any(|n| name.contains(n))
}

/// Long, mixed and without spaces: more likely a key than a word.
fn looks_random(text: &str) -> bool {
    text.len() >= 20
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-=+.:".contains(&b))
        && text.bytes().any(|b| b.is_ascii_digit())
        && text.bytes().any(|b| b.is_ascii_alphabetic())
}

impl Separator {
    /// The value of a header, parameter, argument or JSON field.
    pub fn field(&mut self, name: &str, nodes: &mut Vec<Node>) {
        let likely = is_secret_name(name);
        let mut out = Vec::new();
        for node in nodes.drain(..) {
            match node {
                Node::Text(text) => {
                    // Keep "Bearer " readable and hide only what follows it.
                    let trimmed = text.trim_start();
                    let scheme = trimmed.split(' ').next().unwrap_or("");
                    let start = if SCHEMES.contains(&scheme.to_ascii_lowercase().as_str())
                        && trimmed.len() > scheme.len()
                    {
                        text.len() - trimmed.len() + scheme.len() + 1
                    } else {
                        0
                    };
                    let (open, value) = text.split_at(start);
                    let ordinary = ORDINARY.contains(&value.trim().to_ascii_lowercase().as_str());
                    let has_text = value.chars().any(char::is_alphanumeric);
                    if (likely && has_text && !ordinary)
                        || looks_random(value.trim())
                        || self.holds_known(value)
                    {
                        if !open.is_empty() {
                            out.push(Node::Text(open.into()));
                        }
                        out.push(self.replace(name, value));
                    } else {
                        out.push(Node::Text(text));
                    }
                }
                Node::Call {
                    name: function,
                    mut arguments,
                } => {
                    // The only values that can carry an author's own key in a request.
                    if function == "base64" || function == "random" {
                        arguments.iter_mut().for_each(|a| self.field(name, a));
                    }
                    out.push(Node::Call {
                        name: function,
                        arguments,
                    });
                }
            }
        }
        *nodes = out;
    }

    /// The path and query of the request address.
    pub fn address(&mut self, nodes: &mut Vec<Node>) {
        let mut out = Vec::new();
        let mut query = false;
        let mut name = String::new();
        for (index, node) in nodes.drain(..).enumerate() {
            let Node::Text(text) = node else {
                out.push(node);
                continue;
            };
            let mut rest = text.as_str();
            if index == 0 {
                // The server name must stay readable.
                let start = rest.find("://").map_or(0, |at| at + 3);
                let end = rest[start..]
                    .find(['/', '?'])
                    .map_or(rest.len(), |at| start + at);
                out.push(Node::Text(rest[..end].into()));
                rest = &rest[end..];
            }
            while !rest.is_empty() {
                let end = rest.find(['/', '?', '&', '=']).unwrap_or(rest.len());
                let (piece, after) = rest.split_at(end);
                let value = percent_decode_str(piece).decode_utf8_lossy().into_owned();
                let ordinary = ORDINARY.contains(&value.to_ascii_lowercase().as_str());
                let named = query && is_secret_name(&name) && !value.is_empty() && !ordinary;
                if named || looks_random(&value) || self.holds_known(&value) {
                    let label = if name.is_empty() {
                        "address key"
                    } else {
                        name.as_str()
                    };
                    out.push(self.replace(label, &value));
                } else {
                    out.push(Node::Text(piece.into()));
                }
                let mut mark = after.chars();
                match mark.next() {
                    Some('?') => query = true,
                    Some('=') if query && name.is_empty() => name = value,
                    Some('&') => name.clear(),
                    _ => {}
                }
                out.push(Node::Text(
                    after[..after.len() - mark.as_str().len()].into(),
                ));
                rest = mark.as_str();
            }
        }
        // Neighbouring texts belong together; the manifest expects the server in the first one.
        for node in out {
            match (nodes.last_mut(), node) {
                (Some(Node::Text(last)), Node::Text(text)) => last.push_str(&text),
                (_, Node::Text(text)) if text.is_empty() => {}
                (_, node) => nodes.push(node),
            }
        }
    }

    /// The same key can also stand in a field with an ordinary name.
    fn holds_known(&self, text: &str) -> bool {
        self.found
            .iter()
            .any(|s| s.value.expose().len() >= 6 && text.contains(s.value.expose()))
    }

    fn replace(&mut self, name: &str, value: &str) -> Node {
        let known = self.found.iter().find(|s| s.value.expose() == value);
        let field = match known {
            Some(secret) => secret.field.clone(),
            None => self.add(name, value),
        };
        Node::Call {
            name: "secret".into(),
            arguments: vec![vec![Node::Text(field)]],
        }
    }

    fn add(&mut self, name: &str, value: &str) -> String {
        if self.found.len() >= MOST {
            self.overfull = true;
            return String::new();
        }
        let clean = |c: char| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        };
        let base: String = name.chars().map(clean).take(40).collect();
        let base = if base.is_empty() { "key".into() } else { base };
        let taken = |id: &str| self.found.iter().any(|s| s.field == id);
        let numbered = (2..).map(|n| format!("{base}_{n}"));
        let field = std::iter::once(base.clone())
            .chain(numbered)
            .find(|id| !taken(id));
        let field = field.unwrap_or_default();
        let label = one_line(name, 50);
        let label = if label.is_empty() {
            "Key".into()
        } else {
            label
        };
        self.found.push(ImportedSecret {
            field: field.clone(),
            label,
            value: Secret::new(value),
        });
        field
    }

    /// A key in the link would be shared with everyone who gets the link.
    pub fn appears_in(&self, nodes: &[Node]) -> bool {
        nodes.iter().any(|node| match node {
            Node::Text(text) => {
                let plain = percent_decode_str(text).decode_utf8_lossy();
                self.found
                    .iter()
                    .map(|s| s.value.expose())
                    .any(|s| s.len() >= 6 && (text.contains(s) || plain.contains(s)))
            }
            Node::Call { arguments, .. } => arguments.iter().any(|a| self.appears_in(a)),
        })
    }

    pub fn settings(&self) -> Vec<Value> {
        let setting = |s: &ImportedSecret| {
            let mut table = Table::new();
            table.insert("id".into(), s.field.as_str().into());
            table.insert("type".into(), "secret".into());
            table.insert("label".into(), s.label.as_str().into());
            table.into()
        };
        self.found.iter().map(setting).collect()
    }

    pub fn finish(self) -> Vec<ImportedSecret> {
        self.found
    }
}
