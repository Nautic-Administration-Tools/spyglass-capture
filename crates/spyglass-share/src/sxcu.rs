//! Turns a ShareX custom uploader file into a plugin manifest.
//!
//! Written from the public format documentation. A file is imported completely or not at all,
//! and likely keys are separated so they never reach `plugin.toml`.
mod convert;
mod secrets;

use crate::{
    manifest::Manifest,
    secret::Secret,
    template::{syntax, syntax::Node, Place, Template},
    text::{is_deceptive, one_line},
};
use convert::Converter;
use secrets::Separator;
use sha2::{Digest, Sha256};
use spyglass_core::registry::Problem;
use toml::{Table, Value};

/// The oldest version whose files can be read is the one after this.
const TOO_OLD: [u32; 3] = [12, 3, 1];
/// Up to this version, files use `$name$` instead of `{name}`.
const OLD_NOTATION: [u32; 3] = [13, 7, 1];
const MAX_PAIRS: usize = 500;
const LARGEST: usize = 1 << 20;

#[derive(Debug)]
pub struct ImportedSecret {
    /// The id of the setting in the manifest.
    pub field: String,
    pub label: String,
    pub value: Secret,
}

#[derive(Debug)]
pub struct Imported {
    pub manifest: Manifest,
    /// The text of `plugin.toml`, without the separated secrets.
    pub source: String,
    /// Possibly somebody else's. The permission window says that they are there.
    pub secrets: Vec<ImportedSecret>,
    /// Parts of the file that have no effect, for the permission window.
    pub notes: Vec<String>,
}

/// The message names the part and never shows its value, which could be a key.
fn refuse(part: &str, why: impl std::fmt::Display) -> Problem {
    let text = format!("{} {why}", one_line(part, 80));
    let message = format!("This file cannot be imported: {}", one_line(&text, 300));
    Problem::new(message.clone(), message)
}

pub fn import(bytes: &[u8]) -> Result<Imported, Problem> {
    if bytes.len() > LARGEST {
        return Err(refuse("the file", "is too large"));
    }
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let json: serde_json::Value = serde_json::from_slice(bytes).map_err(|e| {
        refuse(
            "the file",
            format!("is not correct JSON (line {})", e.line()),
        )
    })?;
    let object = json
        .as_object()
        .ok_or_else(|| refuse("the file", "is not a custom uploader"))?;
    let source = Source::read(object)?;
    // The first round finds the keys. The second also finds them in fields that came earlier.
    let mut separator = Separator::default();
    let first = build(&source, &mut separator);
    // Said first, because the rest would follow from it.
    if separator.overfull {
        return Err(refuse("the file", "contains too many keys or passwords"));
    }
    first?;
    let (manifest, source, notes) = build(&source, &mut separator)?;
    Ok(Imported {
        manifest,
        source,
        secrets: separator.finish(),
        notes,
    })
}

type Pairs = Vec<(String, String)>;

#[derive(Default)]
struct Source {
    version: [u32; 3],
    name: String,
    destination: String,
    method: String,
    url: String,
    parameters: Pairs,
    headers: Pairs,
    body: String,
    arguments: Pairs,
    file_field: String,
    data: String,
    link: String,
    thumbnail: String,
    delete_link: String,
    error: String,
    patterns: Vec<String>,
}

