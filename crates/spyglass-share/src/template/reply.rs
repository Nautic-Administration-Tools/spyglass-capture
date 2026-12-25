//! Reads values out of a server's reply.
use super::{render, Part, Template};
use base64::{prelude::BASE64_STANDARD, Engine};
use std::{
    collections::BTreeMap,
    sync::atomic::{AtomicBool, Ordering},
};

/// A pattern can need time that grows with the square of this.
const SEARCHED: usize = 256 << 10;

/// It owns its content, because a slow pattern can outlive the wait for it.
pub(crate) struct Reply {
    pub body: String,
    /// Lower-case names.
    pub headers: Vec<(String, String)>,
    pub url: String,
    pub file_name: String,
    pub settings: BTreeMap<String, String>,
    /// Nobody waits for the result any more.
    pub stop: AtomicBool,
}

impl Reply {
    /// `None` when the reply does not hold a value that the template asks for.
    pub fn read(&self, template: &Template) -> Option<String> {
        let mut out = String::new();
        for part in &template.0 {
            if self.stop.load(Ordering::Relaxed) {
                return None;
            }
            out += &match part {
                Part::Text(text) => text.clone(),
                Part::FileName => crate::text::percent(&self.file_name),
                Part::Setting(id) => crate::text::percent(self.settings.get(id)?),
                Part::Response => self.body.trim().to_string(),
                Part::ResponseUrl => self.url.clone(),
                Part::Header(name) => self
                    .headers
                    .iter()
                    .find(|(n, _)| n.eq_ignore_ascii_case(name))?
                    .1
                    .clone(),
                Part::Json(input, path) => path.read(&self.source(input)?)?,
                Part::Regex(input, pattern, group) => {
                    let mut source = self.source(input)?;
                    source.truncate(source.floor_char_boundary(SEARCHED));
                    // An error here means the pattern needed too many steps.
                    let found = pattern.captures(&source).ok()??;
                    match group.parse::<usize>() {
                        Ok(index) => found.get(index),
                        Err(_) => found.name(group),
                    }?
                    .as_str()
                    .to_string()
                }
                Part::Base64(inner) => BASE64_STANDARD.encode(self.read(inner)?),
                Part::Random(options) => {
                    self.read(&options[render::random_index(options.len()).ok()?])?
                }
                Part::RandomText(kind, count) => render::random_text(*kind, *count).ok()?,
                Part::Time(format) => render::local_time(format),
                Part::Secret(_) | Part::Input | Part::FileBase64 => return None,
            };
        }
        Some(out)
    }

    fn source(&self, input: &Option<Template>) -> Option<String> {
        match input {
            Some(template) => self.read(template),
            None => Some(self.body.clone()),
        }
    }
}

