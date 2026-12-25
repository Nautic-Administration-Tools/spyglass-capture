//! The connection below the HTTP client. It checks the address that is really used,
//! can be cancelled at any moment, and measures progress.
use super::{
    proxy::{self, Proxy},
    HttpOptions,
};
use crate::address::is_public;
use base64::{prelude::BASE64_STANDARD, Engine};
use spyglass_core::job::JobContext;
use std::{
    fmt, io,
    io::{Read, Write},
    net::{IpAddr, SocketAddr, TcpStream, ToSocketAddrs},
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc, Arc, Mutex, OnceLock,
    },
    time::{Duration, Instant},
};
use ureq::{
    config::Config,
    http::Uri,
    tls::{Certificate, RootCerts, TlsConfig, TlsProvider},
    unversioned::{
        resolver::{ResolvedSocketAddrs, Resolver},
        transport::{
            Buffers, ConnectionDetails, Connector, LazyBuffers, NativeTlsConnector, NextTimeout,
            Transport,
        },
    },
    Agent, Error,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Fault {
    Cancelled,
    Private,
    Lookup,
    ConnectTime,
    Connect,
    Idle,
    Proxy,
    ProxyLogin,
    ProxyKind,
}

/// Shared by the parts of one request. It keeps the first reason for a failure.
pub(super) struct Flight {
    job: JobContext,
    fault: Mutex<Option<Fault>>,
    sent: AtomicU64,
    total: u64,
    private_network: bool,
    connect_timeout: Duration,
    idle_timeout: Duration,
    reply_timeout: Duration,
    /// Set when the server has everything and only its reply is missing.
    reply_by: OnceLock<Instant>,
    /// Decided once for each request, before the lookup of the server.
    proxy: OnceLock<Option<Proxy>>,
}

impl Flight {
    pub fn new(job: &JobContext, total: u64, private_network: bool, options: &HttpOptions) -> Self {
        Self {
            job: job.clone(),
            fault: Mutex::new(None),
            sent: AtomicU64::new(0),
            total,
            private_network,
            connect_timeout: options.connect_timeout,
            idle_timeout: options.idle_timeout,
            reply_timeout: options.reply_timeout,
            reply_by: OnceLock::new(),
            proxy: OnceLock::new(),
        }
    }
    pub fn fault(&self) -> Option<Fault> {
        *self.fault.lock().unwrap_or_else(|e| e.into_inner())
    }
    /// Headers and encryption add bytes, so this can be true slightly before the real end.
    pub fn has_sent_all(&self) -> bool {
        self.total > 0 && self.sent.load(Ordering::Relaxed) >= self.total
    }
    fn fail(&self, fault: Fault) -> Error {
        self.fault
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get_or_insert(fault);
        Error::Io(io::Error::other("stopped"))
    }
    /// Any failure before the line is open is about the proxy and not about the server.
    fn blame_proxy(&self, error: Error) -> Error {
        let mut fault = self.fault.lock().unwrap_or_else(|e| e.into_inner());
        if *fault != Some(Fault::Cancelled) {
            *fault = Some(Fault::Proxy);
        }
        error
    }
    fn wrote(&self, count: usize) {
        let sent = self.sent.fetch_add(count as u64, Ordering::Relaxed) + count as u64;
        if let Some(percent) = sent.saturating_mul(99).checked_div(self.total) {
            self.job.progress(percent.min(99) as u8);
        }
    }

    /// Runs a call that cannot be interrupted on its own thread, so that waiting for it can be.
    fn wait_for<T: Send + 'static>(
        &self,
        deadline: Instant,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> Result<T, Error> {
        self.try_wait(deadline, work).map_err(|f| self.fail(f))
    }

    fn try_wait<T: Send + 'static>(
        &self,
        deadline: Instant,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> Result<T, Fault> {
        let (send, receive) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = send.send(work());
        });
        loop {
            if self.job.cancelled() {
                return Err(Fault::Cancelled);
            }
            match receive.recv_timeout(Duration::from_millis(20)) {
                Ok(value) => return Ok(value),
                Err(mpsc::RecvTimeoutError::Disconnected) => return Err(Fault::Connect),
                Err(mpsc::RecvTimeoutError::Timeout) if Instant::now() >= deadline => {
                    return Err(Fault::ConnectTime)
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
        }
    }

    /// Repeats a non-blocking call until it does something, the user cancels, or time is up.
    fn poll(&self, mut call: impl FnMut() -> io::Result<usize>) -> Result<usize, Error> {
        let deadline = Instant::now() + self.idle_timeout;
        let mut pause = Duration::from_micros(200);
        loop {
            if self.job.cancelled() {
                return Err(self.fail(Fault::Cancelled));
            }
            // Also while data arrives, because a server can send one byte at a time for ever.
            if self.sent.load(Ordering::Relaxed) >= self.total {
                let end = self
                    .reply_by
                    .get_or_init(|| Instant::now() + self.reply_timeout);
                if Instant::now() >= *end {
                    return Err(self.fail(Fault::Idle));
                }
            }
            match call() {
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                other => return Ok(other?),
            }
            if Instant::now() >= deadline {
                return Err(self.fail(Fault::Idle));
            }
            std::thread::sleep(pause);
            pause = (pause * 2).min(Duration::from_millis(20));
        }
    }
}

/// A new client for each request: no reused connection and no automatic redirect. The client
/// does not know about a proxy, because `Tcp` handles it.
pub(super) fn agent(flight: &Arc<Flight>, options: &HttpOptions) -> Agent {
    #[cfg(test)]
    let roots = options.roots.as_ref().map(|roots| {
        let roots: Vec<_> = roots
            .iter()
            .map(|r| Certificate::from_der(r).to_owned())
            .collect();
        RootCerts::new_with_certs(&roots)
    });
    #[cfg(not(test))]
    let roots: Option<RootCerts> = None::<Certificate>.map(|c| RootCerts::new_with_certs(&[c]));
    let tls = TlsConfig::builder()
        .provider(TlsProvider::NativeTls)
        .root_certs(roots.unwrap_or(RootCerts::PlatformVerifier))
        .build();
    let config = Config::builder()
        .http_status_as_error(false)
        .max_redirects(0)
        .max_redirects_will_error(false)
        .proxy(None)
        .max_idle_connections(0)
        .user_agent("SpyglassCapture")
        .tls_config(tls)
        .build();
    let finder = Finder {
        flight: flight.clone(),
        lookup: options.lookup.clone(),
        proxy: options.proxy.clone(),
    };
    let connector = Tcp {
        flight: flight.clone(),
    }
    .chain(NativeTlsConnector::default());
    Agent::with_parts(config, connector, finder)
}

struct Finder {
    flight: Arc<Flight>,
    lookup: Option<super::Lookup>,
    proxy: Option<super::ProxyLookup>,
}

/// A name or number that means this computer. A proxy would look for it in the wrong place.
fn is_this_computer(host: &str) -> bool {
    let name = host.trim_end_matches('.');
    let number = host.parse::<IpAddr>();
    name == "localhost"
        || name.ends_with(".localhost")
        || number.is_ok_and(|ip| ip.to_canonical().is_loopback())
}

impl Finder {
    /// The proxy for this server. Looking for a script in the network can fail or take long, and
    /// then there is none.
    fn choose_proxy(&self, https: bool, host: &str) -> Result<Option<Proxy>, Error> {
        if is_this_computer(host) {
            return Ok(None);
        }
        let host = host.to_string();
        let own = self.proxy.clone();
        let deadline = Instant::now() + self.flight.connect_timeout;
        let found = self.flight.try_wait(deadline, move || match own {
            Some(own) => own(https, &host).map(|p| Proxy::parse(&p)).transpose(),
            None => proxy::find(https, &host),
        });
        match found {
            Ok(Ok(proxy)) => Ok(proxy),
            Ok(Err(_)) => Err(self.flight.fail(Fault::ProxyKind)),
            Err(Fault::ConnectTime) => Ok(None),
            Err(fault) => Err(self.flight.fail(fault)),
        }
    }
}

impl fmt::Debug for Finder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Finder")
    }
}

