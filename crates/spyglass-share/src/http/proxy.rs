//! Finds out whether a request must go through a proxy server, as the environment or the system
//! says. A plugin has no influence on this.
use super::system_proxy;
use crate::secret::Secret;
use percent_encoding::percent_decode_str;
use url::Url;

/// The answer for one address: a proxy such as `proxy.example:8080`, or `None` for no proxy.
pub(super) type Answer = Result<Option<Proxy>, &'static str>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Proxy {
    pub host: String,
    pub port: u16,
    /// `name:password`, only for the proxy itself.
    pub login: Option<Secret>,
}

impl Proxy {
    pub fn parse(text: &str) -> Result<Self, &'static str> {
        let text = text.trim();
        let address = match text.contains("://") {
            true => text.to_string(),
            false => format!("http://{text}"),
        };
        let url = Url::parse(&address).map_err(|_| "the address of the proxy is not correct")?;
        if url.scheme() != "http" {
            return Err("this kind of proxy is not supported");
        }
        let host = url.host_str().ok_or("the proxy has no name")?;
        let plain = |text: &str| percent_decode_str(text).decode_utf8_lossy().into_owned();
        let login = (!url.username().is_empty()).then(|| {
            let password = plain(url.password().unwrap_or_default());
            Secret::new(format!("{}:{password}", plain(url.username())))
        });
        Ok(Self {
            host: host.into(),
            port: url.port_or_known_default().unwrap_or(80),
            login,
        })
    }
}

/// The settings of the environment come first, because somebody chose them for this program.
pub(super) fn find(https: bool, host: &str) -> Answer {
    let read = |name: &str| std::env::var(name).ok().filter(|v| !v.trim().is_empty());
    match from_environment(read, https, host) {
        Some(answer) => answer,
        None => system_proxy::find(https, host),
    }
}

/// `None` when the environment says nothing about proxies.
fn from_environment(
    read: impl Fn(&str) -> Option<String>,
    https: bool,
    host: &str,
) -> Option<Answer> {
    let either = |name: &str| read(name).or_else(|| read(&name.to_ascii_lowercase()));
    let first = if https { "HTTPS_PROXY" } else { "HTTP_PROXY" };
    let proxy = either(first).or_else(|| either("ALL_PROXY"))?;
    let excepted = either("NO_PROXY").is_some_and(|list| {
        // Here a plain name also stands for every name below it.
        entries(&list).any(|e| matches(e, host) || matches(&format!("*.{e}"), host))
    });
    Some(match excepted {
        true => Ok(None),
        false => Proxy::parse(&proxy).map(Some),
    })
}

fn entries(list: &str) -> impl Iterator<Item = &str> {
    let split = |c: char| c == ',' || c == ';' || c.is_whitespace();
    list.split(split).filter(|e| !e.is_empty())
}

/// The first usable proxy in a list such as `http=a:80;https=b:81` or `a:80;b:81`.
pub(super) fn from_list(list: &str, https: bool) -> Answer {
    let wanted = if https { "https" } else { "http" };
    let mut other_kind = false;
    for entry in entries(list) {
        match entry.split_once('=') {
            Some((kind, address)) if kind.eq_ignore_ascii_case(wanted) => {
                return Proxy::parse(address).map(Some)
            }
            Some((kind, _)) => other_kind |= kind.eq_ignore_ascii_case("socks"),
            None => return Proxy::parse(entry).map(Some),
        }
    }
    match other_kind {
        // Going around it would ignore what the user set.
        true => Err("this kind of proxy is not supported"),
        false => Ok(None),
    }
}

/// The list of exceptions in Windows. `<local>` means names without a dot.
pub(super) fn is_excepted(list: &str, host: &str) -> bool {
    entries(list).any(|entry| match entry {
        "<local>" => !host.contains(['.', ':']),
        _ => matches(entry, host),
    })
}

/// `*` stands for any text. A scheme or port in the pattern is left out.
fn matches(pattern: &str, host: &str) -> bool {
    let pattern = pattern.rsplit_once("://").map_or(pattern, |(_, rest)| rest);
    let pattern = match pattern.rsplit_once(':') {
        Some((name, port)) if !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) => name,
        _ => pattern,
    };
    let pattern = pattern.to_ascii_lowercase();
    let host = host.trim_end_matches('.');
    let mut parts = pattern.split('*');
    let first = parts.next().unwrap_or_default();
    let Some(mut rest) = host.strip_prefix(first) else {
        return false;
    };
    let mut parts: Vec<&str> = parts.collect();
    let Some(last) = parts.pop() else {
        return rest.is_empty();
    };
    for part in parts {
        match rest.find(part) {
            Some(at) => rest = &rest[at + part.len()..],
            None => return false,
        }
    }
    rest.ends_with(last)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(answer: Answer) -> String {
        answer
            .unwrap()
            .map_or("none".into(), |p| format!("{}:{}", p.host, p.port))
    }

    #[test]
    fn reads_the_environment() {
        let read = |name: &str| {
            let value = match name {
                "HTTPS_PROXY" => "http://user:p%40ss@secure.test:8080",
                "http_proxy" => "plain.test",
                "NO_PROXY" => "example.org, .inner.test 10.1.2.3",
                _ => return None,
            };
            Some(value.to_string())
        };
        let find = |https, host| from_environment(read, https, host).unwrap();
        assert_eq!(named(find(true, "a.test")), "secure.test:8080");
        assert_eq!(named(find(false, "a.test")), "plain.test:80");
        for host in ["example.org", "a.example.org", "10.1.2.3"] {
            assert_eq!(named(find(true, host)), "none", "{host}");
        }
        for host in ["badexample.org", "example.org.evil.test"] {
            assert_eq!(named(find(true, host)), "secure.test:8080", "{host}");
        }
        let login = find(true, "a.test").unwrap().unwrap().login.unwrap();
        assert_eq!(login.expose(), "user:p@ss");
        assert!(!format!("{:?}", find(true, "a.test")).contains("p@ss"));
        assert!(from_environment(|_| None, true, "a.test").is_none());
        for kind in ["socks5://a.test", "https://a.test"] {
            let only = |name: &str| (name == "ALL_PROXY").then(|| kind.to_string());
            assert!(from_environment(only, true, "b.test").unwrap().is_err());
        }
    }

    #[test]
    fn reads_the_lists_of_windows() {
        assert_eq!(named(from_list("a.test:81;b.test", true)), "a.test:81");
        let each = "http=a.test:1;https=b.test:2";
        assert_eq!(named(from_list(each, true)), "b.test:2");
        assert_eq!(named(from_list(each, false)), "a.test:1");
        assert_eq!(named(from_list("ftp=a.test:1", true)), "none");
        assert!(from_list("socks=a.test:1", true).is_err());
        let except = "<local>;*.corp.test;10.*;https://one.test:443";
        for host in ["nas", "a.corp.test", "10.1.1.1", "one.test"] {
            assert!(is_excepted(except, host), "{host}");
        }
        for host in ["corp.test.evil.test", "a.b", "110.1.1.1", "xone.test"] {
            assert!(!is_excepted(except, host), "{host}");
        }
        assert!(is_excepted("*", "anything.test"));
    }
}
