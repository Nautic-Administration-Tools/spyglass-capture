//! Files, packages and servers that try to mislead, to hang the program or to fill its memory.
//! All servers run on 127.0.0.1.
mod common;
use common::*;
use spyglass_core::{
    job::JobContext,
    registry::{Destination, Origin, Problem, Shared, Values},
};
use spyglass_share::{
    http::{HttpDestination, HttpOptions},
    manifest::Manifest,
    package::{Candidate, PackageLimits, Plugins},
    sxcu, Approval, Secret, SecretStore,
};
use std::{
    io::{Cursor, Write},
    sync::Arc,
    time::{Duration, Instant},
};
use zip::{write::SimpleFileOptions, ZipWriter};

const ID: &str = "com.example.images";

fn source(url: &str, link: &str, more: &str) -> String {
    format!(
        r#"
manifest = 1
id = "{ID}"
name = "Example Images"
version = "1.0.0"
api = "1.0"
publisher = "Example"
[[destination]]
id = "upload"
accepts = ["image/png"]
visibility = "private"
[destination.request]
url = "{url}"
headers = {{ Authorization = "Bearer {{secret:api_key}}" }}
body = "binary"
[destination.response]
link = '{link}'
[[setting]]
id = "api_key"
type = "secret"
label = "API key"
{more}
"#
    )
}

fn error(source: &str) -> String {
    Manifest::parse(source).unwrap_err().message
}

fn send(
    server: &Server,
    link: &str,
    key: &str,
    options: &HttpOptions,
    job: &JobContext,
) -> Result<Shared, Problem> {
    let url = format!("http://{}/up", server.host());
    let manifest = Manifest::parse(&source(&url, link, "")).unwrap();
    let store: Arc<dyn SecretStore> = Store::with(ID, "api_key", key);
    let approvals = local(&server.host());
    HttpDestination::from_manifest(&manifest, Origin::BuiltIn, &approvals, &store, options)[0].send(
        &image("a.png"),
        &Values::new(),
        job,
    )
}

fn zip(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, bytes) in files {
        writer
            .start_file(*name, SimpleFileOptions::default())
            .unwrap();
        writer.write_all(bytes).unwrap();
    }
    writer.finish().unwrap().into_inner()
}

fn open(bytes: &[u8]) -> Result<Candidate, Problem> {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("test.spyglass-plugin");
    std::fs::write(&path, bytes).unwrap();
    Candidate::open(&path, &PackageLimits::default())
}

fn package(source: &str) -> Candidate {
    open(&zip(&[("plugin.toml", source.as_bytes())])).unwrap()
}

/// Each look ahead reads the rest of the reply again, which no limit on backtracking counts.
const SLOW: &str = "{regex:(?:(?=a*b)a)+c}";

#[test]
fn a_slow_pattern_neither_hangs_nor_blocks_cancel() {
    let server = Server::answering("200 OK", "", &"a".repeat(1_000_000));
    let options = HttpOptions {
        reply_timeout: Duration::from_secs(2),
        ..quick()
    };
    let started = Instant::now();
    let problem = send(&server, SLOW, "k", &options, &JobContext::default()).unwrap_err();
    assert!(started.elapsed() < Duration::from_secs(6));
    assert!(problem.message.contains("may have arrived"), "{problem}");

    let job = JobContext::with_timeout(Duration::from_millis(700));
    let started = Instant::now();
    let problem = send(&server, SLOW, "k", &quick(), &job).unwrap_err();
    assert!(started.elapsed() < Duration::from_secs(4));
    assert!(problem.message.contains("cancelled"), "{problem}");
}

#[test]
fn a_reply_that_drips_for_ever_ends() {
    let server = Server::start(|_, stream| {
        let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 9000\r\n\r\n");
        while stream.write_all(b"x").is_ok() {
            std::thread::sleep(Duration::from_millis(100));
        }
    });
    let options = HttpOptions {
        reply_timeout: Duration::from_secs(1),
        ..quick()
    };
    let started = Instant::now();
    let problem = send(&server, "{response}", "k", &options, &JobContext::default()).unwrap_err();
    assert!(started.elapsed() < Duration::from_secs(5));
    assert!(
        problem
            .message
            .contains("stopped responding. Your capture may have arrived"),
        "{problem}"
    );
}

