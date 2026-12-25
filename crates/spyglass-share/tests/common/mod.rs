//! A small web server on 127.0.0.1 and a secret store in memory. All content is fictional.
#![allow(dead_code)]
use spyglass_core::registry::{Export, Problem};
use spyglass_share::{http::HttpOptions, Approval, Secret, SecretStore};
use std::{
    collections::BTreeMap,
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    sync::{Arc, Mutex},
    time::Duration,
};

#[derive(Clone, Debug)]
pub struct Request {
    /// `POST /upload HTTP/1.1`
    pub line: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Request {
    pub fn header(&self, name: &str) -> &str {
        self.headers
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map_or("", |(_, v)| v)
    }
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

pub struct Server {
    pub port: u16,
    connections: Arc<Mutex<usize>>,
    requests: Arc<Mutex<Vec<Request>>>,
}

pub fn read_request(stream: &mut impl Read) -> Option<Request> {
    let mut head = Vec::new();
    let mut byte = [0];
    while !head.ends_with(b"\r\n\r\n") {
        if stream.read(&mut byte).ok()? == 0 {
            return None;
        }
        head.push(byte[0]);
    }
    let head = String::from_utf8_lossy(&head).into_owned();
    let mut lines = head.trim_end().split("\r\n");
    let line = lines.next()?.to_string();
    let headers: Vec<(String, String)> = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(n, v)| (n.to_string(), v.trim().to_string()))
        .collect();
    let length = headers
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case("content-length"));
    let length = length.and_then(|(_, v)| v.parse().ok()).unwrap_or(0);
    let mut body = vec![0; length];
    stream.read_exact(&mut body).ok()?;
    Some(Request {
        line,
        headers,
        body,
    })
}

impl Server {
    pub fn start(reply: impl Fn(&Request, &mut TcpStream) + Send + Sync + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = Self {
            port,
            connections: Default::default(),
            requests: Default::default(),
        };
        let (connections, requests) = (server.connections.clone(), server.requests.clone());
        let reply = Arc::new(reply);
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                *connections.lock().unwrap() += 1;
                let (requests, reply) = (requests.clone(), reply.clone());
                std::thread::spawn(move || {
                    let mut stream = stream;
                    if let Some(request) = read_request(&mut stream) {
                        requests.lock().unwrap().push(request.clone());
                        reply(&request, &mut stream);
                    }
                });
            }
        });
        server
    }

    /// Always gives the same answer.
    pub fn answering(status: &str, headers: &str, body: &str) -> Self {
        let answer = answer(status, headers, body);
        Self::start(move |_, stream| {
            let _ = stream.write_all(answer.as_bytes());
        })
    }

    pub fn host(&self) -> String {
        format!("127.0.0.1:{}", self.port)
    }
    pub fn connections(&self) -> usize {
        *self.connections.lock().unwrap()
    }
    pub fn requests(&self) -> Vec<Request> {
        self.requests.lock().unwrap().clone()
    }
    pub fn only_request(&self) -> Request {
        let requests = self.requests();
        assert_eq!(requests.len(), 1, "{requests:?}");
        requests[0].clone()
    }
}

pub fn answer(status: &str, headers: &str, body: &str) -> String {
    format!(
        "HTTP/1.1 {status}\r\n{headers}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

#[derive(Default)]
pub struct Store(pub Mutex<BTreeMap<(String, String), String>>);

impl Store {
    pub fn with(plugin: &str, field: &str, value: &str) -> Arc<Self> {
        let store = Self::default();
        store.set(plugin, field, &Secret::new(value)).unwrap();
        Arc::new(store)
    }
    pub fn len(&self) -> usize {
        self.0.lock().unwrap().len()
    }
}

impl SecretStore for Store {
    fn get(&self, plugin: &str, field: &str) -> Result<Option<Secret>, Problem> {
        let key = (plugin.to_string(), field.to_string());
        Ok(self.0.lock().unwrap().get(&key).cloned().map(Secret::new))
    }
    fn set(&self, plugin: &str, field: &str, value: &Secret) -> Result<(), Problem> {
        let key = (plugin.to_string(), field.to_string());
        self.0
            .lock()
            .unwrap()
            .insert(key, value.expose().to_string());
        Ok(())
    }
    fn delete(&self, plugin: &str, field: &str) -> Result<(), Problem> {
        self.0
            .lock()
            .unwrap()
            .remove(&(plugin.to_string(), field.to_string()));
        Ok(())
    }
}

pub fn image(name: &str) -> Export {
    let bytes: &[u8] = b"\x89PNG fictional image bytes";
    Export {
        file_name: name.into(),
        media_type: "image/png".into(),
        bytes: bytes.into(),
    }
}

pub fn quick() -> HttpOptions {
    HttpOptions {
        connect_timeout: Duration::from_secs(5),
        idle_timeout: Duration::from_secs(5),
        // The settings of this computer must not change a test.
        proxy: Some(Arc::new(|_, _| None)),
        ..HttpOptions::default()
    }
}

pub fn local(host: &str) -> Vec<Approval> {
    vec![Approval {
        host: host.into(),
        plain_http: false,
        private_network: true,
    }]
}
