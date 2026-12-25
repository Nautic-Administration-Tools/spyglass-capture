//! Asks Windows for the proxy settings of the user, including a script of the company.
//!
//! This is the only file in this crate that calls the operating system: see docs/architecture.md.
use super::proxy::Answer;

/// Can take seconds when Windows looks for a script in the network, so call it on its own thread.
#[cfg(windows)]
pub(super) fn find(https: bool, host: &str) -> Answer {
    use super::proxy::{from_list, is_excepted};
    let Some(settings) = windows::settings() else {
        return Ok(None);
    };
    if settings.detect || settings.script.is_some() {
        // Only the server name: a script has no business with the rest of the address.
        let scheme = if https { "https" } else { "http" };
        let url = format!("{scheme}://{host}/");
        if let Some(answer) = windows::ask_script(&url, settings.script.as_deref(), settings.detect)
        {
            return match answer {
                Some(list) => from_list(&list, https),
                None => Ok(None),
            };
        }
    }
    match settings.proxy {
        Some(list) if !settings.except.is_some_and(|e| is_excepted(&e, host)) => {
            from_list(&list, https)
        }
        _ => Ok(None),
    }
}

/// Other systems use the environment.
#[cfg(not(windows))]
pub(super) fn find(_: bool, _: &str) -> Answer {
    Ok(None)
}

#[cfg(windows)]
mod windows {
    use windows_sys::Win32::{Foundation::GlobalFree, Networking::WinHttp::*};

    pub struct Settings {
        pub detect: bool,
        pub script: Option<String>,
        pub proxy: Option<String>,
        pub except: Option<String>,
    }

    /// Copies a text that Windows allocated, and frees it.
    ///
    /// # Safety
    /// `text` is null, or a zero-terminated text from WinHTTP that nothing else uses or frees.
    unsafe fn take(text: *mut u16) -> Option<String> {
        if text.is_null() {
            return None;
        }
        // SAFETY: the caller promises a zero-terminated text that belongs to us.
        unsafe {
            let length = (0..).take_while(|i| *text.add(*i) != 0).count();
            let copy = String::from_utf16_lossy(std::slice::from_raw_parts(text, length));
            GlobalFree(text.cast());
            Some(copy).filter(|t| !t.trim().is_empty())
        }
    }

    pub fn settings() -> Option<Settings> {
        let mut found = WINHTTP_CURRENT_USER_IE_PROXY_CONFIG::default();
        // SAFETY: Windows fills the structure. Each text is then taken exactly once.
        unsafe {
            if WinHttpGetIEProxyConfigForCurrentUser(&mut found) == 0 {
                return None;
            }
            Some(Settings {
                detect: found.fAutoDetect != 0,
                script: take(found.lpszAutoConfigUrl),
                proxy: take(found.lpszProxy),
                except: take(found.lpszProxyBypass),
            })
        }
    }

    /// `None` when there is no script or it does not work. `Some(None)` means: use no proxy.
    pub fn ask_script(url: &str, script: Option<&str>, detect: bool) -> Option<Option<String>> {
        let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
        let (url, script) = (wide(url), script.map(wide));
        let mut options = WINHTTP_AUTOPROXY_OPTIONS {
            // The user name and password of Windows are never sent to get a script.
            fAutoLogonIfChallenged: 0,
            ..Default::default()
        };
        if detect {
            options.dwFlags |= WINHTTP_AUTOPROXY_AUTO_DETECT;
            options.dwAutoDetectFlags =
                WINHTTP_AUTO_DETECT_TYPE_DHCP | WINHTTP_AUTO_DETECT_TYPE_DNS_A;
        }
        if let Some(script) = &script {
            options.dwFlags |= WINHTTP_AUTOPROXY_CONFIG_URL;
            options.lpszAutoConfigUrl = script.as_ptr();
        }
        let mut found = WINHTTP_PROXY_INFO::default();
        // SAFETY: every text is zero-terminated and outlives the calls. The session is closed
        // once, and each text of the answer is taken exactly once.
        unsafe {
            let none = std::ptr::null();
            let session = WinHttpOpen(none, WINHTTP_ACCESS_TYPE_NO_PROXY, none, none, 0);
            if session.is_null() {
                return None;
            }
            let done = WinHttpGetProxyForUrl(session, url.as_ptr(), &mut options, &mut found);
            WinHttpCloseHandle(session);
            if done == 0 {
                return None;
            }
            take(found.lpszProxyBypass);
            let proxy = take(found.lpszProxy);
            Some(proxy.filter(|_| found.dwAccessType == WINHTTP_ACCESS_TYPE_NAMED_PROXY))
        }
    }

    #[test]
    fn the_settings_can_be_read() {
        // Reads only. What they hold depends on the computer.
        assert!(settings().is_some());
    }
}
