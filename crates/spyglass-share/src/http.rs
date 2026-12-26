//! Sends a capture as a manifest describes. No plugin code runs.
mod body;
mod proxy;
mod reading;
mod system_proxy;
#[cfg(test)]
mod tls_tests;
mod transport;
mod values;

use crate::{
    address::{Approval, Server},
    manifest::{DestinationSpec, Manifest, Method, RequestSpec},
    secret::SecretStore,
    template::{Encoding, RequestValues},
    text::{one_line, safe_file_name, short_host},
};
use body::Body;
use spyglass_core::{
    job::JobContext,
    registry::{Descriptor, Destination, Disclosure, Export, Origin, Problem, Shared, Values},
};
use std::{io::Read, net::SocketAddr, sync::Arc, time::Duration};
use transport::{Fault, Flight};
use url::Url;

/// The proxy for an encrypted connection to `host`, such as `http://name:password@proxy.example:8080`,
/// as the environment or the system says. For other parts of Spyglass that use the internet.
pub fn proxy_for(host: &str) -> Option<String> {
    let proxy = proxy::find(true, host).ok().flatten()?;
    let login = proxy.login.map_or(String::new(), |l| {
        let (name, password) = l.expose().split_once(':').unwrap_or((l.expose(), ""));
        let safe = |t: &str| {
            percent_encoding::utf8_percent_encode(t, percent_encoding::NON_ALPHANUMERIC).to_string()
        };
        format!("{}:{}@", safe(name), safe(password))
    });
    Some(format!("http://{login}{}:{}", proxy.host, proxy.port))
}

/// Finds the addresses of a server name and port.
pub type Lookup = Arc<dyn Fn(&str, u16) -> std::io::Result<Vec<SocketAddr>> + Send + Sync>;

/// For an encrypted connection or not, and a server name: a proxy such as `proxy.example:8080`.
pub type ProxyLookup = Arc<dyn Fn(bool, &str) -> Option<String> + Send + Sync>;

#[derive(Clone)]
pub struct HttpOptions {
    pub connect_timeout: Duration,
    /// Longest time without any progress. There is no total limit, because files differ in size.
    pub idle_timeout: Duration,
    /// For the whole reply after the capture was sent, and for reading the link from it.
    pub reply_timeout: Duration,
    pub reply_limit: usize,
    pub redirect_limit: usize,
    /// `None` uses the operating system.
    pub lookup: Option<Lookup>,
    /// `None` uses `HTTPS_PROXY`, `HTTP_PROXY`, `ALL_PROXY` and `NO_PROXY`, or else the settings of
    /// the system. A server on this computer never goes through a proxy.
    pub proxy: Option<ProxyLookup>,
    /// Only for tests: trust these certificates instead of the operating system's.
    #[cfg(test)]
    pub(crate) roots: Option<Vec<Vec<u8>>>,
}

impl Default for HttpOptions {
    fn default() -> Self {
        Self {
            connect_timeout: Duration::from_secs(15),
            idle_timeout: Duration::from_secs(60),
            reply_timeout: Duration::from_secs(180),
            reply_limit: 1 << 20,
            redirect_limit: 5,
            lookup: None,
            proxy: None,
            #[cfg(test)]
            roots: None,
        }
    }
}

/// The start of `Problem::detail` when a server turned out to be in a private network.
/// The host follows. The app can then ask the user to approve it.
pub const PRIVATE_NETWORK: &str = "private-network: ";

pub struct HttpDestination {
    plugin: String,
    descriptor: Descriptor,
    spec: DestinationSpec,
    approvals: Vec<Approval>,
    secrets: Arc<dyn SecretStore>,
    options: HttpOptions,
}

impl HttpDestination {
    /// One item for each `[[destination]]`. `approvals` is what the user agreed to.
    pub fn from_manifest(
        manifest: &Manifest,
        origin: Origin,
        approvals: &[Approval],
        secrets: &Arc<dyn SecretStore>,
        options: &HttpOptions,
    ) -> Vec<Self> {
        let single = manifest.destinations.len() == 1;
        let label = |spec: &DestinationSpec| match &spec.label {
            Some(label) => label.clone(),
            None if single => manifest.name.clone(),
            None => format!("{} ({})", manifest.name, spec.id),
        };
        manifest
            .destinations
            .iter()
            .map(|spec| Self {
                plugin: manifest.id.clone(),
                descriptor: Descriptor {
                    id: format!("{}/{}", manifest.id, spec.id),
                    label: label(spec),
                    settings: manifest.settings.clone(),
                    origin: origin.clone(),
                },
                spec: spec.clone(),
                approvals: approvals.to_vec(),
                secrets: secrets.clone(),
                options: options.clone(),
            })
            .collect()
    }