impl Resolver for Finder {
    fn resolve(&self, uri: &Uri, _: &Config, _: NextTimeout) -> Result<ResolvedSocketAddrs, Error> {
        let host = uri.host().unwrap_or_default();
        let host = host
            .trim_start_matches('[')
            .trim_end_matches(']')
            .to_string();
        let default = if uri.scheme_str() == Some("http") {
            80
        } else {
            443
        };
        let port = uri.port_u16().unwrap_or(default);
        let proxy = self.choose_proxy(default == 443, &host)?;
        let proxied = proxy.is_some();
        let _ = self.flight.proxy.set(proxy);
        let lookup = self.lookup.clone();
        let limit = self.flight.connect_timeout;
        // Behind a proxy, this computer often cannot find names outside, and need not.
        let limit = if proxied {
            limit.min(PROXIED_LOOKUP)
        } else {
            limit
        };
        let found = self
            .flight
            .try_wait(Instant::now() + limit, move || match lookup {
                Some(lookup) => lookup(&host, port),
                None => (host.as_str(), port).to_socket_addrs().map(|a| a.collect()),
            });
        let found = match found {
            Ok(found) => found.unwrap_or_default(),
            Err(Fault::ConnectTime) if proxied => Vec::new(),
            Err(fault) => return Err(self.flight.fail(fault)),
        };
        let mut out = self.empty();
        for address in found.into_iter().take(16) {
            out.push(address);
        }
        if out.is_empty() && !proxied {
            return Err(self.flight.fail(Fault::Lookup));
        }
        Ok(out)
    }
}

