//! Text with inserted values, such as `Bearer {secret:api_key}`.
//!
//! Beyond the values in the specification there are a few that `.sxcu` import needs:
//! `{input}`, `{file_base64}`, `{base64:...}`, `{random:a|b}`, `{random_text:kind|count}`,
//! `{time:part}` and `{responseurl}`.
mod render;
mod reply;
pub(crate) mod syntax;

pub(crate) use render::{Encoding, RequestValues};
pub(crate) use reply::{JsonPath, Reply};
use syntax::Node;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RandomKind {
    Digits,
    Letters,
    Hex,
    Uuid,
}

#[derive(Clone, Debug)]
pub(crate) enum Part {
    Text(String),
    FileName,
    /// The text being shared; empty for an image.
    Input,
    FileBase64,
    Secret(String),
    Setting(String),
    Base64(Template),
    Random(Vec<Template>),
    RandomText(RandomKind, usize),
    /// A chrono format for one part of the local time.
    Time(&'static str),
    Json(Option<Template>, JsonPath),
    Regex(Option<Template>, Box<fancy_regex::Regex>, String),
    Header(String),
    Response,
    ResponseUrl,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Template(pub Vec<Part>);

/// Which values are allowed at a place in the manifest.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Place {
    /// Address and headers.
    Short,
    /// Fields of a form or JSON body.
    Body,
    Response,
}

pub(crate) const TIME_PARTS: &[(&str, &str)] = &[
    ("year", "%Y"),
    ("year2", "%y"),
    ("month", "%m"),
    ("day", "%d"),
    ("hour", "%H"),
    ("minute", "%M"),
    ("second", "%S"),
    ("millisecond", "%3f"),
    ("unix", "%s"),
];

pub(crate) fn random_boundary() -> Result<String, String> {
    render::random_text(RandomKind::Hex, 32)
}

impl Template {
    pub fn parse(source: &str, place: Place) -> Result<Self, String> {
        let nodes = syntax::parse(source)?;
        // Every value can be a megabyte, and every pattern needs about as much to prepare.
        if syntax::count(&nodes, "") > 100 || syntax::count(&nodes, "regex") > 4 {
            return Err("has too many values".into());
        }
        Self::bind(nodes, place)
    }

    fn bind(nodes: Vec<Node>, place: Place) -> Result<Self, String> {
        nodes
            .into_iter()
            .map(|node| match node {
                Node::Text(text) => Ok(Part::Text(text)),
                Node::Call { name, arguments } => bind_call(&name, arguments, place),
            })
            .collect::<Result<_, _>>()
            .map(Self)
    }

    /// Every inserted value, including nested ones.
    pub fn walk(&self, visit: &mut dyn FnMut(&Part)) {
        for part in &self.0 {
            visit(part);
            match part {
                Part::Base64(inner) | Part::Json(Some(inner), _) | Part::Regex(Some(inner), ..) => {
                    inner.walk(visit)
                }
                Part::Random(options) => options.iter().for_each(|o| o.walk(visit)),
                _ => {}
            }
        }
    }

    pub fn contains(&self, test: impl Fn(&Part) -> bool) -> bool {
        let mut found = false;
        self.walk(&mut |part| found |= test(part));
        found
    }
}

fn bind_call(name: &str, arguments: Vec<Vec<Node>>, place: Place) -> Result<Part, String> {
    let count = arguments.len();
    let reply = place == Place::Response;
    let mut arguments = arguments.into_iter();
    // Both checks give an error that names the value and never its argument.
    let expect = |allowed: std::ops::RangeInclusive<usize>, here: bool| {
        if !here {
            Err(format!("{{{name}}} cannot be used here"))
        } else if !allowed.contains(&count) {
            Err(format!("{{{name}}} has the wrong number of parts"))
        } else {
            Ok(())
        }
    };
    let mut plain = || literal(name, arguments.next());
    Ok(match name {
        "filename" => {
            expect(0..=0, true)?;
            Part::FileName
        }
        "input" => {
            expect(0..=0, place == Place::Body)?;
            Part::Input
        }
        "file_base64" => {
            expect(0..=0, place == Place::Body)?;
            Part::FileBase64
        }
        "secret" => {
            expect(1..=1, !reply)?;
            Part::Secret(plain()?)
        }
        "setting" => {
            expect(1..=1, true)?;
            Part::Setting(plain()?)
        }
        "header" => {
            expect(1..=1, reply)?;
            Part::Header(plain()?)
        }
        "response" => {
            expect(0..=0, reply)?;
            Part::Response
        }
        "responseurl" => {
            expect(0..=0, reply)?;
            Part::ResponseUrl
        }
        "time" => {
            expect(1..=1, true)?;
            let wanted = plain()?;
            let part = TIME_PARTS.iter().find(|(name, _)| *name == wanted);
            Part::Time(part.ok_or(format!("{{time:{wanted}}} is not known"))?.1)
        }
        "random_text" => {
            expect(1..=2, true)?;
            let kind = match plain()?.as_str() {
                "digits" => RandomKind::Digits,
                "letters" => RandomKind::Letters,
                "hex" => RandomKind::Hex,
                "uuid" => RandomKind::Uuid,
                other => return Err(format!("{{random_text:{other}}} is not known")),
            };
            let length = if count == 2 {
                plain()?.parse().unwrap_or(0)
            } else {
                1
            };
            if !(1..=100).contains(&length) {
                return Err("{random_text} needs a count from 1 to 100".into());
            }
            Part::RandomText(kind, length)
        }
        "base64" => {
            expect(1..=1, true)?;
            Part::Base64(Template::bind(arguments.next().unwrap_or_default(), place)?)
        }
        "random" => {
            expect(1..=100, true)?;
            Part::Random(
                arguments
                    .map(|a| Template::bind(a, place))
                    .collect::<Result<_, _>>()?,
            )
        }
        "json" => {
            expect(1..=2, reply)?;
            let input = if count == 2 {
                Some(Template::bind(arguments.next().unwrap_or_default(), place)?)
            } else {
                None
            };
            Part::Json(input, JsonPath::parse(&literal(name, arguments.next())?)?)
        }
        "regex" => {
            expect(1..=3, reply)?;
            let input = if count == 3 {
                Some(Template::bind(arguments.next().unwrap_or_default(), place)?)
            } else {
                None
            };
            let pattern = reply::compile(&literal(name, arguments.next())?)?;
            let group = match arguments.next() {
                Some(group) => literal(name, Some(group))?,
                None => "0".into(),
            };
            let known = match group.parse::<usize>() {
                Ok(index) => index < pattern.captures_len(),
                Err(_) => pattern.capture_names().flatten().any(|n| n == group),
            };
            if !known {
                return Err(format!("{{regex}} has no group called \"{group}\""));
            }
            Part::Regex(input, Box::new(pattern), group)
        }
        _ => return Err(format!("{{{name}}} is not known")),
    })
}

fn literal(name: &str, argument: Option<Vec<Node>>) -> Result<String, String> {
    let mut text = String::new();
    for node in argument.unwrap_or_default() {
        match node {
            Node::Text(part) => text += &part,
            Node::Call { .. } => return Err(format!("{{{name}}} needs plain text")),
        }
    }
    if text.is_empty() {
        return Err(format!("{{{name}}} is incomplete"));
    }
    Ok(text)
}
