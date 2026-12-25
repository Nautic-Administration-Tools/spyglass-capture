//! The `{name:argument|argument}` notation, before names get a meaning.
//! A backslash makes `{`, `}`, `|` and `\` ordinary characters.

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Node {
    Text(String),
    Call {
        name: String,
        arguments: Vec<Vec<Node>>,
    },
}

const DEEPEST: usize = 8;

pub(crate) fn parse(source: &str) -> Result<Vec<Node>, String> {
    let mut parser = Parser {
        rest: source.chars().peekable(),
    };
    parser.nodes(0)
}

struct Parser<'a> {
    rest: std::iter::Peekable<std::str::Chars<'a>>,
}

impl Parser<'_> {
    /// At depth 0 this reads to the end; inside a value it stops before `|` or `}`.
    fn nodes(&mut self, depth: usize) -> Result<Vec<Node>, String> {
        if depth > DEEPEST {
            return Err("has too many values inside each other".into());
        }
        let mut nodes = Vec::new();
        let mut text = String::new();
        while let Some(&c) = self.rest.peek() {
            match c {
                '}' if depth == 0 => {
                    return Err("has a } without {. Write \\} for the character itself".into())
                }
                '}' | '|' if depth > 0 => break,
                '{' => {
                    self.rest.next();
                    if !text.is_empty() {
                        nodes.push(Node::Text(std::mem::take(&mut text)));
                    }
                    nodes.push(self.call(depth)?);
                }
                '\\' => {
                    self.rest.next();
                    match self.rest.peek() {
                        Some(&next) if "{}|\\".contains(next) => {
                            self.rest.next();
                            text.push(next);
                        }
                        // Keeps a pattern such as \d readable.
                        _ => text.push('\\'),
                    }
                }
                _ => {
                    self.rest.next();
                    text.push(c);
                }
            }
        }
        if !text.is_empty() {
            nodes.push(Node::Text(text));
        }
        Ok(nodes)
    }

    fn call(&mut self, depth: usize) -> Result<Node, String> {
        let mut name = String::new();
        let is_name = |c: &char| c.is_ascii_alphanumeric() || *c == '_';
        while let Some(c) = self.rest.next_if(is_name) {
            name.push(c.to_ascii_lowercase());
        }
        if name.is_empty() {
            return Err("has a { without a name. Write \\{ for the character itself".into());
        }
        let mut arguments = Vec::new();
        loop {
            match self.rest.next() {
                Some('}') => return Ok(Node::Call { name, arguments }),
                Some(':') if arguments.is_empty() => arguments.push(self.nodes(depth + 1)?),
                Some('|') if !arguments.is_empty() => arguments.push(self.nodes(depth + 1)?),
                _ => return Err(format!("has a {{{name} that is not closed correctly")),
            }
        }
    }
}

/// The number of inserted values called `wanted`, also inside others. Empty means all.
pub(crate) fn count(nodes: &[Node], wanted: &str) -> usize {
    let of = |node: &Node| match node {
        Node::Text(_) => 0,
        Node::Call { name, arguments } => {
            let inner: usize = arguments.iter().map(|a| count(a, wanted)).sum();
            inner + (wanted.is_empty() || name == wanted) as usize
        }
    };
    nodes.iter().map(of).sum()
}

pub(crate) fn write(nodes: &[Node]) -> String {
    let mut out = String::new();
    for node in nodes {
        match node {
            Node::Text(text) => out += &escape(text),
            Node::Call { name, arguments } => {
                out.push('{');
                out += name;
                for (index, argument) in arguments.iter().enumerate() {
                    out.push(if index == 0 { ':' } else { '|' });
                    out += &write(argument);
                }
                out.push('}');
            }
        }
    }
    out
}

pub(crate) fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if "{}|\\".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_back_what_it_read() {
        for source in [
            "plain",
            "https://a/{random:x|y}/{json:files[0].url}",
            r"{regex:a\{2\}\|b\\d|1}",
            "Basic {base64:{secret:user}:{secret:pass}}",
            r"\{\}",
        ] {
            let nodes = parse(source).unwrap();
            assert_eq!(parse(&write(&nodes)).unwrap(), nodes, "{source}");
            assert_eq!(write(&nodes), source);
        }
    }

    #[test]
    fn refuses_broken_notation() {
        for source in ["{", "}", "{a", "{:x}", "{a|b}", "a } b", &"{a:".repeat(50)] {
            assert!(parse(source).is_err(), "{source}");
        }
    }
}
