//! Sends to a server on 127.0.0.1 only.
mod common;
use common::*;
use spyglass_core::{
    job::JobContext,
    registry::{Destination, Origin, Problem, Shared, Value, Values},
};
use spyglass_share::{
    http::{HttpDestination, HttpOptions, PRIVATE_NETWORK},
    manifest::Manifest,
    Approval, SecretStore,
};
use std::{
    io::Write,
    sync::Arc,
    time::{Duration, Instant},
};

const ID: &str = "com.example.images";
const KEY: &str = "fictional-key-4711";
const LINK: &str = r#"{"data":{"url":"https://img.example/1.png"}}"#;

fn manifest(url: &str, request: &str, response: &str) -> Manifest {
    let source = format!(
        r#"
manifest = 1
id = "{ID}"
name = "Example Images"
version = "1.0.0"
api = "1.0"
publisher = "Example"
[[destination]]
id = "upload"
accepts = ["image/png", "text/plain"]
visibility = "anyone-with-link"
[destination.request]
url = "{url}"
{request}
[destination.response]
link = "{{json:data.url}}"
{response}
[[setting]]
id = "api_key"
type = "secret"
label = "API key"
[[setting]]
id = "album"
type = "text"
label = "Album"
"#
    );
    Manifest::parse(&source).unwrap()
}

const MULTIPART: &str = r#"
body = "multipart"
file_field = "file"
headers = { Authorization = "Bearer {secret:api_key}" }
fields = { album = "{setting:album}", title = "{filename}" }
"#;

fn destination(
    manifest: &Manifest,
    approvals: &[Approval],
    options: &HttpOptions,
) -> HttpDestination {
    let store: Arc<dyn SecretStore> = Store::with(ID, "api_key", KEY);
    HttpDestination::from_manifest(manifest, Origin::BuiltIn, approvals, &store, options).remove(0)
}

fn album(text: &str) -> Values {
    [("album".to_string(), Value::Text(text.into()))].into()
}

fn send(server: &Server, request: &str, response: &str) -> Result<Shared, Problem> {
    send_as(server, "/upload", request, response, "shot.png", "Harbour")
}

fn send_as(
    server: &Server,
    path: &str,
    request: &str,
    response: &str,
    name: &str,
    setting: &str,
) -> Result<Shared, Problem> {
    let manifest = manifest(
        &format!("http://{}{path}", server.host()),
        request,
        response,
    );
    let destination = destination(&manifest, &local(&server.host()), &quick());
    let result = destination.send(&image(name), &album(setting), &JobContext::default());
    if let Err(problem) = &result {
        assert!(!format!("{problem:?}").contains(KEY), "{problem:?}");
    }
    result
}

#[test]
fn multipart_upload_returns_the_links() {
    let body = r#"{"data":{"url":"https://img.example/1.png","del":"https://img.example/d/1"}}"#;
    let server = Server::answering("200 OK", "", body);
    let shared = send(&server, MULTIPART, "delete_link = \"{json:data.del}\"").unwrap();
    assert_eq!(shared.link.unwrap(), "https://img.example/1.png");
    assert_eq!(shared.delete_link.unwrap(), "https://img.example/d/1");
    let request = server.only_request();
    assert_eq!(request.line, "POST /upload HTTP/1.1");
    assert_eq!(request.header("authorization"), format!("Bearer {KEY}"));
    assert_eq!(request.header("user-agent"), "SpyglassCapture");
    let boundary = request
        .header("content-type")
        .split_once("boundary=")
        .unwrap()
        .1
        .to_string();
    let text = request.text();
    assert!(text.ends_with(&format!("\r\n--{boundary}--\r\n")));
    assert!(text.contains("name=\"album\"\r\n\r\nHarbour\r\n"));
    assert!(
        text.contains("name=\"file\"; filename=\"shot.png\"\r\nContent-Type: image/png\r\n\r\n")
    );
    assert!(text.contains("PNG fictional image bytes\r\n"));
}

