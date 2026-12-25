//! Builds the content of a request. The capture itself is not copied where that can be avoided.
use crate::{
    manifest::{BodySpec, Fields, JsonTemplate},
    template::{Encoding, RequestValues, Template},
};
use spyglass_core::registry::Export;
use std::{
    io::{Cursor, Read},
    sync::Arc,
};

pub(super) struct Body {
    pub content_type: String,
    head: Vec<u8>,
    file: Option<Arc<[u8]>>,
    tail: Vec<u8>,
}

impl Body {
    pub fn new(spec: &BodySpec, values: &mut RequestValues, item: &Export) -> Result<Self, String> {
        let media_type = media_type(&item.media_type);
        let plain = |content_type: &str, head| Self {
            content_type: content_type.into(),
            head,
            file: None,
            tail: Vec::new(),
        };
        Ok(match spec {
            BodySpec::Binary => Self {
                file: Some(item.bytes.clone()),
                ..plain(media_type, Vec::new())
            },
            BodySpec::Form(fields) => {
                let mut form = url::form_urlencoded::Serializer::new(String::new());
                for (name, value) in render(fields, values)? {
                    form.append_pair(&name, &value);
                }
                plain(
                    "application/x-www-form-urlencoded",
                    form.finish().into_bytes(),
                )
            }
            BodySpec::Json(template) => {
                let text = json(template, values)?.to_string();
                plain("application/json", text.into_bytes())
            }
            BodySpec::Multipart { file_field, fields } => {
                // 128 random bits: no field or file can contain it.
                let random = crate::template::random_boundary()?;
                let boundary = format!("----Spyglass{random}");
                let mut head = String::new();
                for (name, value) in render(fields, values)? {
                    head += &format!(
                        "--{boundary}\r\nContent-Disposition: form-data; name=\"{}\"\r\n\r\n{value}\r\n",
                        quoted(&name)
                    );
                }
                let end = format!("--{boundary}--\r\n");
                let mut body = plain(&format!("multipart/form-data; boundary={boundary}"), vec![]);
                if let Some(field) = file_field {
                    head += &format!(
                        "--{boundary}\r\nContent-Disposition: form-data; name=\"{}\"; \
                         filename=\"{}\"\r\nContent-Type: {media_type}\r\n\r\n",
                        quoted(field),
                        quoted(values.file_name)
                    );
                    body.file = Some(item.bytes.clone());
                    body.tail = format!("\r\n{end}").into_bytes();
                } else {
                    head += &end;
                }
                body.head = head.into_bytes();
                body
            }
        })
    }

    pub fn len(&self) -> u64 {
        (self.head.len() + self.file.as_ref().map_or(0, |f| f.len()) + self.tail.len()) as u64
    }

    pub fn reader(&self) -> impl Read + '_ {
        let file: &[u8] = self.file.as_deref().unwrap_or_default();
        Cursor::new(&self.head[..])
            .chain(file)
            .chain(&self.tail[..])
    }
}

/// The caller supplies this text, so anything unusual becomes the general type.
fn media_type(text: &str) -> &str {
    let safe = |b: u8| b.is_ascii_alphanumeric() || b"/+-.;= ".contains(&b);
    if text.contains('/') && text.bytes().all(safe) {
        text
    } else {
        "application/octet-stream"
    }
}

/// The same escaping as browsers use in form data.
fn quoted(text: &str) -> String {
    text.replace('"', "%22")
        .replace('\r', "%0D")
        .replace('\n', "%0A")
}

fn render(fields: &Fields, values: &mut RequestValues) -> Result<Vec<(String, String)>, String> {
    fields
        .iter()
        .map(|(n, t)| Ok((n.clone(), values.render(t, Encoding::None)?)))
        .collect()
}

/// Values are placed in a finished structure, so they can never add a field.
fn json(template: &JsonTemplate, values: &mut RequestValues) -> Result<serde_json::Value, String> {
    Ok(match template {
        JsonTemplate::Text(text) => values.render(text, Encoding::None)?.into(),
        JsonTemplate::Fixed(value) => value.clone(),
        JsonTemplate::List(items) => items
            .iter()
            .map(|i| json(i, values))
            .collect::<Result<Vec<_>, _>>()?
            .into(),
        JsonTemplate::Object(items) => {
            let mut object = serde_json::Map::new();
            for (name, item) in items {
                object.insert(name.clone(), json(item, values)?);
            }
            object.into()
        }
    })
}

impl BodySpec {
    pub(crate) fn templates(&self) -> Vec<&Template> {
        fn collect<'a>(json: &'a JsonTemplate, out: &mut Vec<&'a Template>) {
            match json {
                JsonTemplate::Text(template) => out.push(template),
                JsonTemplate::Fixed(_) => {}
                JsonTemplate::List(items) => items.iter().for_each(|i| collect(i, out)),
                JsonTemplate::Object(items) => items.iter().for_each(|(_, i)| collect(i, out)),
            }
        }
        let mut out = Vec::new();
        match self {
            Self::Multipart { fields, .. } | Self::Form(fields) => {
                out.extend(fields.iter().map(|(_, t)| t))
            }
            Self::Json(json) => collect(json, &mut out),
            Self::Binary => {}
        }
        out
    }
}