/// Backtracking patterns are common in shared files, so the number of steps is limited.
pub(crate) fn compile(pattern: &str) -> Result<fancy_regex::Regex, String> {
    fancy_regex::RegexBuilder::new(pattern)
        .backtrack_limit(200_000)
        .delegate_size_limit(1 << 20)
        .build()
        .map_err(|_| "{regex} has a pattern that is not supported".into())
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Step {
    Name(String),
    Index(usize),
}

/// A simple path such as `data.files[0].url`. Filters and wildcards are refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct JsonPath(Vec<Step>);

impl JsonPath {
    pub fn parse(source: &str) -> Result<Self, String> {
        let refuse = || format!("{{json:{source}}} is not a simple path such as data.files[0].url");
        let mut rest = source.trim();
        let mut steps = Vec::new();
        if let Some(after) = rest.strip_prefix('$') {
            if after.is_empty() || after.starts_with(['.', '[']) {
                rest = after.strip_prefix('.').unwrap_or(after);
            }
        }
        while !rest.is_empty() {
            if let Some(after) = rest.strip_prefix('[') {
                let end = match after.chars().next() {
                    Some(quote @ ('\'' | '"')) => {
                        let close = after[1..].find(quote).ok_or_else(refuse)?;
                        steps.push(Step::Name(after[1..=close].to_string()));
                        close + 2
                    }
                    _ => {
                        let end = after.find(']').ok_or_else(refuse)?;
                        steps.push(Step::Index(
                            after[..end].trim().parse().map_err(|_| refuse())?,
                        ));
                        end
                    }
                };
                rest = after[end..].strip_prefix(']').ok_or_else(refuse)?;
            } else {
                let end = rest.find(['.', '[']).unwrap_or(rest.len());
                let name = &rest[..end];
                if name.is_empty() || name.contains(['*', '?', '@', '(', ')', ']', ',']) {
                    return Err(refuse());
                }
                steps.push(Step::Name(name.to_string()));
                rest = &rest[end..];
            }
            if let Some(after) = rest.strip_prefix('.') {
                if after.is_empty() || after.starts_with('[') {
                    return Err(refuse());
                }
                rest = after;
            }
        }
        Ok(Self(steps))
    }

    pub fn read(&self, source: &str) -> Option<String> {
        let source = source.trim_start_matches('\u{FEFF}');
        let mut value: &serde_json::Value = &serde_json::from_str(source).ok()?;
        for step in &self.0 {
            value = match step {
                Step::Name(name) => value.get(name)?,
                Step::Index(index) => value.get(index)?,
            };
        }
        match value {
            serde_json::Value::String(text) => Some(text.clone()),
            serde_json::Value::Number(number) => Some(number.to_string()),
            serde_json::Value::Bool(flag) => Some(flag.to_string()),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::Place;
    use super::*;

    fn read(body: &str, template: &str) -> Option<String> {
        let reply = Reply {
            body: body.into(),
            headers: vec![("location".into(), "https://a.test/1".into())],
            url: "https://a.test/up".into(),
            file_name: "a b.png".into(),
            settings: BTreeMap::new(),
            stop: AtomicBool::new(false),
        };
        reply.read(&Template::parse(template, Place::Response).unwrap())
    }

    #[test]
    fn reads_json_patterns_and_headers() {
        let json = r#"{"data":{"files":[{"url":"u1","id":7}]},"a.b":"dot"}"#;
        assert_eq!(read(json, "{json:data.files[0].url}").unwrap(), "u1");
        assert_eq!(read(json, "{json:$.data.files[0].id}").unwrap(), "7");
        assert_eq!(read(json, "{json:['a.b']}").unwrap(), "dot");
        assert_eq!(
            read(json, "{json:{response}|data.files[0].url}").unwrap(),
            "u1"
        );
        assert_eq!(
            read(r#"["x"]"#, "https://b.test/{json:[0]}").unwrap(),
            "https://b.test/x"
        );
        assert_eq!(read(json, "{json:data.files[9].url}"), None);
        assert_eq!(read("<html>", "{json:data}"), None);
        let html = r#"<a href="https://c.test/x">"#;
        assert_eq!(
            read(html, r#"{regex:(?<=href=").+(?=")}"#).unwrap(),
            "https://c.test/x"
        );
        assert_eq!(
            read(html, r#"{regex:href="(?<url>[^"]+)"|url}"#).unwrap(),
            "https://c.test/x"
        );
        assert_eq!(
            read(html, r#"{regex:href="(.+)"|1}"#).unwrap(),
            "https://c.test/x"
        );
        assert_eq!(read("", "{header:Location}").unwrap(), "https://a.test/1");
        assert_eq!(
            read("", "{responseurl}?{filename}").unwrap(),
            "https://a.test/up?a%20b.png"
        );
    }

    #[test]
    fn refuses_what_it_cannot_do() {
        for template in [
            "{json:a[*]}",
            "{json:a..b}",
            "{json:a[?(@.x)]}",
            "{json:a.}",
            "{json:a[-1]}",
            "{regex:(}",
            "{regex:a|2}",
            "{regex:a|name}",
            "{secret:x}",
            "{xml:/a}",
            "{select:a|b}",
        ] {
            assert!(
                Template::parse(template, Place::Response).is_err(),
                "{template}"
            );
        }
    }

    #[test]
    fn a_hostile_pattern_ends() {
        let started = std::time::Instant::now();
        assert_eq!(read(&"a".repeat(5000), r"{regex:^(a\|aa)+\\1b$}"), None);
        assert!(started.elapsed().as_secs() < 10);
    }
}