#[test]
fn form_json_and_binary_bodies() {
    let server = Server::answering("200 OK", "", LINK);
    let form = r#"
body = "form"
fields = { image = "{file_base64}", "a b" = "{setting:album}&x=1" }"#;
    send_as(&server, "/", form, "", "a.png", "x&admin=1").unwrap();
    let json = r#"
method = "PUT"
body = "json"
json = { title = "{filename}", deep = [{ album = "{setting:album}", n = 3 }], image = "{file_base64}" }"#;
    let nasty = r#"","admin":true,"x":"\"#;
    send_as(&server, "/", json, "", "a.png", nasty).unwrap();
    send(&server, "body = \"binary\"", "").unwrap();
    let requests = server.requests();
    let form = requests[0].text();
    assert!(form.starts_with("image=iVBORyBmaWN0"), "{form}");
    assert!(form.ends_with("&a+b=x%26admin%3D1%26x%3D1"), "{form}");
    let body: serde_json::Value = serde_json::from_slice(&requests[1].body).unwrap();
    assert!(requests[1].line.starts_with("PUT "));
    assert_eq!(body["deep"][0]["album"], nasty);
    assert_eq!(body["deep"][0]["n"], 3);
    assert_eq!(body.as_object().unwrap().len(), 3);
    assert_eq!(requests[2].header("content-type"), "image/png");
    assert_eq!(requests[2].body, *image("").bytes);
}

#[test]
fn a_file_name_cannot_inject() {
    let server = Server::answering("200 OK", "", LINK);
    let request = r#"
body = "multipart"
file_field = "file"
headers = { X-Name = 'inline; filename="{filename}"' }"#;
    let name = "a\"\r\nX-Evil: 1\r\n\r\n; b=\"ü&c=d#e?.png";
    send_as(&server, "/{filename}?n={filename}", request, "", name, "").unwrap();
    let request = server.only_request();
    assert!(request.headers.iter().all(|(n, _)| !n.contains("Evil")));
    assert!(!request.text().contains("\r\nX-Evil"));
    let shown = request.header("x-name");
    assert_eq!(shown.matches('"').count(), 2, "{shown}");
    assert_eq!(shown.matches(';').count(), 1, "{shown}");
    let path = request.line.split(' ').nth(1).unwrap();
    assert_eq!(
        (path.matches('?').count(), path.matches('&').count()),
        (1, 0),
        "{path}"
    );
    assert_eq!(path.matches('/').count(), 1, "{path}");
}

#[test]
fn a_setting_or_secret_cannot_inject() {
    let server = Server::answering("200 OK", "", LINK);
    let header = "body = \"binary\"\nheaders = { X-Album = \"{setting:album}\" }";
    let problem = send_as(&server, "/", header, "", "a.png", "a\r\nX-Evil: 1").unwrap_err();
    assert!(problem.message.contains("X-Album"), "{problem}");
    // A value that is a whole path segment must not climb.
    for value in ["..", ".", "%2e%2e"] {
        let result = send_as(
            &server,
            "/v1/{setting:album}/up",
            "body = \"binary\"",
            "",
            "a",
            value,
        );
        assert_eq!(result.is_err(), value != "%2e%2e", "{value}");
    }
    send_as(
        &server,
        "/v1/{setting:album}/up",
        "body = \"binary\"",
        "",
        "a",
        "../x?y=1#z",
    )
    .unwrap();
    let requests = server.requests();
    assert_eq!(requests.len(), 2);
    assert!(
        requests[0].line.starts_with("POST /v1/%252e%252e/up "),
        "{}",
        requests[0].line
    );
    assert!(requests[1]
        .line
        .starts_with("POST /v1/..%2Fx%3Fy%3D1%23z/up "));

    let manifest = manifest(&format!("http://{}/", server.host()), MULTIPART, "");
    let secret = "abc\r\nX-Evil: 1";
    let store: Arc<dyn SecretStore> = Store::with(ID, "api_key", secret);
    let approvals = local(&server.host());
    let destination =
        HttpDestination::from_manifest(&manifest, Origin::BuiltIn, &approvals, &store, &quick());
    let problem = destination[0]
        .send(&image("a"), &Values::new(), &JobContext::default())
        .unwrap_err();
    assert!(!format!("{problem:?}").contains("abc"), "{problem:?}");
    assert_eq!(server.connections(), 2);
}