impl Source {
    fn read(object: &serde_json::Map<String, serde_json::Value>) -> Result<Self, Problem> {
        let mut source = Self::default();
        let mut version = String::new();
        let mut seen = std::collections::BTreeSet::new();
        for (key, value) in object {
            if !seen.insert(key.to_ascii_lowercase()) {
                return Err(refuse(key, "is there twice"));
            }
            let pairs = || pairs(key, value);
            let target = match key.to_ascii_lowercase().as_str() {
                "parameters" => {
                    source.parameters = pairs()?;
                    continue;
                }
                "headers" => {
                    source.headers = pairs()?;
                    continue;
                }
                "arguments" => {
                    source.arguments = pairs()?;
                    continue;
                }
                "regexlist" => {
                    let list = match value {
                        serde_json::Value::Null => Some(Vec::new()),
                        _ => value.as_array().and_then(|a| {
                            a.iter().map(|v| v.as_str().map(str::to_string)).collect()
                        }),
                    };
                    source.patterns = list.ok_or_else(|| refuse(key, "is not a list of texts"))?;
                    continue;
                }
                "version" => &mut version,
                "name" => &mut source.name,
                "destinationtype" => &mut source.destination,
                "requestmethod" => &mut source.method,
                "requesturl" => &mut source.url,
                "body" => &mut source.body,
                "fileformname" => &mut source.file_field,
                "data" => &mut source.data,
                "url" => &mut source.link,
                "thumbnailurl" => &mut source.thumbnail,
                "deletionurl" => &mut source.delete_link,
                "errormessage" => &mut source.error,
                _ => return Err(refuse(key, "is not supported")),
            };
            *target = text(value).ok_or_else(|| refuse(key, "must be text"))?;
        }
        source.version = parse_version(&version)?;
        if source.version <= TOO_OLD {
            return Err(refuse(
                "Version",
                "is from ShareX 12.3.1 or older, which is not supported",
            ));
        }
        Ok(source)
    }
}

fn parse_version(text: &str) -> Result<[u32; 3], Problem> {
    let mut numbers = [0; 3];
    let wrong = || refuse("Version", "is missing or unreadable");
    let parts: Vec<&str> = text.trim().split('.').collect();
    if !(2..=4).contains(&parts.len()) {
        return Err(wrong());
    }
    for (number, part) in numbers.iter_mut().zip(parts) {
        *number = part.parse().map_err(|_| wrong())?;
    }
    Ok(numbers)
}

fn text(value: &serde_json::Value) -> Option<String> {
    match value {
        serde_json::Value::Null => Some(String::new()),
        serde_json::Value::String(text) => Some(text.clone()),
        serde_json::Value::Number(number) => Some(number.to_string()),
        serde_json::Value::Bool(flag) => Some(flag.to_string()),
        _ => None,
    }
}

fn pairs(key: &str, value: &serde_json::Value) -> Result<Pairs, Problem> {
    if value.is_null() {
        return Ok(Vec::new());
    }
    let object = value
        .as_object()
        .ok_or_else(|| refuse(key, "is not a list of names and values"))?;
    if object.len() > MAX_PAIRS {
        return Err(refuse(key, "has too many values"));
    }
    object
        .iter()
        .map(|(name, value)| {
            let value = text(value);
            let part = format!("{key}.{name}");
            Ok((
                name.clone(),
                value.ok_or_else(|| refuse(&part, "must be text"))?,
            ))
        })
        .collect()
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Multipart,
    Form,
    Json,
    Binary,
}

