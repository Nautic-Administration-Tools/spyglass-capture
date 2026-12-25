//! HTTPS through our own connection, with a certificate made for the test.
use super::{HttpDestination, HttpOptions};
use crate::{address::Approval, manifest::Manifest, Secret, SecretStore};
use spyglass_core::{
    job::JobContext,
    registry::{Destination, Export, Origin, Problem, Shared, Values},
};
use std::{
    io::{Read, Write},
    net::TcpListener,
    sync::{Arc, Mutex},
    time::Duration,
};

struct NoSecrets;
impl SecretStore for NoSecrets {
    fn get(&self, _: &str, _: &str) -> Result<Option<Secret>, Problem> {
        Ok(None)
    }
    fn set(&self, _: &str, _: &str, _: &Secret) -> Result<(), Problem> {
        Ok(())
    }
    fn delete(&self, _: &str, _: &str) -> Result<(), Problem> {
        Ok(())
    }
}

/// Servers that got to see a request.
static RECEIVED: Mutex<Vec<u16>> = Mutex::new(Vec::new());

/// Answers every request with `reply`; `PORT` in it becomes the real port.
fn start(reply: &'static str) -> (u16, Vec<u8>) {
    start_as(reply, "images.test", 2100)
}

const OK: &str = "HTTP/1.1 200 OK\r\nContent-Length: 14\r\n\r\nhttps://a.test";

/// The certificate is for `name` and ends with `year`.
fn start_as(reply: &'static str, name: &str, year: i32) -> (u16, Vec<u8>) {
    let signing_key = rcgen::KeyPair::generate().unwrap();
    let mut wanted = rcgen::CertificateParams::new(vec![name.to_string()]).unwrap();
    wanted.not_before = rcgen::date_time_ymd(2000, 1, 1);
    wanted.not_after = rcgen::date_time_ymd(year, 1, 1);
    let certificate = wanted.self_signed(&signing_key).unwrap().der().clone();
    let root = certificate.to_vec();
    let key = rustls::pki_types::PrivateKeyDer::Pkcs8(signing_key.serialize_der().into());
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let config = rustls::ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![certificate], key)
        .unwrap();
    let config = Arc::new(config);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let connection = rustls::ServerConnection::new(config.clone()).unwrap();
            let mut stream = rustls::StreamOwned::new(connection, stream);
            let mut request = Vec::new();
            let mut buffer = [0; 4096];
            while !request.ends_with(b"end of image") {
                match stream.read(&mut buffer) {
                    Ok(count) if count > 0 => request.extend_from_slice(&buffer[..count]),
                    _ => break,
                }
            }
            if !request.is_empty() {
                RECEIVED.lock().unwrap().push(port);
            }
            println!(
                "{:?} {:?}",
                stream.conn.protocol_version(),
                stream.conn.negotiated_key_exchange_group()
            );
            let _ = stream.write_all(reply.replace("PORT", &port.to_string()).as_bytes());
            stream.conn.send_close_notify();
            let _ = stream.flush();
        }
    });
    (port, root)
}

fn send(port: u16, roots: Option<Vec<Vec<u8>>>) -> Result<Shared, Problem> {
    send_through(Arc::new(|_, _| None), port, roots)
}

fn send_through(
    proxy: super::ProxyLookup,
    port: u16,
    roots: Option<Vec<Vec<u8>>>,
) -> Result<Shared, Problem> {
    let host = format!("images.test:{port}");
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
url = "https://{host}/up"
body = "binary"
[destination.response]
link = "{{response}}"
"#
    );
    let options = HttpOptions {
        connect_timeout: Duration::from_secs(5),
        idle_timeout: Duration::from_secs(5),
        lookup: Some(Arc::new(|_, port| Ok(vec![([127, 0, 0, 1], port).into()]))),
        proxy: Some(proxy),
        roots,
        ..HttpOptions::default()
    };
    let approvals = [Approval {
        host,
        plain_http: true,
        private_network: true,
    }];
    let store: Arc<dyn SecretStore> = Arc::new(NoSecrets);
    let manifest = Manifest::parse(&source).unwrap();
    let item = Export {
        file_name: "a.png".into(),
        media_type: "image/png".into(),
        bytes: b"end of image".as_slice().into(),
    };
    HttpDestination::from_manifest(&manifest, Origin::BuiltIn, &approvals, &store, &options)[0]
        .send(&item, &Values::new(), &JobContext::default())
}