    pub fn plugin(&self) -> &str {
        &self.plugin
    }

    fn approval(&self) -> Result<&Approval, Problem> {
        let server = &self.spec.server;
        let host = &server.host;
        // One name can be approved with and without encryption. One entry must allow everything.
        let named = || self.approvals.iter().filter(|a| a.host == *host);
        if named().next().is_none() {
            return Err(Problem::new(
                format!("You have not approved {host} yet"),
                format!("no approval: {host}"),
            ));
        }
        let found = named()
            .filter(|a| a.plain_http || !server.needs_http_approval())
            .max_by_key(|a| a.private_network)
            .ok_or_else(|| {
                Problem::new(
                    format!(
                        "{host} does not use a secure connection, and you have not approved that"
                    ),
                    format!("plain http not approved: {host}"),
                )
            })?;
        if server.private && !found.private_network {
            return Err(private_network(host));
        }
        Ok(found)
    }
}

fn private_network(host: &str) -> Problem {
    Problem::new(
        format!("{host} is on this computer or in your local network. Approve it before sharing"),
        format!("{PRIVATE_NETWORK}{host}"),
    )
}

impl Destination for HttpDestination {
    fn descriptor(&self) -> &Descriptor {
        &self.descriptor
    }

    fn accepts(&self, media_type: &str) -> bool {
        self.spec.accepts(media_type)
    }

    fn disclosure(&self, _: &Values) -> Disclosure {
        Disclosure {
            target: self.spec.server.host.clone(),
            audience: self.spec.visibility.sentence().into(),
            leaves_computer: true,
        }
    }

    fn send(&self, item: &Export, values: &Values, job: &JobContext) -> Result<Shared, Problem> {
        let approval = self.approval()?;
        if !self.accepts(&item.media_type) {
            return Err(Problem::new(
                format!(
                    "{} does not accept this kind of file",
                    self.descriptor.label
                ),
                format!(
                    "{} refused {}",
                    self.descriptor.id,
                    one_line(&item.media_type, 60)
                ),
            ));
        }
        let file_name = safe_file_name(&item.file_name);
        let mut values = RequestValues {
            file_name: &file_name,
            media_type: &item.media_type,
            bytes: &item.bytes,
            settings: values::settings(&self.descriptor.settings, values)?,
            secrets: values::secrets(&self.plugin, &self.spec, &self.descriptor, &*self.secrets)?,
            used: Vec::new(),
        };
        let request = Prepared::new(&self.spec.request, &self.spec.server, &mut values, item)?;
        let answer = self.exchange(request, approval, job)?;
        self.result(answer, &values, job)
    }
}

const ARRIVED: &str = ". Your capture may have arrived there, so check before you try again";

/// A request with every value filled in, so a redirect repeats exactly the same one.
struct Prepared {
    method: Method,
    url: Url,
    headers: Vec<(String, String)>,
    body: Option<Body>,
}

impl Prepared {
    fn new(
        spec: &RequestSpec,
        server: &Server,
        values: &mut RequestValues,
        item: &Export,
    ) -> Result<Self, Problem> {
        let fail = |place: &str, reason: String| {
            Problem::new(
                format!("The upload could not be prepared: {place} {reason}"),
                format!("{place} {reason}"),
            )
        };
        let text = values
            .render(&spec.url, Encoding::Address)
            .map_err(|e| fail("the web address", e))?;
        let url = check_url(&text, server).map_err(|e| fail("the web address", e.into()))?;
        let mut headers = Vec::new();
        for (name, template) in &spec.headers {
            let value = values
                .render(template, Encoding::Header)
                .map_err(|e| fail(&format!("the header {name}"), e))?;
            headers.push((name.clone(), value));
        }
        let body = Body::new(&spec.body, values, item).map_err(|e| fail("the content", e))?;
        if !headers
            .iter()
            .any(|(name, _)| name.eq_ignore_ascii_case("content-type"))
        {
            headers.push(("Content-Type".into(), body.content_type.clone()));
        }
        Ok(Self {
            method: spec.method,
            url,
            headers,
            body: Some(body),
        })
    }
}

/// Checks again after filling in, in case a value still changed the meaning of the address.
fn check_url(text: &str, server: &Server) -> Result<Url, &'static str> {
    let path = text.split('?').next().unwrap_or("");
    let climbs = path.split('/').any(|segment| {
        let plain = segment.to_ascii_lowercase().replace("%2e", ".");
        plain == "." || plain == ".."
    });
    if climbs {
        return Err("would point to another folder on the server");
    }
    let url = Url::parse(text).map_err(|_| "is not correct")?;
    match Server::of(&url) {
        Ok(found) if found == *server => Ok(url),
        _ => Err("points to another server"),
    }
}