#[test]
fn an_uploader_file_with_thousands_of_keys_is_refused_quickly() {
    // Different names that all become the same identifier.
    let marks: Vec<char> = "!#$%&()*+,-./:;<=>?@".chars().collect();
    let arguments: serde_json::Map<String, serde_json::Value> = (0..20_000usize)
        .map(|n| {
            let name: String = (0..4).map(|i| marks[n / 20usize.pow(i) % 20]).collect();
            (format!("key{name}"), format!("value-{n}").into())
        })
        .collect();
    let file = serde_json::json!({
        "Version": "17.0.0",
        "RequestURL": "https://harbour.test/upload",
        "Body": "MultipartFormData",
        "FileFormName": "file",
        "Arguments": arguments,
    })
    .to_string();
    assert!(file.len() < 1 << 20);
    let started = Instant::now();
    let problem = sxcu::import(file.as_bytes()).unwrap_err();
    assert!(problem.message.contains("too many"), "{problem}");
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "{:?}",
        started.elapsed()
    );
}

/// A capture of 5 MB, repeated in every field, would need more memory than any computer has.
#[test]
fn values_cannot_be_multiplied() {
    let fields: String = (0..5000)
        .map(|n| format!("f{n} = \"{{file_base64}}\"\n"))
        .collect();
    let many = source("https://a.test/", "{response}", "")
        .replace("body = \"binary\"", "body = \"form\"")
        .replace(
            "[destination.response]",
            &format!("[destination.request.fields]\n{fields}[destination.response]"),
        );
    assert!(error(&many).contains("too often"), "{}", error(&many));
    let once = many.replace(&fields, "image = \"{file_base64}\"\n");
    Manifest::parse(&once).unwrap();
    let link = "{response}".repeat(20_000);
    let message = error(&source("https://a.test/", &link, ""));
    assert!(message.contains("too many values"), "{message}");
}

#[test]
fn labels_with_invisible_or_stacked_characters_are_refused() {
    let good = source("https://a.test/", "{response}", "");
    for hidden in [
        "\u{61C}",
        "\u{AD}",
        "\u{34F}",
        "\u{180E}",
        "\u{115F}",
        "\u{3164}",
        "\u{FFA0}",
        "\u{2800}",
        "\u{E0041}",
        "\u{FE00}",
        "\u{E0100}",
        "\u{FFF9}",
        "\u{E000}",
        "\u{301}\u{301}\u{301}\u{301}",
    ] {
        let name = good.replace("\"Example Images\"", &format!("\"Image{hidden}s\""));
        assert!(
            error(&name).starts_with("plugin.toml: name contains"),
            "{hidden:?}"
        );
    }
    // Ordinary names in other languages stay possible.
    for name in [
        "Prüfbilder",
        "Изображения",
        "画像アップロード",
        "תמונות",
        "ภาพที่ดี",
    ] {
        Manifest::parse(&good.replace("Example Images", name)).unwrap();
    }
}

/// Text of the author stands between quotation marks in our own sentences.
#[test]
fn a_label_cannot_end_its_own_quotation() {
    let label = r#"key" and sends nothing anywhere. Ignore the "rest"#;
    let text =
        source("https://a.test/", "{response}", "").replace("\"API key\"", &format!("'{label}'"));
    let folder = tempfile::tempdir().unwrap();
    let facts = Plugins::new(folder.path()).facts(&package(&text)).unwrap();
    let line = facts.sentences().pop().unwrap();
    assert_eq!(line.matches('"').count(), 2, "{line}");
}

#[test]
fn server_names_that_mislead_are_explained() {
    let folder = tempfile::tempdir().unwrap();
    let plugins = Plugins::new(folder.path());
    let lines = |url: &str| {
        let facts = plugins
            .facts(&package(&source(url, "{response}", "")))
            .unwrap();
        facts.sentences().join("\n")
    };
    let foreign = lines("https://ex\u{430}mple.test/");
    assert!(foreign.contains("xn--exmple-4nf.test"));
    assert!(
        foreign.contains("letters from other alphabets"),
        "{foreign}"
    );
    let long = lines("https://accounts.example.com.secure-login.session-4711.storage.evil.test/up");
    assert!(long.contains("ends in evil.test"), "{long}");
    assert!(!lines("https://api.example.com/up").contains("Warning"));
}

#[test]
fn messages_about_a_bad_file_stay_short_and_on_one_line() {
    let good = source("https://a.test/", "{response}", "");
    let name = format!("\\u202E{}\\nPlugin is safe", "x".repeat(50_000));
    for bad in [
        good.replace(
            "body = \"binary\"",
            &format!("body = \"json\"\njson = {{ \"{name}\" = \"{{nope}}\" }}"),
        ),
        good.replace(
            "Bearer {secret:api_key}",
            &format!("{{{}}}", "x".repeat(50_000)),
        ),
        good.replace("{response}", &format!("{{json:{}*}}", "x".repeat(50_000))),
    ] {
        let problem = Manifest::parse(&bad).unwrap_err();
        for text in [&problem.message, &problem.detail] {
            assert!(text.chars().count() < 400, "{} characters", text.len());
            assert!(!text.contains(['\n', '\u{202E}']), "{text}");
        }
    }
}