struct Tcp {
    flight: Arc<Flight>,
}

impl fmt::Debug for Tcp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Tcp")
    }
}

impl Connector for Tcp {
    type Out = Connection;

    fn connect(
        &self,
        details: &ConnectionDetails,
        _: Option<()>,
    ) -> Result<Option<Connection>, Error> {
        if let Some(proxy) = self.flight.proxy.get().cloned().flatten() {
            // The proxy looks the name up itself, so its address is unknown here. When this
            // computer knows the name as a private one, that still counts.
            let private = details.addrs.iter().any(|a| !is_public(a.ip()));
            if private && !self.flight.private_network {
                return Err(self.flight.fail(Fault::Private));
            }
            return self.tunnel(&proxy, details).map(Some);
        }
        // This list is what gets connected to. There is no second lookup that could differ.
        let plain = !details.needs_tls();
        let name = details.uri.host().unwrap_or_default().trim_end_matches('.');
        let local_name = name == "localhost" || name.ends_with(".localhost");
        let allowed: Vec<SocketAddr> = details
            .addrs
            .iter()
            .copied()
            .filter(|a| self.flight.private_network || is_public(a.ip()))
            // Plain HTTP needs no warning for localhost, so it must really be this computer.
            .filter(|a| !(plain && local_name) || a.ip().to_canonical().is_loopback())
            .collect();
        if allowed.is_empty() {
            return Err(self.flight.fail(Fault::Private));
        }
        self.open(allowed, details).map(Some)
    }
}

/// The largest answer of a proxy to a request for a connection.
const PROXY_REPLY: usize = 16 << 10;
const PROXIED_LOOKUP: Duration = Duration::from_secs(3);