struct Answer {
    status: u16,
    headers: Vec<(String, String)>,
    body: String,
    url: Url,
}

impl HttpDestination {
    fn exchange(
        &self,
        mut request: Prepared,
        approval: &Approval,
        job: &JobContext,
    ) -> Result<Answer, Problem> {
        let host = &self.spec.server.host;
        for _ in 0..=self.options.redirect_limit {
            let answer = self.once(&request, approval, job)?;
            let moved = matches!(answer.status, 301 | 302 | 303 | 307 | 308);
            let location = answer.headers.iter().find(|(name, _)| name == "location");
            let (true, Some((_, location))) = (moved, location) else {
                return Ok(answer);
            };
            let stop = |target: &str| {
                Problem::new(
                    format!(
                        "{host} tried to send your capture on to {target}. Sharing was stopped"
                    ),
                    format!("redirect from {host} refused"),
                )
            };
            let next = request
                .url
                .join(location)
                .map_err(|_| stop("an unreadable address"))?;
            let server = Server::of(&next).map_err(|_| stop("an unreadable address"))?;
            if server.host != *host {
                return Err(stop(&short_host(&server.host)));
            }
            if !server.https && (self.spec.server.https || request.url.scheme() == "https") {
                return Err(stop("an address without a secure connection"));
            }
            // As browsers do: these ask to fetch the result, not to send the file again.
            let post = matches!(request.method, Method::Post);
            if answer.status == 303 || (post && matches!(answer.status, 301 | 302)) {
                request.body = None;
                request
                    .headers
                    .retain(|(name, _)| !name.eq_ignore_ascii_case("content-type"));
            }
            request.url = next;
            request.url.set_fragment(None);
        }
        Err(Problem::new(
            format!("{host} kept sending the upload to another address"),
            format!("too many redirects at {host}"),
        ))
    }

    /// One request on one new connection. Nothing here repeats a request.
    fn once(
        &self,
        request: &Prepared,
        approval: &Approval,
        job: &JobContext,
    ) -> Result<Answer, Problem> {
        let total = request.body.as_ref().map_or(0, Body::len);
        let flight = Arc::new(Flight::new(
            job,
            total,
            approval.private_network,
            &self.options,
        ));
        let agent = transport::agent(&flight, &self.options);
        let method = match (&request.body, request.method) {
            (None, _) => "GET",
            (_, Method::Post) => "POST",
            (_, Method::Put) => "PUT",
            (_, Method::Patch) => "PATCH",
        };
        let mut builder = ureq::http::Request::builder()
            .method(method)
            .uri(request.url.as_str());
        for (name, value) in &request.headers {
            builder = builder.header(name, value);
        }
        let sent = match &request.body {
            Some(body) => {
                let mut reader = body.reader();
                builder
                    .header("Content-Length", body.len())
                    .body(ureq::SendBody::from_reader(&mut reader))
                    .map_err(ureq::Error::from)
                    .and_then(|r| agent.run(r))
            }
            None => builder
                .body(())
                .map_err(ureq::Error::from)
                .and_then(|r| agent.run(r)),
        };
        let mut response = sent.map_err(|e| self.failed(&flight, request, e))?;
        let headers = response
            .headers()
            .iter()
            .map(|(n, v)| {
                (
                    n.to_string(),
                    String::from_utf8_lossy(v.as_bytes()).into_owned(),
                )
            })
            .collect();
        let status = response.status().as_u16();
        let mut bytes = Vec::new();
        let limit = self.options.reply_limit;
        response
            .body_mut()
            .as_reader()
            .take(limit as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| self.failed(&flight, request, ureq::Error::Io(e)))?;
        if bytes.len() > limit {
            let host = &self.spec.server.host;
            return Err(Problem::new(
                format!("The reply from {host} was too large. Your capture may have arrived there"),
                format!("reply from {host} is over {limit} bytes, status {status}"),
            ));
        }
        job.progress(100);
        let body = String::from_utf8_lossy(&bytes).into_owned();
        Ok(Answer {
            status,
            headers,
            body,
            url: request.url.clone(),
        })
    }