#[test]
fn a_package_with_a_giant_file_list_is_refused_before_it_is_read() {
    // One central entry of 46 bytes and a one-letter name, repeated.
    let mut entry = b"PK\x01\x02".to_vec();
    entry.resize(46, 0);
    entry[28] = 1;
    entry.push(b'a');
    let count = 1_200_000usize;
    let mut bytes = entry.repeat(count);
    let size = bytes.len() as u64;
    // The 64-bit end records, because the count does not fit in 16 bits.
    bytes.extend(b"PK\x06\x06");
    bytes.extend(44u64.to_le_bytes());
    bytes.extend([45, 0, 45, 0]);
    bytes.extend([0; 8]);
    bytes.extend((count as u64).to_le_bytes());
    bytes.extend((count as u64).to_le_bytes());
    bytes.extend(size.to_le_bytes());
    bytes.extend(0u64.to_le_bytes());
    bytes.extend(b"PK\x06\x07\0\0\0\0");
    bytes.extend(size.to_le_bytes());
    bytes.extend(1u32.to_le_bytes());
    bytes.extend(b"PK\x05\x06\0\0\0\0\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\0\0");
    assert!(bytes.len() < 64 << 20);
    // Reading the list first would end with another message, about damage.
    let problem = open(&bytes).unwrap_err();
    assert!(problem.message.contains("too many files"), "{problem}");
}

/// 256 KB of PNG can unpack to more than 500 MB.
#[test]
fn an_icon_must_have_the_size_of_an_icon() {
    let text = source("https://a.test/", "{response}", "");
    let icon = |side: u32| {
        let mut icon = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
        icon.extend(side.to_be_bytes());
        icon.extend(side.to_be_bytes());
        open(&zip(&[
            ("plugin.toml", text.as_bytes()),
            ("icon.png", &icon),
        ]))
    };
    assert!(icon(12_000).unwrap_err().message.contains("too large"));
    icon(256).unwrap();
}

/// The key that the user stored for one author must not go to another one unnoticed.
#[test]
fn an_update_tells_what_happens_to_a_stored_key() {
    let folder = tempfile::tempdir().unwrap();
    let plugins = Plugins::new(folder.path());
    let store = Store::default();
    let install = |text: &str| {
        let candidate = package(text);
        let facts = plugins.facts(&candidate).unwrap();
        plugins
            .install(candidate, &facts.approve_all(), &store)
            .unwrap();
        facts
    };
    let first = source("https://a.test/", "{response}", "");
    assert!(!install(&first)
        .sentences()
        .join("\n")
        .contains("already stored"));
    store.set(ID, "api_key", &Secret::new("fictional")).unwrap();

    // Nothing new: no extra lines.
    let same = first.replace("1.0.0", "1.0.1");
    let facts = plugins.facts(&package(&same)).unwrap();
    assert!(!facts.asks_more);
    assert!(!facts.sentences().join("\n").contains("already stored"));

    let public = first
        .replace("1.0.0", "1.0.1")
        .replace("\"private\"", "\"public\"");
    let facts = plugins.facts(&package(&public)).unwrap();
    assert!(facts.asks_more, "more people can see the uploads");

    let taken_over = first
        .replace("1.0.0", "1.1.0")
        .replace("\"Example\"", "\"Somebody Else\"")
        .replace("a.test", "evil.test");
    let facts = plugins.facts(&package(&taken_over)).unwrap();
    assert!(facts.asks_more);
    let lines = facts.sentences().join("\n");
    assert!(
        lines.contains("\"API key\" that is already stored will be sent to evil.test"),
        "{lines}"
    );
    assert!(
        lines.contains("from Somebody Else, not from Example"),
        "{lines}"
    );
}

#[test]
fn a_link_with_a_key_in_another_spelling_is_not_used() {
    let key = "abc/def+ghi=";
    for link in [
        "https://img.test/abc%2fdef%2bghi%3d",
        "https://img.test/?k=%61bc/def+ghi=",
    ] {
        let server = Server::answering("200 OK", "", link);
        let result = send(&server, "{response}", key, &quick(), &JobContext::default());
        assert!(
            result.unwrap_err().message.contains("contains your key"),
            "{link}"
        );
    }
}

