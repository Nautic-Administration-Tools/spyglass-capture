//! Tools that only look: search, facts, pictures, text and transcripts.
use super::context::{
    day_start, done, file_name, kind_name, local_time, number, piece, Context, Done, Outcome,
    Reply, DATA_NOTE,
};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde_json::{json, Value};
use spyglass_core::{
    ai::{output::markdown, Reading, Subtitles},
    history::{Entry, Kind, Query},
    Bitmap,
};
use spyglass_render::codec::{self, Format};
use std::path::Path;

const PAGE: u32 = 20;
const SEGMENTS: usize = 100;
/// Larger files are not opened.
const LARGEST_PICTURE: u64 = 200 * 1024 * 1024;

pub(crate) fn summary(entry: &Entry) -> Value {
    let read = entry.read.as_ref();
    json!({
        "id": entry.id,
        "name": file_name(&entry.path),
        "kind": kind_name(entry.kind),
        "time": local_time(entry.time_ms),
        "width": entry.width,
        "height": entry.height,
        "app": entry.app,
        "window_title": entry.window_title,
        "title": read.map_or("", |r| r.title.as_str()),
        "category": read.map_or("", |r| r.category.as_str()),
        "tags": read.map_or(&[][..], |r| r.tags.as_slice()),
        "to_check": read.is_some_and(|r| r.check),
        "pinned": entry.pinned,
    })
}

pub(crate) fn result_of(context: &Context, entry: &Entry) -> Option<Reading> {
    let store = context.store();
    let by_id = entry.read.as_ref().and_then(|r| store.get(&r.id));
    by_id.or_else(|| store.of(&entry.path))
}

fn kind(name: &str) -> Result<Kind, String> {
    [
        Kind::Image,
        Kind::Video,
        Kind::Animation,
        Kind::Audio,
        Kind::Document,
        Kind::Transcript,
    ]
    .into_iter()
    .find(|k| kind_name(*k) == name)
    .ok_or_else(|| {
        format!("\"{name}\" is not a kind: image, video, animation, audio, document, transcript.")
    })
}

pub(crate) fn search(context: &mut Context, arguments: &Value) -> Done {
    let text = |name: &str| arguments[name].as_str().map(str::to_owned);
    let day = |name: &str| text(name).map(|d| day_start(&d)).transpose();
    let mut kinds: Vec<_> = text("kind")
        .map(|k| kind(&k))
        .transpose()?
        .into_iter()
        .collect();
    // As in the app: what is left of a recording is still found as audio.
    if kinds == [Kind::Audio] {
        kinds.push(Kind::Transcript);
    }
    let query = Query {
        text: text("text").unwrap_or_default(),
        kinds,
        tag: text("tag").map(|t| t.to_lowercase()),
        category: text("category"),
        from_ms: day("from_date")?,
        // The last day counts in full.
        before_ms: day("to_date")?.map(|ms| ms + 86_400_000),
        to_check: arguments["to_check"].as_bool().unwrap_or(false),
        ..Default::default()
    };
    let offset = number(&arguments["cursor"])? as u64;
    let page = context
        .history()?
        .page(&query, offset, PAGE)
        .map_err(|e| e.to_string())?;
    let end = offset + page.entries.len() as u64;
    done(json!({
        "captures": page.entries.iter().map(summary).collect::<Vec<_>>(),
        "total": page.total,
        "next_cursor": (end < page.total).then(|| end.to_string()),
        "note": DATA_NOTE,
    }))
}

/// Captures that nobody has read or described yet.
pub(crate) fn unread(context: &mut Context, arguments: &Value) -> Done {
    let query = Query {
        kinds: vec![Kind::Image, Kind::Animation],
        ..Default::default()
    };
    let mut offset = number(&arguments["cursor"])? as u64;
    let mut found = Vec::new();
    let mut next = None;
    'pages: loop {
        let page = context
            .history()?
            .page(&query, offset, 200)
            .map_err(|e| e.to_string())?;
        if page.entries.is_empty() {
            break;
        }
        for entry in &page.entries {
            offset += 1;
            // A result without an engine holds only tags or a new name.
            let read = result_of(context, entry).is_some_and(|r| !r.made.engines.is_empty());
            if read || context.file(entry).is_err() {
                continue;
            }
            found.push(summary(entry));
            if found.len() == PAGE as usize {
                next = (offset < page.total).then(|| offset.to_string());
                break 'pages;
            }
        }
    }
    done(json!({ "captures": found, "next_cursor": next, "note": DATA_NOTE }))
}

