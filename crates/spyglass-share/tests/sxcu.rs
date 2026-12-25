//! Fictional uploader files, written for these tests.
mod common;
use common::*;
use serde_json::{json, Value};
use spyglass_core::{
    job::JobContext,
    registry::{Export, Registry, Shared, Values},
};
use spyglass_share::{
    package::{Candidate, Plugins},
    register, sxcu,
};
use std::sync::Arc;

const KEY: &str = "fictional-key-4711";

fn uploader(change: Value) -> Value {
    let mut file = json!({
        "Version": "17.0.0",
        "Name": "Harbour Images",
        "DestinationType": "ImageUploader, FileUploader",
        "RequestMethod": "POST",
        "RequestURL": "https://harbour.test/upload",
        "Body": "MultipartFormData",
        "FileFormName": "file",
        "URL": "{json:data.link}"
    });
    for (key, value) in change.as_object().unwrap() {
        file[key] = value.clone();
    }
    file
}

fn import(change: Value) -> sxcu::Imported {
    sxcu::import(uploader(change).to_string().as_bytes()).unwrap()
}

fn refused(change: Value) -> String {
    let problem = sxcu::import(uploader(change).to_string().as_bytes()).unwrap_err();
    assert!(!format!("{problem:?}").contains(KEY), "{problem:?}");
    problem.message
}

/// Import, install and send, as a user would.
fn share(server: &Server, change: Value, item: &Export) -> Shared {
    let folder = tempfile::tempdir().unwrap();
    let plugins = Plugins::new(folder.path());
    let store = Arc::new(Store::default());
    let candidate = Candidate::from_sxcu(import(change));
    let id = candidate.manifest.id.clone();
    let facts = plugins.facts(&candidate).unwrap();
    assert_eq!(facts.servers[0].server.host, server.host());
    plugins
        .install(candidate, &facts.approve_all(), &*store)
        .unwrap();
    assert_eq!(server.connections(), 0);
    let source = std::fs::read_to_string(
        folder
            .path()
            .join("plugins")
            .join(&id)
            .join("1.0.0")
            .join("plugin.toml"),
    );
    assert!(!source.unwrap().contains(KEY));
    let mut registry = Registry::default();
    assert!(register(&mut registry, Some(&plugins), store, &quick()).is_empty());
    let destination = registry.destination(&format!("{id}/upload")).unwrap();
    destination
        .send(item, &Values::new(), &JobContext::default())
        .unwrap()
}