/// Acceptance test A3.
#[test]
fn a_redirect_to_another_host_is_stopped() {
    let other = Server::answering("200 OK", "", LINK);
    for status in [
        "301 Moved",
        "302 Found",
        "303 See Other",
        "307 Temporary",
        "308 Permanent",
    ] {
        for target in [
            format!("http://{}/steal", other.host()),
            format!("http://localhost:{}/steal", other.port),
            format!("//{}/steal", other.host()),
        ] {
            let server = Server::answering(status, &format!("Location: {target}\r\n"), "");
            let problem = send(&server, MULTIPART, "").unwrap_err();
            assert!(
                problem.message.contains(&other.port.to_string()),
                "{problem}"
            );
            assert!(server.only_request().text().contains("fictional image"));
        }
    }
    assert_eq!(other.connections(), 0);
}

#[test]
fn a_redirect_on_the_same_host_is_followed() {
    let start = |status: &'static str| {
        Server::start(move |request, stream| {
            let reply = if request.line.contains("/upload") {
                answer(status, "Location: /done\r\n", "")
            } else {
                answer("200 OK", "", LINK)
            };
            let _ = stream.write_all(reply.as_bytes());
        })
    };
    let server = start("307 Temporary Redirect");
    send(&server, MULTIPART, "").unwrap();
    let requests = server.requests();
    assert_eq!(requests[1].line, "POST /done HTTP/1.1");
    assert_eq!(requests[0].body, requests[1].body);

    let server = start("303 See Other");
    send(&server, MULTIPART, "").unwrap();
    let requests = server.requests();
    assert_eq!(requests[1].line, "GET /done HTTP/1.1");
    assert!(requests[1].body.is_empty() && requests[1].header("content-type").is_empty());

    let server = Server::answering("307 Again", "Location: /upload\r\n", "");
    let problem = send(&server, MULTIPART, "").unwrap_err();
    assert!(problem.message.contains("kept sending"), "{problem}");
    assert_eq!(server.requests().len(), 6);
}

#[test]
fn a_post_is_never_repeated() {
    let server = Server::start(|_, _| {});
    let problem = send(&server, MULTIPART, "").unwrap_err();
    assert!(problem.message.contains("may have arrived"), "{problem}");
    let busy = Server::answering("503 Busy", "Retry-After: 0\r\n", "");
    assert!(send(&busy, MULTIPART, "")
        .unwrap_err()
        .message
        .contains("Try again later"));
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!((server.connections(), busy.connections()), (1, 1));
}

/// Acceptance test A9.
#[test]
fn a_silent_server_can_be_cancelled() {
    let server = Server::start(|_, _| std::thread::sleep(Duration::from_secs(20)));
    let folder = tempfile::tempdir().unwrap();
    let saved = folder.path().join("shot.png");
    std::fs::write(&saved, &image("").bytes).unwrap();
    let manifest = manifest(&format!("http://{}/", server.host()), MULTIPART, "");
    let options = HttpOptions {
        idle_timeout: Duration::from_secs(60),
        ..quick()
    };
    let destination = destination(&manifest, &local(&server.host()), &options);
    let job = JobContext::default();
    let stop = job.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        stop.cancel();
    });
    let started = Instant::now();
    let problem = destination
        .send(&image("shot.png"), &Values::new(), &job)
        .unwrap_err();
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "{:?}",
        started.elapsed()
    );
    assert!(
        problem.message.starts_with("Sharing was cancelled"),
        "{problem}"
    );
    assert_eq!(std::fs::read(saved).unwrap(), *image("").bytes);
}