/// Returns the manifest, its text, and the notes.
fn build(
    source: &Source,
    separator: &mut Separator,
) -> Result<(Manifest, String, Vec<String>), Problem> {
    let method = match source.method.to_ascii_uppercase().as_str() {
        "" | "POST" => "POST",
        "PUT" => "PUT",
        "PATCH" => "PATCH",
        other => {
            return Err(refuse(
                "RequestMethod",
                format!("{} is not supported", one_line(other, 20)),
            ))
        }
    };
    let kind = match source.body.to_ascii_lowercase().as_str() {
        "multipartformdata" => Kind::Multipart,
        "formurlencoded" => Kind::Form,
        "json" => Kind::Json,
        "binary" => Kind::Binary,
        "" | "none" => return Err(refuse("Body", "is empty, so the file would never be sent")),
        other => {
            return Err(refuse(
                "Body",
                format!("{} is not supported", one_line(other, 20)),
            ))
        }
    };
    let old = source.version <= OLD_NOTATION;
    if !old && !source.patterns.is_empty() {
        return Err(refuse(
            "RegexList",
            "is not supported in this version of the format",
        ));
    }
    let converter = Converter {
        old,
        patterns: &source.patterns,
    };
    let mut notes = Vec::new();

    let mut url = converter.request("RequestURL", &source.url, true)?;
    separator.address(&mut url);
    let mut first = !url
        .iter()
        .any(|n| matches!(n, Node::Text(t) if t.contains('?')));
    for (name, value) in &source.parameters {
        let part = format!("Parameters.{name}");
        let mut nodes = converter.request(&part, value, false)?;
        separator.field(name, &mut nodes);
        convert::encode_literals(&mut nodes);
        let start = format!(
            "{}{}=",
            if first { '?' } else { '&' },
            crate::text::percent(name)
        );
        url.push(Node::Text(start));
        url.extend(nodes);
        first = false;
    }
    let mut request = Table::new();
    request.insert("method".into(), method.into());
    request.insert("url".into(), checked("RequestURL", &url, Place::Short)?);

    let mut headers = Table::new();
    for (name, value) in &source.headers {
        if name.eq_ignore_ascii_case("content-type") && matches!(kind, Kind::Multipart | Kind::Form)
        {
            // It lacks the separator between the parts, so sending it would break the upload.
            notes.push("The file sets a Content-Type header. Spyglass uses its own".into());
            continue;
        }
        let part = format!("Headers.{name}");
        let mut nodes = converter.request(&part, value, false)?;
        separator.field(name, &mut nodes);
        headers.insert(name.clone(), checked(&part, &nodes, Place::Short)?);
    }
    if !headers.is_empty() {
        request.insert("headers".into(), headers.into());
    }

    let mut fields = Table::new();
    for (name, value) in &source.arguments {
        let part = format!("Arguments.{name}");
        let mut nodes = converter.request(&part, value, false)?;
        separator.field(name, &mut nodes);
        fields.insert(name.clone(), checked(&part, &nodes, Place::Body)?);
    }
    if !fields.is_empty() && matches!(kind, Kind::Json | Kind::Binary) {
        return Err(refuse(
            "Arguments",
            "cannot be combined with this kind of Body",
        ));
    }
    if !source.data.trim().is_empty() && kind != Kind::Json {
        return Err(refuse("Data", "cannot be combined with this kind of Body"));
    }
    let body = match kind {
        Kind::Multipart => {
            if !source.file_field.is_empty() {
                request.insert("file_field".into(), source.file_field.as_str().into());
            }
            "multipart"
        }
        Kind::Form => "form",
        Kind::Json => {
            request.insert("json".into(), converter.json(&source.data, separator)?);
            "json"
        }
        Kind::Binary => "binary",
    };
    request.insert("body".into(), body.into());
    if !fields.is_empty() {
        request.insert("fields".into(), fields.into());
    }

    let sends_file =
        kind == Kind::Binary || kind == Kind::Multipart && !source.file_field.is_empty();
    let accepts = accepts(&source.destination, sends_file)?;

    let mut response = Table::new();
    let link = if source.link.trim().is_empty() {
        vec![Node::Call {
            name: "response".into(),
            arguments: Vec::new(),
        }]
    } else {
        converter.response("URL", &source.link)?
    };
    let mut replies = vec![("link", "URL", link)];
    for (key, part, text) in [
        ("delete_link", "DeletionURL", &source.delete_link),
        ("error", "ErrorMessage", &source.error),
    ] {
        if !text.trim().is_empty() {
            replies.push((key, part, converter.response(part, text)?));
        }
    }
    for (key, part, nodes) in replies {
        if separator.appears_in(&nodes) {
            return Err(refuse(
                part,
                "contains a key or password, which would end up in the link",
            ));
        }
        response.insert(key.into(), checked(part, &nodes, Place::Response)?);
    }
    if !source.thumbnail.trim().is_empty() {
        notes.push("The file asks for a thumbnail address. Spyglass does not use it".into());
    }

    let server = url::Url::parse(&source.url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_string));
    let server = server.unwrap_or_else(|| "server".into());
    let mut destination = Table::new();
    destination.insert("id".into(), "upload".into());
    destination.insert("accepts".into(), Value::Array(accepts));
    destination.insert("visibility".into(), "unknown".into());
    destination.insert("request".into(), request.into());
    destination.insert("response".into(), response.into());
    let settings: Vec<Value> = separator.settings();

    // Built from the content without secrets, so the same file is recognised again.
    let hash = Sha256::digest(format!("{destination}{settings:?}"));
    let hash: String = hash[..4].iter().map(|b| format!("{b:02x}")).collect();
    let mut top = Table::new();
    top.insert("manifest".into(), 1.into());
    top.insert("id".into(), format!("sxcu.{}.{hash}", slug(&server)).into());
    top.insert("name".into(), display_name(&source.name, &server).into());
    top.insert("version".into(), "1.0.0".into());
    top.insert("api".into(), "1.0".into());
    top.insert("publisher".into(), "Imported file".into());
    top.insert(
        "description".into(),
        "Imported from a ShareX custom uploader".into(),
    );
    top.insert("destination".into(), Value::Array(vec![destination.into()]));
    if !settings.is_empty() {
        top.insert("setting".into(), Value::Array(settings));
    }
    let text = toml::to_string(&top).map_err(|_| refuse("the file", "cannot be converted"))?;
    let manifest = Manifest::parse(&text)
        .map_err(|e| Problem::new(format!("This file cannot be imported. {e}"), e.detail))?;
    Ok((manifest, text, notes))
}