pub(crate) fn capture(context: &mut Context, arguments: &Value) -> Done {
    let entry = context.entry(arguments)?;
    let longest = arguments["longest_side"].as_u64().unwrap_or(1568);
    let mut data = summary(&entry);
    if let Some(result) = result_of(context, &entry) {
        let shown = result.shown();
        data["description"] = shown.description.clone().into();
        data["application"] = shown.application.clone().into();
        data["language"] = shown.language.clone().into();
        data["reviewed"] = result.reviewed.into();
        data["pages"] = shown.pages.len().into();
        data["transcript_segments"] = shown.segments.len().into();
    }
    data["note"] = DATA_NOTE.into();
    let mut picture = None;
    // No file and no problem: the user wanted it so.
    if entry.kind == Kind::Transcript {
        data["audio_file"] = "deleted by the user; the transcript is left".into();
        return Ok(Outcome::Reply(Reply { data, picture }));
    }
    data["file"] = entry.path.to_string_lossy().into_owned().into();
    let file = context.file(&entry);
    if let Err(why) = file {
        data["problem"] = String::from(why).into();
    } else if matches!(entry.kind, Kind::Image | Kind::Animation) {
        match shrunk(&entry.path, longest.clamp(200, 2048) as u32) {
            Ok(found) => picture = Some(found),
            Err(why) => data["problem"] = why.into(),
        }
    }
    Ok(Outcome::Reply(Reply { data, picture }))
}

fn shrunk(path: &Path, longest: u32) -> Result<(&'static str, String), String> {
    let cannot = "The picture cannot be opened.";
    let size = std::fs::metadata(path).map_err(|_| cannot)?.len();
    if size > LARGEST_PICTURE {
        return Err("The picture is too large to open.".into());
    }
    let bytes = std::fs::read(path).map_err(|_| cannot)?;
    let image: Bitmap = codec::decode(&bytes).map_err(|_| cannot)?;
    let image = spyglass_ui_model::flow::work::shrink(&image, longest, longest);
    let png = codec::encode(&image, Format::PngFast).map_err(|_| cannot)?;
    // Photos make large PNG files.
    if png.len() > 1_500_000 {
        let jpeg = codec::encode(&image, Format::Jpeg { quality: 85 }).map_err(|_| cannot)?;
        return Ok(("image/jpeg", STANDARD.encode(jpeg)));
    }
    Ok(("image/png", STANDARD.encode(png)))
}

pub(crate) fn text(context: &mut Context, arguments: &Value) -> Done {
    let entry = context.entry(arguments)?;
    let first = arguments["first_page"].as_u64().unwrap_or(1);
    let last = arguments["last_page"].as_u64().unwrap_or(u64::MAX);
    let result = result_of(context, &entry);
    let pages = result.as_ref().map_or(&[][..], |r| &r.shown().pages[..]);
    let (all, count) = if pages.is_empty() {
        // What Windows read when the capture was made.
        let text = entry.text.clone().unwrap_or_default();
        if text.is_empty() {
            return Err("No text has been read yet. Use read_file with want \"text\".".into());
        }
        (text, 1)
    } else {
        let chosen = pages
            .iter()
            .filter(|p| (first..=last).contains(&u64::from(p.number)));
        let parts: Vec<_> = chosen
            .map(|p| match pages.len() {
                1 => markdown::write(&p.blocks),
                _ => format!("<!-- page {} -->\n{}", p.number, markdown::write(&p.blocks)),
            })
            .collect();
        (parts.join("\n"), pages.len())
    };
    let (text, next) = piece(&all, &arguments["cursor"])?;
    done(json!({
        "id": entry.id,
        "data_from": file_name(&entry.path),
        "note": DATA_NOTE,
        "pages": count,
        "text": text,
        "next_cursor": next,
    }))
}

pub(crate) fn transcript(context: &mut Context, arguments: &Value) -> Done {
    let entry = context.entry(arguments)?;
    let result = result_of(context, &entry);
    let segments = result.as_ref().map_or(&[][..], |r| &r.shown().segments[..]);
    if segments.is_empty() {
        return Err("There is no transcript yet. Use read_file with want \"transcribe\".".into());
    }
    let mut data = json!({
        "id": entry.id,
        "data_from": file_name(&entry.path),
        "note": DATA_NOTE,
    });
    let format = arguments["format"].as_str().unwrap_or("segments");
    if format == "segments" {
        let from = number(&arguments["cursor"])?;
        let part: Vec<_> = segments.iter().skip(from).take(SEGMENTS).collect();
        let end = from + part.len();
        data["segments"] = json!(part);
        data["next_cursor"] = json!((end < segments.len()).then(|| end.to_string()));
        return done(data);
    }
    let all = match format {
        "srt" => Subtitles::Srt.write(segments),
        "txt" => Subtitles::Txt.write(segments),
        "md" => {
            let line = |s: &spyglass_core::ai::Segment| {
                let at = s.from_ms / 1000;
                let speaker = match s.speaker.is_empty() {
                    true => String::new(),
                    false => format!("**{}:** ", s.speaker),
                };
                format!("[{:02}:{:02}] {speaker}{}\n", at / 60, at % 60, s.text)
            };
            segments.iter().map(line).collect()
        }
        _ => return Err("format is segments, md, srt or txt.".into()),
    };
    let (text, next) = piece(&all, &arguments["cursor"])?;
    data["text"] = text.into();
    data["next_cursor"] = json!(next);
    done(data)
}
