//! Reads the TOML by hand, so every message can name the exact field.
use super::{check, *};
use crate::{
    template::Place,
    text::{is_deceptive, is_stacked, one_line},
};
use toml::{Table, Value};

pub(super) fn problem(field: &str, text: impl fmt::Display) -> Problem {
    // Both parts can hold text from the file.
    let message = one_line(&format!("plugin.toml: {field} {text}"), 300);
    Problem::new(message.clone(), message)
}

/// A table that knows its own path and which fields were used.
struct Reader<'a> {
    path: String,
    table: &'a Table,
    used: Vec<&'static str>,
}

impl<'a> Reader<'a> {
    fn new(path: impl Into<String>, table: &'a Table) -> Self {
        Self {
            path: path.into(),
            table,
            used: Vec::new(),
        }
    }
    fn at(&self, key: &str) -> String {
        if self.path.is_empty() {
            key.into()
        } else {
            format!("{}.{key}", self.path)
        }
    }
    fn wrong(&self, key: &str, text: impl fmt::Display) -> Problem {
        problem(&self.at(key), text)
    }
    fn get(&mut self, key: &'static str) -> Option<&'a Value> {
        self.used.push(key);
        self.table.get(key)
    }
    fn need(&mut self, key: &'static str) -> Result<&'a Value, Problem> {
        self.get(key).ok_or_else(|| self.wrong(key, "is missing"))
    }
    fn text(&mut self, key: &'static str) -> Result<Option<&'a str>, Problem> {
        self.get(key)
            .map(|v| v.as_str().ok_or_else(|| self.wrong(key, "must be text")))
            .transpose()
    }
    fn need_text(&mut self, key: &'static str) -> Result<&'a str, Problem> {
        self.text(key)?.ok_or_else(|| self.wrong(key, "is missing"))
    }
    /// Text for the permission window. It must not be able to imitate or hide anything.
    fn label(&mut self, key: &'static str, limit: usize) -> Result<Option<String>, Problem> {
        let Some(text) = self.text(key)? else {
            return Ok(None);
        };
        let text = text.trim();
        if text.is_empty() {
            Err(self.wrong(key, "is empty"))
        } else if text.chars().count() > limit {
            Err(self.wrong(key, format!("is longer than {limit} characters")))
        } else if text.chars().any(is_deceptive) || is_stacked(text) {
            Err(self.wrong(key, "contains line breaks or invisible characters"))
        } else {
            Ok(Some(text.to_string()))
        }
    }
    fn need_label(&mut self, key: &'static str, limit: usize) -> Result<String, Problem> {
        self.label(key, limit)?
            .ok_or_else(|| self.wrong(key, "is missing"))
    }
    fn flag(&mut self, key: &'static str) -> Result<bool, Problem> {
        match self.get(key) {
            None => Ok(false),
            Some(v) => v
                .as_bool()
                .ok_or_else(|| self.wrong(key, "must be true or false")),
        }
    }
    fn number(&mut self, key: &'static str) -> Result<f64, Problem> {
        let value = self.need(key)?;
        value
            .as_float()
            .or(value.as_integer().map(|n| n as f64))
            .filter(|n| n.is_finite())
            .ok_or_else(|| self.wrong(key, "must be a number"))
    }
    fn table(&mut self, key: &'static str) -> Result<Option<&'a Table>, Problem> {
        self.get(key)
            .map(|v| {
                v.as_table()
                    .ok_or_else(|| self.wrong(key, "must be a table"))
            })
            .transpose()
    }
    fn tables(&mut self, key: &'static str) -> Result<Vec<&'a Table>, Problem> {
        let Some(value) = self.get(key) else {
            return Ok(Vec::new());
        };
        let list = value
            .as_array()
            .and_then(|a| a.iter().map(Value::as_table).collect());
        let list: Vec<_> =
            list.ok_or_else(|| self.wrong(key, format!("must be written as [[{key}]]")))?;
        if list.len() > 50 {
            return Err(self.wrong(key, "has more than 50 entries"));
        }
        Ok(list)
    }
    fn template(&mut self, key: &'static str, place: Place) -> Result<Option<Template>, Problem> {
        self.text(key)?
            .map(|t| Template::parse(t, place).map_err(|e| self.wrong(key, e)))
            .transpose()
    }
    fn templates(&mut self, key: &'static str, place: Place) -> Result<Fields, Problem> {
        let Some(table) = self.table(key)? else {
            return Ok(Vec::new());
        };
        table
            .iter()
            .map(|(name, value)| {
                let path = format!("{key}.{name}");
                let text = value
                    .as_str()
                    .ok_or_else(|| self.wrong(&path, "must be text"))?;
                let template = Template::parse(text, place).map_err(|e| self.wrong(&path, e))?;
                Ok((name.clone(), template))
            })
            .collect()
    }
    fn finish(self) -> Result<(), Problem> {
        match self.table.keys().find(|k| !self.used.contains(&k.as_str())) {
            Some(key) => Err(self.wrong(&key.escape_debug().to_string(), "is not a known field")),
            None => Ok(()),
        }
    }
}

pub(super) fn manifest(source: &str) -> Result<Manifest, Problem> {
    let table: Table = source.parse().map_err(|e: toml::de::Error| {
        let line = e.span().map_or(1, |s| {
            source[..s.start.min(source.len())].lines().count().max(1)
        });
        problem(
            &format!("line {line}"),
            format!("cannot be read: {}", e.message()),
        )
    })?;
    let mut top = Reader::new("", &table);
    let format = top.need("manifest")?;
    match format.as_integer() {
        Some(MANIFEST_VERSION) => {}
        Some(n) if n > MANIFEST_VERSION => return Err(newer(format!("manifest format {n}"))),
        _ => return Err(problem("manifest", "must be 1")),
    }
    let id = top.need_text("id")?.to_string();
    if !is_plugin_id(&id) {
        return Err(problem(
            "id",
            "must look like com.example.images, in small letters",
        ));
    }
    if id.starts_with("builtin.") {
        return Err(problem("id", "must not start with builtin"));
    }
    let version = Version::try_from(top.need_text("version")?.to_string())
        .map_err(|e| problem("version", e))?;
    let api = match numbers(top.need_text("api")?).as_deref() {
        Some([major, minor]) => (*major, *minor),
        _ => return Err(problem("api", "must be two numbers, such as 1.0")),
    };
    let name = top.need_label("name", 60)?;
    let publisher = top.need_label("publisher", 60)?;
    let description = top.label("description", 300)?.unwrap_or_default();
    let wasm = match top.text("wasm")? {
        None => false,
        Some("plugin.wasm") => true,
        Some(_) => return Err(problem("wasm", "must be plugin.wasm")),
    };
    // A newer interface may use fields that this version does not know.
    if api > HOST_API {
        return Err(newer(format!("{id} asks for api {}.{}", api.0, api.1)));
    }
    let settings = each(top.tables("setting")?, "setting", setting)?;
    let destinations = each(top.tables("destination")?, "destination", destination)?;
    let effects = each(top.tables("effect")?, "effect", effect)?;
    top.finish()?;
    let manifest = Manifest {
        id,
        name,
        version,
        api,
        publisher,
        description,
        wasm,
        destinations,
        effects,
        settings,
    };
    check::whole(&manifest)?;
    Ok(manifest)
}

fn each<T>(
    tables: Vec<&Table>,
    kind: &str,
    read: impl Fn(Reader) -> Result<T, Problem>,
) -> Result<Vec<T>, Problem> {
    tables
        .into_iter()
        .enumerate()
        .map(|(index, table)| {
            // The id is easier to find than a number, when it is there and readable.
            let path = match table
                .get("id")
                .and_then(Value::as_str)
                .filter(|id| is_item_id(id))
            {
                Some(id) => format!("{kind} \"{id}\""),
                None => format!("{kind} {}", index + 1),
            };
            read(Reader::new(path, table))
        })
        .collect()
}

fn item_id(reader: &mut Reader) -> Result<String, Problem> {
    let id = reader.need_text("id")?;
    if !is_item_id(id) {
        return Err(reader.wrong("id", "may contain only small letters, digits, - and _"));
    }
    Ok(id.to_string())
}

fn effect(mut reader: Reader) -> Result<EffectSpec, Problem> {
    let effect = EffectSpec {
        id: item_id(&mut reader)?,
        label: reader.need_label("label", 60)?,
        parallel: reader.flag("parallel")?,
    };
    reader.finish()?;
    Ok(effect)
}

fn setting(mut reader: Reader) -> Result<SettingSpec, Problem> {
    let id = item_id(&mut reader)?;
    let label = reader.need_label("label", 60)?;
    let kind = match reader.need_text("type")? {
        "secret" => SettingKind::Secret,
        "text" => SettingKind::Text {
            // It is sent when the user changes nothing, so it must be what it seems to be.
            default: match reader.text("default")? {
                None | Some("") => String::new(),
                Some(_) => reader.need_label("default", 1000)?,
            },
        },
        "toggle" => SettingKind::Toggle {
            default: reader.flag("default")?,
        },
        "choice" => {
            let options: Option<Vec<String>> = reader
                .need("options")?
                .as_array()
                .and_then(|a| a.iter().map(|v| v.as_str().map(str::to_string)).collect());
            let options = options
                .filter(|o| !o.is_empty() && o.len() <= 200)
                .ok_or_else(|| reader.wrong("options", "must be a list of texts"))?;
            let bad = |o: &String| o.chars().any(is_deceptive) || o.len() > 200 || is_stacked(o);
            if options.iter().any(bad) {
                return Err(reader.wrong("options", "contains invisible characters or long texts"));
            }
            let default = reader.text("default")?.unwrap_or(&options[0]).to_string();
            if !options.contains(&default) {
                return Err(reader.wrong("default", "must be one of the options"));
            }
            SettingKind::Choice { options, default }
        }
        "slider" => {
            let (min, max) = (reader.number("min")?, reader.number("max")?);
            let default = reader.number("default")?;
            if min >= max || !(min..=max).contains(&default) {
                return Err(reader.wrong("default", "must be between min and max"));
            }
            SettingKind::Slider { min, max, default }
        }
        "color" => {
            let text = reader.need_text("default")?;
            let default =
                color(text).ok_or_else(|| reader.wrong("default", "must look like #ff8800"))?;
            SettingKind::Color { default }
        }
        _ => {
            return Err(reader.wrong(
                "type",
                "must be text, secret, toggle, choice, slider or color",
            ))
        }
    };
    reader.finish()?;
    Ok(SettingSpec { id, label, kind })
}

fn color(text: &str) -> Option<[u8; 4]> {
    let hex = text.strip_prefix('#')?;
    if !matches!(hex.len(), 6 | 8) || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut color = [255; 4];
    for (index, value) in color.iter_mut().enumerate().take(hex.len() / 2) {
        *value = u8::from_str_radix(&hex[index * 2..index * 2 + 2], 16).ok()?;
    }
    Some(color)
}

fn destination(mut reader: Reader) -> Result<DestinationSpec, Problem> {
    let id = item_id(&mut reader)?;
    let label = reader.label("label", 60)?;
    let accepts: Option<Vec<String>> = reader
        .need("accepts")?
        .as_array()
        .and_then(|a| a.iter().map(|v| v.as_str().map(str::to_string)).collect());
    let accepts = accepts
        .filter(|a| !a.is_empty() && a.iter().all(|m| is_media_pattern(m)))
        .ok_or_else(|| reader.wrong("accepts", "must be a list such as [\"image/png\"]"))?;
    let visibility = match reader.need_text("visibility")? {
        "public" => Visibility::Public,
        "anyone-with-link" => Visibility::AnyoneWithLink,
        "private" => Visibility::Private,
        "unknown" => Visibility::Unknown,
        _ => {
            return Err(reader.wrong(
                "visibility",
                "must be public, anyone-with-link, private or unknown",
            ))
        }
    };
    let table = reader
        .table("request")?
        .ok_or_else(|| reader.wrong("request", "is missing"))?;
    let (request, server) = request(Reader::new(reader.at("request"), table))?;
    let table = reader
        .table("response")?
        .ok_or_else(|| reader.wrong("response", "is missing"))?;
    let response = response(Reader::new(reader.at("response"), table))?;
    reader.finish()?;
    Ok(DestinationSpec {
        id,
        label,
        accepts,
        visibility,
        server,
        request,
        response,
    })
}

fn is_media_pattern(text: &str) -> bool {
    let token = |t: &str| {
        !t.is_empty()
            && t.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"+-.".contains(&b))
    };
    match text.split_once('/') {
        Some(("*", "*")) => true,
        Some((group, kind)) => token(group) && (kind == "*" || token(kind)),
        None => false,
    }
}

fn request(mut reader: Reader) -> Result<(RequestSpec, Server), Problem> {
    let method = match reader.text("method")?.unwrap_or("POST") {
        "POST" => Method::Post,
        "PUT" => Method::Put,
        "PATCH" => Method::Patch,
        _ => return Err(reader.wrong("method", "must be POST, PUT or PATCH")),
    };
    let url = reader
        .template("url", Place::Short)?
        .ok_or_else(|| reader.wrong("url", "is missing"))?;
    let server = check::address(&url).map_err(|e| reader.wrong("url", e))?;
    let headers = reader.templates("headers", Place::Short)?;
    let kind = reader.need_text("body")?;
    let body = match kind {
        "multipart" => BodySpec::Multipart {
            file_field: reader.text("file_field")?.map(str::to_string),
            fields: reader.templates("fields", Place::Body)?,
        },
        "form" => BodySpec::Form(reader.templates("fields", Place::Body)?),
        "json" => {
            let path = reader.at("json");
            BodySpec::Json(json(&path, reader.need("json")?)?)
        }
        "binary" => BodySpec::Binary,
        _ => return Err(reader.wrong("body", "must be multipart, form, json or binary")),
    };
    check::headers(&headers, &body)
        .map_err(|(name, e)| reader.wrong(&format!("headers.{name}"), e))?;
    reader.finish()?;
    Ok((
        RequestSpec {
            method,
            url,
            headers,
            body,
        },
        server,
    ))
}

fn json(path: &str, value: &Value) -> Result<JsonTemplate, Problem> {
    Ok(match value {
        Value::String(text) => {
            JsonTemplate::Text(Template::parse(text, Place::Body).map_err(|e| problem(path, e))?)
        }
        Value::Integer(n) => JsonTemplate::Fixed((*n).into()),
        Value::Float(n) if n.is_finite() => JsonTemplate::Fixed((*n).into()),
        Value::Boolean(b) => JsonTemplate::Fixed((*b).into()),
        Value::Float(_) | Value::Datetime(_) => {
            return Err(problem(path, "must be text, a number, true or false"))
        }
        Value::Array(items) => JsonTemplate::List(
            items
                .iter()
                .map(|v| json(path, v))
                .collect::<Result<_, _>>()?,
        ),
        Value::Table(table) => JsonTemplate::Object(
            table
                .iter()
                .map(|(key, v)| Ok((key.clone(), json(&format!("{path}.{key}"), v)?)))
                .collect::<Result<_, Problem>>()?,
        ),
    })
}

fn response(mut reader: Reader) -> Result<ResponseSpec, Problem> {
    let link = reader.template("link", Place::Response)?;
    let response = ResponseSpec {
        link: link.ok_or_else(|| reader.wrong("link", "is missing"))?,
        delete_link: reader.template("delete_link", Place::Response)?,
        error: reader.template("error", Place::Response)?,
    };
    reader.finish()?;
    Ok(response)
}