    /// The error text of the HTTP client can hold an address with a key, so it is not used.
    fn failed(&self, flight: &Flight, request: &Prepared, error: ureq::Error) -> Problem {
        let host = &self.spec.server.host;
        // Without a body this follows a redirect, so the upload itself was already received.
        let arrived = if flight.has_sent_all() || request.body.is_none() {
            ARRIVED
        } else {
            ""
        };
        let (message, reason) = match flight.fault() {
            Some(Fault::Cancelled) => (format!("Sharing was cancelled{arrived}"), "cancelled"),
            Some(Fault::Private) => return private_network(host),
            Some(Fault::Lookup) => (
                format!("{host} was not found. Check your internet connection"),
                "lookup failed",
            ),
            Some(Fault::ConnectTime) => (format!("{host} did not respond"), "connect timeout"),
            Some(Fault::Connect) => (format!("Could not connect to {host}"), "connect failed"),
            Some(Fault::Proxy) => (
                format!("The proxy server of your network gave no connection to {host}"),
                "proxy failed",
            ),
            Some(Fault::ProxyLogin) => (
                "The proxy server of your network asks for a password that Spyglass does not have"
                    .into(),
                "proxy asks for a login",
            ),
            Some(Fault::ProxyKind) => (
                "Spyglass cannot use the kind of proxy server that is set for your network".into(),
                "proxy not supported",
            ),
            Some(Fault::Idle) => (
                format!("{host} stopped responding{arrived}"),
                "idle timeout",
            ),
            None if is_certificate(&error) => (
                format!("{host} has no valid security certificate"),
                "certificate refused",
            ),
            None => (
                format!("The connection to {host} failed{arrived}"),
                "connection failed",
            ),
        };
        let kind = match &error {
            ureq::Error::Io(e) => format!("io {:?}", e.kind()),
            ureq::Error::Protocol(_) => "protocol".into(),
            ureq::Error::Http(_) | ureq::Error::BadUri(_) => "request".into(),
            ureq::Error::LargeResponseHeader(..) => "large header".into(),
            _ => "other".to_string(),
        };
        Problem::new(message, format!("{host}: {reason} ({kind})"))
    }

    fn result(
        &self,
        answer: Answer,
        values: &RequestValues,
        job: &JobContext,
    ) -> Result<Shared, Problem> {
        let host = &self.spec.server.host;
        let status = answer.status;
        let found = self.read(answer, values, job)?;
        let reason = found
            .error
            .map(|text| one_line(&values.hide_secrets(&text), 200))
            .filter(|text| !text.is_empty());
        if !(200..300).contains(&status) {
            let message = match (reason, status) {
                (Some(reason), _) => format!("{host} refused the upload: {reason}"),
                (None, 401 | 403) => format!("{host} refused access. Check your key or password"),
                (None, 413) => format!("{host} refused the upload because the file is too large"),
                (None, 429) => format!("{host} is receiving too many uploads. Try again later"),
                (None, 500..) => format!("{host} has a problem. Try again later"),
                _ => format!("{host} refused the upload"),
            };
            return Err(Problem::new(message, format!("{host}: status {status}")));
        }
        let detail = |text: &str| format!("{host}: status {status}, {text}");
        let Some(link) = found.link.as_deref().and_then(web_link) else {
            return Err(match reason {
                Some(reason) => Problem::new(
                    format!("{host} refused the upload: {reason}"),
                    detail("error in reply"),
                ),
                None => Problem::new(
                    format!("{host} did not return a link. Your capture may have arrived there"),
                    detail("no usable link in reply"),
                ),
            });
        };
        if values.reveals_secret(&link) {
            return Err(Problem::new(
                format!("The link from {host} contains your key or password, so it was not used"),
                detail("link contains a secret"),
            ));
        }
        let delete_link = found
            .delete_link
            .and_then(|text| web_link(&text))
            .filter(|text| !values.reveals_secret(text));
        Ok(Shared {
            link: Some(link),
            delete_link,
        })
    }
}

/// Whether the server showed a certificate that is not good enough. Everything else in the secure
/// layer is a connection problem. The text can hold names, so it does not go into a message.
fn is_certificate(error: &ureq::Error) -> bool {
    let ureq::Error::NativeTls(error) = error else {
        return false;
    };
    let text = error.to_string();
    // The library gives the error number of Windows only as part of its text.
    let number = text.rsplit_once("(os error ");
    match number.and_then(|(_, n)| n.trim_end_matches(')').parse::<i32>().ok()) {
        Some(number) => matches!(
            number as u32,
            0x800B_0100..=0x800B_01FF
                | 0x8009_0322 | 0x8009_0325 | 0x8009_0327 | 0x8009_0328 | 0x8009_0349
                | 0x8009_2010..=0x8009_2013
        ),
        None => text.contains("cert"),
    }
}

/// A link is opened and pasted elsewhere, so it must be an ordinary web address.
fn web_link(text: &str) -> Option<String> {
    let text = text.trim();
    if text.len() > 4096 || text.chars().any(crate::text::is_deceptive) {
        return None;
    }
    let url = Url::parse(text).ok()?;
    // A user name in front of the server can look like the server.
    let plain = url.username().is_empty() && url.password().is_none();
    (matches!(url.scheme(), "http" | "https") && url.has_host() && plain).then(|| url.into())
}