/// Checks a converted text at once, so the message can name the field of the original file.
fn checked(part: &str, nodes: &[Node], place: Place) -> Result<Value, Problem> {
    let text = syntax::write(nodes);
    Template::parse(&text, place).map_err(|e| refuse(part, e))?;
    Ok(text.into())
}

fn accepts(types: &str, sends_file: bool) -> Result<Vec<Value>, Problem> {
    let mut accepts = Vec::new();
    for name in types.split(',').map(str::trim).filter(|t| !t.is_empty()) {
        accepts.push(match name.to_ascii_lowercase().as_str() {
            "none" => continue,
            "imageuploader" => "image/*",
            "textuploader" => "text/*",
            "fileuploader" => "*/*",
            "urlshortener" => {
                return Err(refuse(
                    "DestinationType",
                    "URLShortener is not supported yet",
                ))
            }
            "urlsharingservice" => {
                return Err(refuse(
                    "DestinationType",
                    "URLSharingService is not supported yet",
                ))
            }
            _ => {
                return Err(refuse(
                    "DestinationType",
                    format!("{} is not known", one_line(name, 40)),
                ))
            }
        });
    }
    if accepts.is_empty() {
        accepts.push(if sends_file { "*/*" } else { "text/*" });
    }
    if !sends_file && accepts != ["text/*"] {
        return Err(refuse(
            "DestinationType",
            "includes images or files, but this uploader only sends text",
        ));
    }
    Ok(accepts.into_iter().map(Value::from).collect())
}

fn slug(host: &str) -> String {
    let clean: String = host
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .take(40)
        .collect();
    let clean = clean.trim_matches('-').to_ascii_lowercase();
    if clean.is_empty() {
        "server".into()
    } else {
        clean
    }
}

fn display_name(name: &str, server: &str) -> String {
    let clean: String = name
        .chars()
        .filter(|c| !is_deceptive(*c))
        .take(60)
        .collect();
    let clean = if clean.trim().is_empty() {
        server.chars().take(60).collect()
    } else {
        clean
    };
    clean.trim().to_string()
}