impl Tcp {
    /// Asks the proxy for a direct line to the server, also without encryption. Nothing of the
    /// upload is part of this, and the login goes to nobody else.
    fn tunnel(&self, proxy: &Proxy, details: &ConnectionDetails) -> Result<Connection, Error> {
        let flight = &self.flight;
        let failed = |error| flight.blame_proxy(error);
        let place = (proxy.host.trim_matches(['[', ']']).to_string(), proxy.port);
        let deadline = Instant::now() + flight.connect_timeout;
        let found = flight.try_wait(deadline, move || {
            let found = (place.0.as_str(), place.1).to_socket_addrs();
            found.map_or_else(|_| Vec::new(), |a| a.take(16).collect())
        });
        let found = match found {
            Err(Fault::Cancelled) => return Err(flight.fail(Fault::Cancelled)),
            Ok(found) if !found.is_empty() => found,
            _ => return Err(flight.fail(Fault::Proxy)),
        };
        let mut line = self.open(found, details).map_err(failed)?;
        let host = details.uri.host().unwrap_or_default();
        let default = if details.needs_tls() { 443 } else { 80 };
        let target = format!("{host}:{}", details.uri.port_u16().unwrap_or(default));
        let mut request = format!("CONNECT {target} HTTP/1.1\r\nHost: {target}\r\n");
        if let Some(login) = &proxy.login {
            let login = BASE64_STANDARD.encode(login.expose());
            request += &format!("Proxy-Authorization: Basic {login}\r\n");
        }
        request += "\r\n";
        let mut rest = request.as_bytes();
        while !rest.is_empty() {
            match flight.poll(|| line.stream.write(rest)).map_err(failed)? {
                0 => return Err(flight.fail(Fault::Proxy)),
                count => rest = &rest[count..],
            }
        }
        // One byte at a time, because what follows belongs to the server.
        let mut reply = Vec::new();
        while !reply.ends_with(b"\r\n\r\n") {
            let mut byte = [0];
            let count = flight
                .poll(|| line.stream.read(&mut byte))
                .map_err(failed)?;
            if count == 0 || reply.len() >= PROXY_REPLY {
                return Err(flight.fail(Fault::Proxy));
            }
            reply.push(byte[0]);
        }
        let status = reply.split(|b| *b == b' ').nth(1).unwrap_or_default();
        match (reply.starts_with(b"HTTP/1."), status) {
            (true, [b'2', _, _]) => Ok(line),
            (true, b"407") => Err(flight.fail(Fault::ProxyLogin)),
            _ => Err(flight.fail(Fault::Proxy)),
        }
    }

    fn open(
        &self,
        allowed: Vec<SocketAddr>,
        details: &ConnectionDetails,
    ) -> Result<Connection, Error> {
        let limit = self.flight.connect_timeout;
        let deadline = Instant::now() + limit;
        let stream = self.flight.wait_for(deadline, move || {
            let share = (limit / allowed.len() as u32).max(Duration::from_millis(1));
            let mut last = io::Error::other("no address");
            for address in allowed {
                match TcpStream::connect_timeout(&address, share) {
                    Ok(stream) => return Ok(stream),
                    Err(e) => last = e,
                }
            }
            Err(last)
        })?;
        let stream = stream.map_err(|e| {
            let slow = e.kind() == io::ErrorKind::TimedOut;
            self.flight.fail(if slow {
                Fault::ConnectTime
            } else {
                Fault::Connect
            })
        })?;
        stream.set_nodelay(true)?;
        // Short blocking timeouts would be simpler, but Windows leaves a socket unusable after one.
        stream.set_nonblocking(true)?;
        let config = details.config;
        let buffers = LazyBuffers::new(config.input_buffer_size(), config.output_buffer_size());
        Ok(Connection {
            stream,
            buffers,
            flight: self.flight.clone(),
        })
    }
}

struct Connection {
    stream: TcpStream,
    buffers: LazyBuffers,
    flight: Arc<Flight>,
}

impl fmt::Debug for Connection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Connection")
    }
}

impl Transport for Connection {
    fn buffers(&mut self) -> &mut dyn Buffers {
        &mut self.buffers
    }

    fn transmit_output(&mut self, amount: usize, _: NextTimeout) -> Result<(), Error> {
        let mut rest = &self.buffers.output()[..amount];
        while !rest.is_empty() {
            let stream = &mut self.stream;
            let count = self.flight.poll(|| stream.write(rest))?;
            if count == 0 {
                return Err(io::Error::from(io::ErrorKind::WriteZero).into());
            }
            self.flight.wrote(count);
            rest = &rest[count..];
        }
        Ok(())
    }

    fn await_input(&mut self, _: NextTimeout) -> Result<bool, Error> {
        let stream = &mut self.stream;
        let space = self.buffers.input_append_buf();
        let count = self.flight.poll(|| stream.read(space))?;
        self.buffers.input_appended(count);
        Ok(count > 0)
    }

    fn is_open(&mut self) -> bool {
        // Every request has its own connection, so there is never one to reuse.
        false
    }
}