#[test]
fn sends_over_https() {
    let (port, root) = start("HTTP/1.1 200 OK\r\nContent-Length: 14\r\n\r\nhttps://a.test");
    assert_eq!(
        send(port, Some(vec![root])).unwrap().link.unwrap(),
        "https://a.test/"
    );
}

#[test]
fn an_unknown_certificate_is_refused() {
    let (port, _) = start("HTTP/1.1 200 OK\r\nContent-Length: 14\r\n\r\nhttps://a.test");
    let (_, other) = start("");
    for roots in [Some(vec![other]), None] {
        let problem = send(port, roots).unwrap_err();
        assert!(
            problem.message.contains("no valid security certificate"),
            "{problem:?}"
        );
    }
}

#[test]
fn a_redirect_may_not_drop_encryption() {
    let (port, root) = start(
        "HTTP/1.1 307 Moved\r\nLocation: http://images.test:PORT/up\r\nContent-Length: 0\r\n\r\n",
    );
    let problem = send(port, Some(vec![root])).unwrap_err();
    assert!(
        problem.message.contains("without a secure connection"),
        "{problem:?}"
    );
}

#[test]
fn a_certificate_for_another_name_or_from_the_past_is_refused() {
    for (name, year) in [
        ("other.test", 2100),
        ("*.images.test", 2100),
        ("images.test", 2020),
    ] {
        let (port, root) = start_as(OK, name, year);
        let problem = send(port, Some(vec![root])).unwrap_err();
        assert!(
            problem.message.contains("no valid security certificate"),
            "{name} {year}: {problem:?}"
        );
        // Nothing was sent, not even a header with a key.
        assert!(!RECEIVED.lock().unwrap().contains(&port));
    }
}

/// A server without encryption, or one that hangs up, has no wrong certificate.
#[test]
fn a_broken_handshake_is_not_called_a_bad_certificate() {
    for reply in ["HTTP/1.1 400 Bad\r\n\r\n", ""] {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let _ = stream.read(&mut [0; 4096]);
                let _ = stream.write_all(reply.as_bytes());
            }
        });
        let problem = send(port, None).unwrap_err();
        assert!(!problem.message.contains("certificate"), "{problem:?}");
    }
}

/// The certificate is still the one of the server, so the proxy sees names and sizes only.
#[test]
fn a_proxy_cannot_read_or_replace_what_is_sent() {
    let (port, root) = start(OK);
    let seen: Arc<Mutex<Vec<u8>>> = Arc::default();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let copy = seen.clone();
    std::thread::spawn(move || {
        for mut client in listener.incoming().flatten() {
            let mut head = Vec::new();
            let mut byte = [0];
            while !head.ends_with(b"\r\n\r\n") && client.read(&mut byte).unwrap_or(0) == 1 {
                head.push(byte[0]);
            }
            copy.lock().unwrap().extend(&head);
            let mut server = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
            client.write_all(b"HTTP/1.1 200 OK\r\n\r\n").unwrap();
            let (mut from, mut to) = (server.try_clone().unwrap(), client.try_clone().unwrap());
            std::thread::spawn(move || std::io::copy(&mut from, &mut to));
            let mut buffer = [0; 4096];
            while let Ok(count @ 1..) = client.read(&mut buffer) {
                copy.lock().unwrap().extend(&buffer[..count]);
                let _ = server.write_all(&buffer[..count]);
            }
        }
    });
    let proxy: super::ProxyLookup = Arc::new(move |https, host| {
        assert!(https && host == "images.test");
        Some(address.clone())
    });
    let shared = send_through(proxy.clone(), port, Some(vec![root])).unwrap();
    assert_eq!(shared.link.unwrap(), "https://a.test/");
    let seen = String::from_utf8_lossy(&seen.lock().unwrap()).into_owned();
    assert!(
        seen.starts_with(&format!("CONNECT images.test:{port} HTTP/1.1\r\n")),
        "{seen}"
    );
    assert!(!seen.contains("end of image") && !seen.contains("POST"));
    let (_, other) = start("");
    let problem = send_through(proxy, port, Some(vec![other])).unwrap_err();
    assert!(
        problem.message.contains("no valid security certificate"),
        "{problem:?}"
    );
}