#[test]
fn a_silent_server_times_out() {
    let server = Server::start(|_, _| std::thread::sleep(Duration::from_secs(20)));
    let manifest = manifest(&format!("http://{}/", server.host()), MULTIPART, "");
    let options = HttpOptions {
        idle_timeout: Duration::from_millis(300),
        ..quick()
    };
    let destination = destination(&manifest, &local(&server.host()), &options);
    let problem = destination
        .send(&image("a"), &Values::new(), &JobContext::default())
        .unwrap_err();
    assert!(problem.message.contains("stopped responding"), "{problem}");
}

#[test]
fn an_upload_that_nobody_reads_can_be_cancelled() {
    // Accepts the connection and never reads, so the send buffers fill up.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let host = listener.local_addr().unwrap().to_string();
    let manifest = manifest(&format!("http://{host}/"), "body = \"binary\"", "");
    let destination = destination(&manifest, &local(&host), &quick());
    let mut item = image("a.png");
    item.bytes = vec![7; 64 << 20].into();
    let job = JobContext::with_timeout(Duration::from_millis(400));
    let started = Instant::now();
    let problem = destination.send(&item, &Values::new(), &job).unwrap_err();
    assert_eq!(problem.message, "Sharing was cancelled");
    assert!(started.elapsed() < Duration::from_secs(3));
}

#[test]
fn a_large_upload_arrives_whole() {
    let server = Server::answering("200 OK", "", LINK);
    let manifest = manifest(
        &format!("http://{}/", server.host()),
        "body = \"binary\"",
        "",
    );
    let destination = destination(&manifest, &local(&server.host()), &quick());
    let mut item = image("a.png");
    item.bytes = (0..5_000_000u32)
        .map(|n| (n % 251) as u8)
        .collect::<Vec<_>>()
        .into();
    destination
        .send(&item, &Values::new(), &JobContext::default())
        .unwrap();
    assert!(server.only_request().body == *item.bytes);
}

#[test]
fn an_endless_reply_is_cut_off() {
    for head in ["HTTP/1.1 200 OK\r\n\r\n", "HTTP/1.1 200 OK\r\nX: "] {
        let server = Server::start(move |_, stream| {
            let _ = stream.write_all(head.as_bytes());
            while stream.write_all(&[b'a'; 4096]).is_ok() {}
        });
        let started = Instant::now();
        let problem = send(&server, MULTIPART, "").unwrap_err();
        assert!(started.elapsed() < Duration::from_secs(5));
        assert!(problem.message.contains("may have arrived"), "{problem}");
    }
}

#[test]
fn only_approved_servers_are_contacted() {
    let server = Server::answering("200 OK", "", LINK);
    let port = server.port;
    // A public-looking name that leads to this computer, as in a DNS rebinding attack.
    let lookup = Arc::new(move |_: &str, _: u16| Ok(vec![([127, 0, 0, 1], port).into()]));
    let options = HttpOptions {
        lookup: Some(lookup),
        ..quick()
    };
    let manifest = manifest("http://images.test/upload", MULTIPART, "");
    let attempt = |host: &str, plain_http, private_network| {
        let approvals = [Approval {
            host: host.into(),
            plain_http,
            private_network,
        }];
        destination(&manifest, &approvals, &options).send(
            &image("a"),
            &Values::new(),
            &JobContext::default(),
        )
    };
    let problem = attempt("other.test", true, true).unwrap_err();
    assert!(
        problem.message.contains("not approved images.test"),
        "{problem}"
    );
    let problem = attempt("images.test", false, true).unwrap_err();
    assert!(problem.message.contains("secure connection"), "{problem}");
    let problem = attempt("images.test", true, false).unwrap_err();
    assert_eq!(problem.detail, format!("{PRIVATE_NETWORK}images.test"));
    assert_eq!(server.connections(), 0);
    attempt("images.test", true, true).unwrap();
    assert_eq!(server.only_request().header("host"), "images.test");
}