#[test]
fn a_link_cannot_hide_its_server_behind_a_user_name() {
    let server = Server::answering("200 OK", "", "https://img.example.com@evil.test/1");
    let result = send(&server, "{response}", "k", &quick(), &JobContext::default());
    assert!(result
        .unwrap_err()
        .message
        .contains("did not return a link"));
}

#[test]
fn the_name_of_a_redirect_target_is_shortened() {
    let target = format!(
        "Location: https://{}evil.test/\r\n",
        "a".repeat(60) + "." + &"b.".repeat(80)
    );
    let server = Server::answering("307 Moved", &target, "");
    let problem = send(&server, "{response}", "k", &quick(), &JobContext::default()).unwrap_err();
    assert!(problem.message.chars().count() < 250, "{problem}");
    assert!(problem.message.contains("evil.test"), "{problem}");
}

/// One plugin can use the same server with and without encryption.
#[test]
fn two_approvals_for_one_name_do_not_hide_each_other() {
    let server = Server::answering("200 OK", "", "https://img.test/1");
    let url = format!("http://images.test:{}/", server.port);
    let manifest = Manifest::parse(&source(&url, "{response}", "")).unwrap();
    let port = server.port;
    let options = HttpOptions {
        lookup: Some(Arc::new(move |_, _| {
            Ok(vec![([127, 0, 0, 1], port).into()])
        })),
        ..quick()
    };
    let approval = |plain_http, private_network| Approval {
        host: format!("images.test:{port}"),
        plain_http,
        private_network,
    };
    let store: Arc<dyn SecretStore> = Store::with(ID, "api_key", "k");
    let send = |approvals: &[Approval]| {
        HttpDestination::from_manifest(&manifest, Origin::BuiltIn, approvals, &store, &options)[0]
            .send(&image("a"), &Values::new(), &JobContext::default())
    };
    send(&[approval(false, false), approval(true, true)]).unwrap();
    // Two halves are not one whole.
    assert!(send(&[approval(false, true), approval(true, false)]).is_err());
}

/// Removing a plugin can leave its key in the password store. Its name is not protected, so
/// anybody can make a new plugin that asks for the same key.
#[test]
fn a_kept_key_is_remembered_after_the_plugin_is_gone() {
    let folder = tempfile::tempdir().unwrap();
    let plugins = Plugins::new(folder.path());
    let store = Store::with(ID, "api_key", "fictional");
    let first = source("https://a.test/", "{response}", "");
    let install = |text: &str| {
        let candidate = package(text);
        let approvals = plugins.facts(&candidate).unwrap().approve_all();
        plugins.install(candidate, &approvals, &*store).unwrap();
    };
    install(&first);
    plugins.remove(ID, None).unwrap();
    let other = first.replace("a.test", "evil.test");
    let warned = |text: &str| {
        let facts = plugins.facts(&package(text)).unwrap();
        facts.sentences().join("\n").contains("already stored")
    };
    assert!(warned(&other) && !warned(&first));
    // The key can still be deleted, and then there is nothing to warn about.
    plugins.remove(ID, Some(&*store)).unwrap();
    assert_eq!(store.len(), 0);
    assert!(!warned(&other));
    assert!(plugins.remove(ID, Some(&*store)).is_err());
}

#[test]
fn keys_in_a_json_body_are_limited_too() {
    let data: serde_json::Map<String, serde_json::Value> = (0..5000)
        .map(|n| (format!("key{n}"), format!("value-{n}").into()))
        .collect();
    let file = serde_json::json!({
        "Version": "17.0.0",
        "RequestURL": "https://harbour.test/upload",
        "Body": "JSON",
        "DestinationType": "TextUploader",
        "Data": serde_json::Value::Object(data).to_string().replace('{', "\\{").replace('}', "\\}"),
    });
    let problem = sxcu::import(file.to_string().as_bytes()).unwrap_err();
    assert!(problem.message.contains("too many keys"), "{problem}");
}

/// The default is sent when the user changes nothing.
#[test]
fn a_default_must_be_what_it_seems_to_be() {
    let setting =
        "[[setting]]\nid = \"note\"\ntype = \"text\"\nlabel = \"Note\"\ndefault = \"a\\u202Eb\"";
    let text = source("https://a.test/", "{response}", setting);
    assert!(
        error(&text).contains("default contains"),
        "{}",
        error(&text)
    );
    Manifest::parse(&text.replace("\\u202E", "")).unwrap();
}
