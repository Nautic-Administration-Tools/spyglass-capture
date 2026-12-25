//! Fills request templates. Literal text is the author's; every inserted value is encoded.
use super::{Part, RandomKind, Template};
use crate::{secret::Secret, text::percent};
use base64::{prelude::BASE64_STANDARD, Engine};
use std::collections::BTreeMap;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Encoding {
    /// The caller encodes the whole text, as for JSON and form fields.
    None,
    Address,
    Header,
}

pub(crate) struct RequestValues<'a> {
    pub file_name: &'a str,
    pub media_type: &'a str,
    pub bytes: &'a [u8],
    pub settings: BTreeMap<String, String>,
    pub secrets: BTreeMap<String, Secret>,
    /// Every form in which a secret was used, so that a reply can be checked for it.
    pub used: Vec<Secret>,
}

impl RequestValues<'_> {
    pub fn render(&mut self, template: &Template, encoding: Encoding) -> Result<String, String> {
        let mut out = String::new();
        for part in &template.0 {
            let (value, own) = match part {
                Part::Text(text) => {
                    out += text;
                    continue;
                }
                // The options are the author's text, so only values inside them are encoded.
                Part::Random(options) => {
                    let pick = random_index(options.len())?;
                    out += &self.render(&options[pick], encoding)?;
                    continue;
                }
                Part::FileName => (self.file_name.to_string(), true),
                Part::Input => (self.input()?, false),
                Part::FileBase64 => (BASE64_STANDARD.encode(self.bytes), false),
                Part::Setting(id) => (
                    self.settings
                        .get(id)
                        .cloned()
                        .ok_or("a setting is missing")?,
                    false,
                ),
                Part::Secret(id) => {
                    let secret = self.secrets.get(id).cloned().ok_or("a secret is missing")?;
                    self.remember(secret.expose().to_string());
                    (secret.expose().to_string(), false)
                }
                Part::Base64(inner) => {
                    let text = BASE64_STANDARD.encode(self.render(inner, Encoding::None)?);
                    if inner.contains(|p| matches!(p, Part::Secret(_))) {
                        self.remember(text.clone());
                    }
                    (text, false)
                }
                Part::RandomText(kind, count) => (random_text(*kind, *count)?, false),
                Part::Time(format) => (local_time(format), false),
                Part::Json(..)
                | Part::Regex(..)
                | Part::Header(_)
                | Part::Response
                | Part::ResponseUrl => return Err("a reply value is used in a request".into()),
            };
            match encoding {
                Encoding::None => out += &value,
                Encoding::Address => out += &percent(&value),
                Encoding::Header => {
                    let quoted = out.matches('"').count() % 2 == 1;
                    out += &header_value(&value, own, quoted)?;
                }
            }
        }
        Ok(out)
    }

    fn input(&self) -> Result<String, String> {
        if !self.media_type.starts_with("text/") {
            return Ok(String::new());
        }
        let text = std::str::from_utf8(self.bytes).map_err(|_| "the text is not valid UTF-8")?;
        Ok(text.to_string())
    }

    fn remember(&mut self, value: String) {
        if value.is_empty() {
            return;
        }
        let quoted = serde_json::Value::from(value.as_str()).to_string();
        let forms = [
            percent(&value),
            url::form_urlencoded::byte_serialize(value.as_bytes()).collect(),
            quoted[1..quoted.len() - 1].to_string(),
            BASE64_STANDARD.encode(&value),
            value,
        ];
        for form in forms {
            if !self.used.iter().any(|s| s.expose() == form) {
                self.used.push(Secret::new(form));
            }
        }
        // The longest first, so hiding a short form cannot leave half of a long one.
        self.used
            .sort_by_key(|s| std::cmp::Reverse(s.expose().len()));
    }

    pub fn hide_secrets(&self, text: &str) -> String {
        self.used
            .iter()
            .fold(text.to_string(), |t, s| t.replace(s.expose(), "[hidden]"))
    }

    /// Very short secrets would match by chance, so only longer ones block a link.
    pub fn reveals_secret(&self, text: &str) -> bool {
        // An address can encode any letter, in capitals or not.
        let plain = percent_encoding::percent_decode_str(text).decode_utf8_lossy();
        self.used
            .iter()
            .map(|s| s.expose())
            .any(|s| s.len() >= 6 && (text.contains(s) || plain.contains(s)))
    }
}

/// `own` marks a value Spyglass may change. A key or setting must stay exact, so it is refused.
fn header_value(value: &str, own: bool, quoted: bool) -> Result<String, String> {
    if own {
        return Ok(percent(value).replace("%20", " "));
    }
    if value.chars().any(|c| c.is_control() || !c.is_ascii()) {
        return Err("contains a line break or a character that a header cannot hold".into());
    }
    Ok(if quoted {
        value.replace('\\', "\\\\").replace('"', "\\\"")
    } else {
        value.to_string()
    })
}

pub(crate) fn local_time(format: &str) -> String {
    chrono::Local::now().format(format).to_string()
}

fn random_bytes<const N: usize>() -> Result<[u8; N], String> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).map_err(|_| "random numbers are not available")?;
    Ok(bytes)
}

pub(crate) fn random_index(count: usize) -> Result<usize, String> {
    Ok(u64::from_le_bytes(random_bytes()?) as usize % count.max(1))
}

pub(crate) fn random_text(kind: RandomKind, count: usize) -> Result<String, String> {
    let letters: &[u8] = match kind {
        RandomKind::Digits => b"0123456789",
        RandomKind::Letters => b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789",
        RandomKind::Hex => b"0123456789abcdef",
        RandomKind::Uuid => {
            let mut value = u128::from_le_bytes(random_bytes()?);
            // Version 4, variant 1.
            value = value & !(0xf << 76) & !(0x3 << 62) | (0x4 << 76) | (0x2 << 62);
            let hex = format!("{value:032x}");
            return Ok([
                &hex[..8],
                &hex[8..12],
                &hex[12..16],
                &hex[16..20],
                &hex[20..],
            ]
            .join("-"));
        }
    };
    (0..count)
        .map(|_| Ok(letters[random_index(letters.len())?] as char))
        .collect()
}