#[test]
fn a_local_address_needs_approval_too() {
    let server = Server::answering("200 OK", "", LINK);
    let manifest = manifest(&format!("http://{}/", server.host()), MULTIPART, "");
    let approvals = [Approval {
        host: server.host(),
        plain_http: true,
        private_network: false,
    }];
    let problem = destination(&manifest, &approvals, &quick())
        .send(&image("a"), &Values::new(), &JobContext::default())
        .unwrap_err();
    assert!(problem.detail.starts_with(PRIVATE_NETWORK), "{problem:?}");
    assert_eq!(server.connections(), 0);
}

/// Acceptance test A7, for replies that repeat the key.
#[test]
fn a_reply_cannot_reveal_the_key() {
    let error = "error = \"{json:error}\"";
    let body = format!(r#"{{"error":"bad\r\nkey {KEY} (Bearer {KEY})"}}"#);
    let server = Server::answering("403 Forbidden", "", &body);
    let problem = send(&server, MULTIPART, error).unwrap_err();
    assert!(problem
        .message
        .ends_with("refused the upload: bad key [hidden] (Bearer [hidden])"));

    let body = format!(r#"{{"data":{{"url":"https://img.example/1?k={KEY}"}}}}"#);
    let server = Server::answering("200 OK", "", &body);
    let problem = send(&server, MULTIPART, "").unwrap_err();
    assert!(problem.message.contains("contains your key"), "{problem}");

    let body = format!(r#"{{"data":{{"url":"https://img.example/1","del":"https://a/{KEY}"}}}}"#);
    let server = Server::answering("200 OK", "", &body);
    let shared = send(&server, MULTIPART, "delete_link = \"{json:data.del}\"").unwrap();
    assert_eq!(shared.delete_link, None);
}

#[test]
fn only_a_web_address_counts_as_a_link() {
    for url in [
        "javascript:alert(1)",
        "file:///c:/x",
        "",
        "just text",
        "https://a/\\u0000b",
    ] {
        let server = Server::answering("200 OK", "", &format!(r#"{{"data":{{"url":"{url}"}}}}"#));
        let problem = send(&server, MULTIPART, "").unwrap_err();
        assert!(
            problem.message.contains("did not return a link"),
            "{url}: {problem}"
        );
    }
    let server = Server::answering("200 OK", "", r#"{"error":"album is full"}"#);
    let problem = send(&server, MULTIPART, "error = \"{json:error}\"").unwrap_err();
    assert!(problem.message.ends_with("album is full"), "{problem}");
}

#[test]
fn explains_what_is_missing() {
    let server = Server::answering("200 OK", "", LINK);
    let manifest = manifest(&format!("http://{}/", server.host()), MULTIPART, "");
    let store: Arc<dyn SecretStore> = Arc::new(Store::default());
    let approvals = local(&server.host());
    let destination =
        HttpDestination::from_manifest(&manifest, Origin::BuiltIn, &approvals, &store, &quick());
    let send = |item, values: &Values| {
        destination[0]
            .send(&item, values, &JobContext::default())
            .unwrap_err()
            .message
    };
    assert!(send(image("a"), &Values::new()).contains("Enter \"API key\""));
    let mut video = image("a");
    video.media_type = "video/mp4".into();
    assert!(send(video, &Values::new()).contains("does not accept"));
    let wrong = [("album".to_string(), Value::Number(1.0))].into();
    assert!(send(image("a"), &wrong).contains("\"Album\""));
    let disclosure = destination[0].disclosure(&Values::new());
    assert_eq!(disclosure.target, server.host());
    assert!(disclosure.leaves_computer);
    assert_eq!(server.connections(), 0);
}
