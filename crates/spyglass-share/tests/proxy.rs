//! A proxy on 127.0.0.1. Names such as `images.test` exist only here.
mod common;
use common::*;
use spyglass_core::{
    job::JobContext,
    registry::{Destination, Origin, Problem, Shared, Values},
};
use spyglass_share::{
    http::{HttpDestination, HttpOptions, PRIVATE_NETWORK},
    manifest::Manifest,
    Approval, SecretStore,
};
use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

const KEY: &str = "fictional-key-4711";

struct Proxy {
    address: String,
    heads: Arc<Mutex<Vec<String>>>,
}

/// Answers with `reply` and then connects everything to `server`.
fn proxy(reply: &'static str, server: u16) -> Proxy {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let heads: Arc<Mutex<Vec<String>>> = Arc::default();
    let seen = heads.clone();
    std::thread::spawn(move || {
        for mut client in listener.incoming().flatten() {
            let mut head = Vec::new();
            let mut byte = [0];
            while !head.ends_with(b"\r\n\r\n") && client.read(&mut byte).unwrap_or(0) == 1 {
                head.push(byte[0]);
            }
            seen.lock().unwrap().push(String::from_utf8(head).unwrap());
            if client.write_all(reply.as_bytes()).is_err() || !reply.contains(" 200 ") {
                continue;
            }
            let mut server = TcpStream::connect(("127.0.0.1", server)).unwrap();
            let (mut from, mut to) = (server.try_clone().unwrap(), client.try_clone().unwrap());
            std::thread::spawn(move || std::io::copy(&mut from, &mut to));
            std::thread::spawn(move || std::io::copy(&mut client, &mut server));
        }
    });
    Proxy { address, heads }
}

/// `known` is what this computer finds for the name.
fn send(
    host: &str,
    proxy: &str,
    known: Option<[u8; 4]>,
    private_network: bool,
    job: &JobContext,
) -> Result<Shared, Problem> {
    let source = format!(
        r#"
manifest = 1
id = "com.example.images"
name = "Example"
version = "1.0.0"
api = "1.0"
publisher = "Example"
[[destination]]
id = "upload"
accepts = ["image/png"]
visibility = "private"
[destination.request]
url = "http://{host}/up"
headers = {{ Authorization = "Bearer {{secret:api_key}}" }}
body = "binary"
[destination.response]
link = "{{response}}"
[[setting]]
id = "api_key"
type = "secret"
label = "API key"
"#
    );
    let proxy = proxy.to_string();
    let options = HttpOptions {
        lookup: Some(Arc::new(move |_, port| match known {
            Some(ip) => Ok(vec![(ip, port).into()]),
            None => Err(std::io::ErrorKind::NotFound.into()),
        })),
        proxy: Some(Arc::new(move |_, _| Some(proxy.clone()))),
        ..quick()
    };
    let approvals = [Approval {
        host: host.into(),
        plain_http: true,
        private_network,
    }];
    let store: Arc<dyn SecretStore> = Store::with("com.example.images", "api_key", KEY);
    let manifest = Manifest::parse(&source).unwrap();
    let result =
        HttpDestination::from_manifest(&manifest, Origin::BuiltIn, &approvals, &store, &options)[0]
            .send(&image("a.png"), &Values::new(), job);
    if let Err(problem) = &result {
        let text = format!("{problem:?}");
        assert!(!text.contains("name:") && !text.contains(KEY), "{text}");
    }
    result
}

const YES: &str = "HTTP/1.1 200 Connection established\r\nX: 1\r\n\r\n";

#[test]
fn an_upload_goes_through_the_proxy() {
    let server = Server::answering("200 OK", "", "https://img.test/1");
    let proxy = proxy(YES, server.port);
    let login = format!("http://name:pass@{}", proxy.address);
    let job = JobContext::default();
    // The computer itself does not know the name.
    let shared = send("images.test", &login, None, false, &job).unwrap();
    assert_eq!(shared.link.unwrap(), "https://img.test/1");
    let heads = proxy.heads.lock().unwrap().clone();
    assert_eq!(heads.len(), 1);
    assert!(
        heads[0].starts_with("CONNECT images.test:80 HTTP/1.1\r\n"),
        "{heads:?}"
    );
    assert!(heads[0].contains("Proxy-Authorization: Basic bmFtZTpwYXNz\r\n"));
    assert!(!heads[0].contains(KEY));
    let request = server.only_request();
    assert_eq!(request.header("authorization"), format!("Bearer {KEY}"));
    assert!(request
        .headers
        .iter()
        .all(|(n, _)| !n.to_lowercase().contains("proxy")));
}

/// The part of the check on private addresses that is still possible with a proxy.
#[test]
fn a_name_that_is_known_to_be_private_needs_approval() {
    let server = Server::answering("200 OK", "", "https://img.test/1");
    let proxy = proxy(YES, server.port);
    let job = JobContext::default();
    let send = |known, approved| send("images.test", &proxy.address, known, approved, &job);
    let problem = send(Some([192, 168, 1, 5]), false).unwrap_err();
    assert_eq!(problem.detail, format!("{PRIVATE_NETWORK}images.test"));
    assert!(proxy.heads.lock().unwrap().is_empty());
    send(Some([192, 168, 1, 5]), true).unwrap();
    send(Some([8, 8, 8, 8]), false).unwrap();
}

#[test]
fn this_computer_never_needs_a_proxy() {
    let server = Server::answering("200 OK", "", "https://img.test/1");
    let proxy = proxy(YES, 9);
    let job = JobContext::default();
    let known = Some([127, 0, 0, 1]);
    send(&server.host(), &proxy.address, known, true, &job).unwrap();
    let name = format!("localhost:{}", server.port);
    send(&name, &proxy.address, known, true, &job).unwrap();
    assert!(proxy.heads.lock().unwrap().is_empty());
}

/// A proxy that says no must not lead to a direct connection.
#[test]
fn a_refusal_is_explained_and_nothing_goes_around_the_proxy() {
    let server = Server::answering("200 OK", "", "https://img.test/1");
    let host = format!("images.test:{}", server.port);
    let known = Some([127, 0, 0, 1]);
    let job = JobContext::default();
    for (reply, expected) in [
        ("HTTP/1.1 407 Login\r\n\r\n", "asks for a password"),
        ("HTTP/1.1 403 No\r\n\r\n", "gave no connection"),
        ("SSH-2.0-Server 299 \r\n\r\n", "gave no connection"),
        ("", "gave no connection"),
    ] {
        let proxy = proxy(reply, server.port);
        let login = format!("http://name:secret@{}", proxy.address);
        let problem = send(&host, &login, known, true, &job).unwrap_err();
        assert!(problem.message.contains(expected), "{reply}: {problem}");
    }
    let problem = send(&host, "socks5://127.0.0.1:9", known, true, &job).unwrap_err();
    assert!(problem.message.contains("cannot use the kind"), "{problem}");
    let gone = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let problem = send(&host, &gone.to_string(), known, true, &job).unwrap_err();
    assert!(problem.message.contains("gave no connection"), "{problem}");
    assert_eq!(server.connections(), 0);
}

#[test]
fn a_silent_proxy_can_be_cancelled() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let job = JobContext::with_timeout(Duration::from_millis(400));
    let started = Instant::now();
    let problem = send("images.test", &address, None, true, &job).unwrap_err();
    assert_eq!(problem.message, "Sharing was cancelled");
    assert!(started.elapsed() < Duration::from_secs(3));
}
