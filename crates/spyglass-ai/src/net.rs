//! The internet, only for downloads that the user agreed to and for the online service they chose.
use std::time::Duration;
use ureq::{
    config::Config,
    tls::{RootCerts, TlsConfig, TlsProvider},
    Agent, Proxy,
};

/// Uses the encryption and the certificates of the system, and its proxy. `redirects` is how often
/// the server may send it on to another address: never when a key goes along.
pub fn agent(url: &str, redirects: u32) -> Agent {
    let host = url.split('/').nth(2).unwrap_or_default();
    let proxy = spyglass_share::http::proxy_for(host).and_then(|p| Proxy::new(&p).ok());
    let tls = TlsConfig::builder()
        .provider(TlsProvider::NativeTls)
        .root_certs(RootCerts::PlatformVerifier)
        .build();
    Config::builder()
        .https_only(true)
        .tls_config(tls)
        .proxy(proxy)
        .user_agent("Spyglass-Capture")
        .max_redirects(redirects)
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_send_body(Some(Duration::from_secs(300)))
        .timeout_recv_response(Some(Duration::from_secs(300)))
        // A line that says nothing any more. A long download goes on where it was.
        .timeout_recv_body(Some(Duration::from_secs(120)))
        .build()
        .into()
}