/// Acceptance test A4, current notation.
#[test]
fn a_current_file_gives_the_right_link() {
    let server = Server::answering("200 OK", "", r#"{"files":[{"id":"a1","del":"xyz"}]}"#);
    let change = json!({
        "RequestURL": format!("http://{}/api/upload", server.host()),
        "Parameters": { "private": "true", "note": "a & b" },
        "Headers": { "Authorization": format!("Bearer {KEY}"), "X-Name": "{filename}" },
        "Arguments": { "title": "%y {filename}", "token": KEY, "salt": "%ra{10}" },
        "URL": "https://i.harbour.test/{json:files[0].id}.png",
        "DeletionURL": "https://harbour.test/delete/{json:files[0].del}",
        "ErrorMessage": "{json:error}"
    });
    let shared = share(&server, change, &image("shot 1.png"));
    assert_eq!(shared.link.unwrap(), "https://i.harbour.test/a1.png");
    assert_eq!(
        shared.delete_link.unwrap(),
        "https://harbour.test/delete/xyz"
    );
    let request = server.only_request();
    let (path, query) = request.line.split_once('?').unwrap();
    assert_eq!(path, "POST /api/upload");
    assert!(
        query.contains("private=true") && query.contains("note=a%20%26%20b"),
        "{query}"
    );
    assert_eq!(request.header("authorization"), format!("Bearer {KEY}"));
    let text = request.text();
    assert!(
        text.contains(&format!("name=\"token\"\r\n\r\n{KEY}\r\n")),
        "{text}"
    );
    let title = text
        .split("name=\"title\"\r\n\r\n")
        .nth(1)
        .unwrap()
        .lines()
        .next()
        .unwrap();
    assert!(
        title.starts_with("20") && title.ends_with(" shot 1.png"),
        "{title}"
    );
    let salt = text
        .split("name=\"salt\"\r\n\r\n")
        .nth(1)
        .unwrap()
        .lines()
        .next()
        .unwrap();
    assert_eq!(salt.len(), 10);
}

/// Acceptance test A4, older notation.
#[test]
fn an_older_file_gives_the_right_link() {
    let reply = r#"<a href="https://i.harbour.test/7">x</a> <b del="https://harbour.test/d/7">"#;
    let server = Server::answering("200 OK", "", reply);
    let change = json!({
        "Version": "13.4.0",
        "RequestURL": format!("http://{}/up", server.host()),
        "Headers": { "Authorization": format!("Basic $base64:user:{KEY}$") },
        "Arguments": { "name": "$filename$", "price": "5$" },
        "RegexList": ["href=\"([^\"]{1,99})\"", "del=\"(?<link>.+?)\""],
        "URL": "$regex:1|1$",
        "DeletionURL": "$regex:2,link$"
    });
    let shared = share(&server, change, &image("a.png"));
    assert_eq!(shared.link.unwrap(), "https://i.harbour.test/7");
    assert_eq!(shared.delete_link.unwrap(), "https://harbour.test/d/7");
    let request = server.only_request();
    // user:fictional-key-4711
    assert_eq!(
        request.header("authorization"),
        "Basic dXNlcjpmaWN0aW9uYWwta2V5LTQ3MTE="
    );
    assert!(
        request.text().contains("\r\n\r\n5$\r\n") && request.text().contains("\r\n\r\na.png\r\n")
    );
}

#[test]
fn a_json_text_uploader_cannot_be_broken_by_the_text() {
    let server = Server::answering("200 OK", "", "https://harbour.test/t/1\n");
    let item = Export {
        file_name: "note.txt".into(),
        media_type: "text/plain".into(),
        bytes: br#"","admin":true,"x":"{filename}"#.as_slice().into(),
    };
    for (version, data) in [
        (
            "17.0.0",
            r#"\{"content":"{input}","api_key":"fictional-key-4711","n":[1,true]\}"#,
        ),
        (
            "13.7.1",
            r#"{"content":"$input$","api_key":"fictional-key-4711","n":[1,true]}"#,
        ),
    ] {
        let server = Server::answering("200 OK", "", "https://harbour.test/t/1\n");
        let change = json!({
            "Version": version, "DestinationType": "TextUploader", "Body": "JSON", "Data": data,
            "FileFormName": "", "URL": "", "RequestURL": format!("http://{}/t", server.host())
        });
        let shared = share(&server, change, &item);
        assert_eq!(shared.link.unwrap(), "https://harbour.test/t/1");
        let body: Value = serde_json::from_slice(&server.only_request().body).unwrap();
        let text = std::str::from_utf8(&item.bytes).unwrap();
        assert_eq!(
            body,
            json!({ "content": text, "api_key": KEY, "n": [1, true] })
        );
    }
    assert_eq!(server.connections(), 0);
}

#[test]
fn likely_keys_are_separated() {
    let hook = "Zx81Kq0fictional99Wm";
    let imported = import(json!({
        "RequestURL": format!("https://harbour.test/hooks/{hook}/up?api_key={KEY}&size=big"),
        "Headers": { "Authorization": "Client-ID abc123", "Accept": "application/json" },
        "Arguments": { "Early": format!("id {KEY}"), "password": "p%C3%A4ss", "again": KEY, "public": "true", "sign_key": "1" }
    }));
    let values: Vec<&str> = imported.secrets.iter().map(|s| s.value.expose()).collect();
    assert_eq!(
        values,
        [hook, KEY, "abc123", &format!("id {KEY}"), "p%C3%A4ss"]
    );
    for value in values {
        assert!(
            !imported.source.contains(value),
            "{value}: {}",
            imported.source
        );
        assert!(!format!("{imported:?}").contains(value));
    }
    assert!(imported.source.contains("Client-ID {secret:authorization}"));
    assert!(imported.source.contains("size=big"));
    let facts = Plugins::new("unused")
        .facts(&Candidate::from_sxcu(imported))
        .unwrap();
    assert!(facts.includes_secrets);
    assert_eq!(facts.servers[0].server.host, "harbour.test");
    assert!(facts
        .sentences()
        .iter()
        .any(|s| s.contains("already contains a key")));
}

#[test]
fn unsupported_parts_are_named() {
    for (change, expected) in [
        (
            json!({ "Version": "12.3.1" }),
            "Version is from ShareX 12.3.1",
        ),
        (json!({ "Version": "" }), "Version is missing"),
        (
            json!({ "DestinationType": "URLShortener" }),
            "URLShortener is not supported yet",
        ),
        (
            json!({ "DestinationType": "ImageUploader, URLSharingService" }),
            "URLSharingService",
        ),
        (json!({ "RequestMethod": "GET" }), "RequestMethod GET"),
        (json!({ "Body": "XML" }), "Body xml"),
        (json!({ "Body": "None" }), "Body is empty"),
        (json!({ "URL": "{xml:/a/b}" }), "URL uses \"xml\""),
        (
            json!({ "URL": "https://{select:a|b}/{response}" }),
            "URL uses \"select\"",
        ),
        (
            json!({ "Arguments": { "a": "{inputbox:Title}" } }),
            "Arguments.a uses \"inputbox\"",
        ),
        (
            json!({ "Version": "13.0.0", "Arguments": { "a": "$prompt$" } }),
            "Arguments.a uses",
        ),
        (json!({ "URL": "{json:a[?(@.b)]}" }), "URL {json:a[?(@.b)]}"),
        (json!({ "Arguments": { "a": "%pn" } }), "name token %pn"),
        (
            json!({ "RequestURL": "https://{random:a|b}.test/" }),
            "url must",
        ),
        (
            json!({ "RequestURL": "https://good.test@evil.test/" }),
            "user name",
        ),
        (
            json!({ "Body": "JSON", "Data": "[1,", "FileFormName": "" }),
            "Data is not correct JSON",
        ),
        (
            json!({ "Body": "FormURLEncoded", "Arguments": { "t": "{input}" } }),
            "only sends text",
        ),
        (json!({ "FileFormName": "" }), "only sends text"),
        (json!({ "Surprise": 1 }), "Surprise is not supported"),
        (json!({ "RegexList": ["a"] }), "RegexList"),
        (
            json!({ "Version": "13.0.0", "URL": "$regex:3|1$", "RegexList": ["a"] }),
            "pattern 3",
        ),
        (
            json!({ "Headers": { "X-Key": KEY }, "DeletionURL": format!("https://a.test/{KEY}") }),
            "DeletionURL contains a key",
        ),
        (
            json!({ "Headers": { "X-Key": format!("{KEY}{{") } }),
            "Headers.X-Key",
        ),
    ] {
        let message = refused(change.clone());
        assert!(message.contains(expected), "{change}: {message}");
    }
    assert!(sxcu::import(b"{").is_err() && sxcu::import(b"[]").is_err());
}

#[test]
fn small_differences_are_accepted_or_explained() {
    let imported = import(json!({
        "Name": "", "Headers": { "content-type": "multipart/form-data" }, "Parameters": null,
        "ThumbnailURL": "{json:data.thumb}", "RequestURL": "https://harbour.test/a%20b%d0?x=1"
    }));
    assert_eq!(imported.manifest.name, "harbour.test");
    assert_eq!(imported.notes.len(), 2);
    assert!(
        imported.source.contains("a%20b%d0?x=1"),
        "{}",
        imported.source
    );
    // The same content gives the same plugin; another server gives another one.
    assert_eq!(import(json!({})).manifest.id, import(json!({})).manifest.id);
    let other = import(json!({ "RequestURL": "https://other.test/" }));
    assert_ne!(import(json!({})).manifest.id, other.manifest.id);
    let with_mark = [b"\xEF\xBB\xBF", uploader(json!({})).to_string().as_bytes()].concat();
    assert!(sxcu::import(&with_mark).is_ok());
}
