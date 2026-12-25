//! Rules that involve more than one field.
use super::{read::problem, *};
use crate::template::Part;
use std::collections::BTreeSet;
use url::Url;

/// The server must be written out. Otherwise the permission window could not show the real one.
pub(super) fn address(url: &Template) -> Result<Server, String> {
    let Some(Part::Text(start)) = url.0.first() else {
        return Err("must start with https:// and a server name".into());
    };
    let (_, rest) = start
        .split_once("://")
        .ok_or("must start with https:// and a server name")?;
    if rest.starts_with(['/', '?']) {
        return Err("has no server name".into());
    }
    if url.0.len() > 1 && !rest.contains(['/', '?']) {
        return Err("must not use an inserted value in the server name".into());
    }
    let mut sample = String::new();
    for part in &url.0 {
        match part {
            Part::Text(text) => sample += text,
            _ => sample.push('x'),
        }
    }
    if sample.contains(['\\', '#']) || sample.chars().any(|c| c.is_control() || c == ' ') {
        return Err("must not contain spaces, # or \\".into());
    }
    let parsed = Url::parse(&sample).map_err(|_| "is not a correct web address")?;
    Server::of(&parsed)
}

/// These describe the connection itself, so a manifest cannot set them.
const FIXED: &[&str] = &[
    "host",
    "content-length",
    "transfer-encoding",
    "connection",
    "expect",
    "upgrade",
    "te",
    "trailer",
    "proxy-authorization",
    "proxy-connection",
    "keep-alive",
    "accept-encoding",
];

pub(super) fn headers(headers: &Fields, body: &BodySpec) -> Result<(), (String, String)> {
    let mut seen = BTreeSet::new();
    for (name, value) in headers {
        let fail = |text: &str| Err((name.escape_debug().to_string(), text.to_string()));
        let lower = name.to_ascii_lowercase();
        let token = |b: u8| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b);
        if name.is_empty() || !name.bytes().all(token) {
            return fail("is not a correct header name");
        }
        if FIXED.contains(&lower.as_str()) {
            return fail("is set by Spyglass and cannot be changed");
        }
        if lower == "content-type" && !matches!(body, BodySpec::Binary | BodySpec::Json(_)) {
            return fail("is set by Spyglass for this kind of body");
        }
        let mut bad = false;
        value.walk(&mut |part| {
            if let Part::Text(text) = part {
                bad |= text.chars().any(|c| c.is_control() || !c.is_ascii());
            }
        });
        if bad {
            return fail("contains a line break or a character that a header cannot hold");
        }
        if !seen.insert(lower) {
            return fail("is there twice");
        }
    }
    Ok(())
}

pub(super) fn whole(manifest: &Manifest) -> Result<(), Problem> {
    let unique = |kind: &str, ids: Vec<&String>| {
        let mut seen = BTreeSet::new();
        match ids.into_iter().find(|id| !seen.insert(*id)) {
            Some(id) => Err(problem(&format!("{kind} \"{id}\""), "is there twice")),
            None => Ok(()),
        }
    };
    unique("setting", manifest.settings.iter().map(|s| &s.id).collect())?;
    // Both become part of an identifier in the same registry.
    let items = manifest.destinations.iter().map(|d| &d.id);
    unique(
        "destination",
        items
            .chain(manifest.effects.iter().map(|e| &e.id))
            .collect(),
    )?;
    if manifest.destinations.is_empty() && manifest.effects.is_empty() {
        return Err(problem(
            "destination",
            "is missing: the plugin adds nothing",
        ));
    }
    if manifest.wasm == manifest.effects.is_empty() {
        return Err(problem(
            "wasm",
            "is needed for effects, and only for effects",
        ));
    }
    manifest
        .destinations
        .iter()
        .try_for_each(|d| destination(manifest, d))
}

const MAX_COPIES: usize = 4;

fn destination(manifest: &Manifest, destination: &DestinationSpec) -> Result<(), Problem> {
    let path = format!("destination \"{}\"", destination.id);
    let request = &destination.request;
    let body = request.body.templates();
    let has = |test: fn(&Part) -> bool| body.iter().any(|t| t.contains(test));
    let only_text = destination.accepts.iter().all(|a| a.starts_with("text/"));
    let sends_file = match &request.body {
        BodySpec::Binary => true,
        BodySpec::Multipart {
            file_field: Some(name),
            ..
        } if name.is_empty() => {
            return Err(problem(&format!("{path}.request.file_field"), "is empty"))
        }
        BodySpec::Multipart { file_field, .. } => file_field.is_some(),
        _ => false,
    };
    if !(sends_file
        || has(|p| matches!(p, Part::FileBase64))
        || only_text && has(|p| matches!(p, Part::Input)))
    {
        return Err(problem(
            &format!("{path}.request"),
            "never sends the capture. Use file_field, {file_base64}, or {input} for text",
        ));
    }

    // Each one is a full copy of the capture in memory.
    let mut copies = 0;
    for template in &body {
        template.walk(&mut |p| copies += matches!(p, Part::FileBase64 | Part::Input) as usize);
    }
    if copies > MAX_COPIES {
        return Err(problem(
            &format!("{path}.request"),
            "inserts the capture too often",
        ));
    }

    let mut wrong = None;
    let response = &destination.response;
    let all = [&request.url]
        .into_iter()
        .chain(request.headers.iter().map(|(_, t)| t))
        .chain(body)
        .chain([&response.link])
        .chain(&response.delete_link)
        .chain(&response.error);
    for template in all {
        template.walk(&mut |part| {
            let (kind, id, secret) = match part {
                Part::Secret(id) => ("secret", id, true),
                Part::Setting(id) => ("setting", id, false),
                _ => return,
            };
            let found = manifest.settings.iter().find(|s| s.id == *id);
            if found.is_none_or(|s| (s.kind == SettingKind::Secret) != secret) {
                wrong = Some(format!("uses {{{kind}:{id}}}, but there is no such {kind}"));
            }
        });
    }
    wrong.map_or(Ok(()), |text| Err(problem(&path, text)))
}
