//! Secrets in Windows Credential Manager, encrypted by Windows for this user on this computer.
use super::wide;
use crate::SecretStore;
use anyhow::{ensure, Context, Result};
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::ERROR_NOT_FOUND;
use windows::Win32::Security::Credentials::*;

const PREFIX: &str = "SpyglassCapture/";

/// Windows ignores the difference between capitals and small letters in owner and field names.
pub struct CredentialManager;

impl SecretStore for CredentialManager {
    fn set(&self, owner: &str, field: &str, secret: &str) -> Result<()> {
        let mut target = target(owner, field)?;
        let limit = CRED_MAX_CREDENTIAL_BLOB_SIZE as usize;
        ensure!(
            secret.len() <= limit,
            "This secret is too long: Windows stores at most {limit} bytes"
        );
        let credential = CREDENTIALW {
            Type: CRED_TYPE_GENERIC,
            TargetName: PWSTR(target.as_mut_ptr()),
            CredentialBlobSize: secret.len() as u32,
            CredentialBlob: secret.as_ptr().cast_mut(),
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            ..Default::default()
        };
        // SAFETY: every pointer outlives the call, and Windows only reads through them.
        unsafe { CredWriteW(&credential, 0) }.context("Windows could not store the secret")
    }

    fn get(&self, owner: &str, field: &str) -> Result<Option<String>> {
        let target = target(owner, field)?;
        let mut found = std::ptr::null_mut();
        // SAFETY: the name is zero-terminated and `found` receives a block that `Found` frees.
        let read =
            unsafe { CredReadW(PCWSTR(target.as_ptr()), CRED_TYPE_GENERIC, None, &mut found) };
        match read {
            Err(e) if e.code() == ERROR_NOT_FOUND.to_hresult() => return Ok(None),
            result => result.context("Windows could not read the secret")?,
        }
        let mut found = Found(found);
        let text = std::str::from_utf8(found.secret())
            .context("Another program changed this secret, so it cannot be read")?;
        Ok(Some(text.to_owned()))
    }

    /// Succeeds when there is nothing to delete.
    fn delete(&self, owner: &str, field: &str) -> Result<()> {
        let target = target(owner, field)?;
        // SAFETY: the name is zero-terminated.
        match unsafe { CredDeleteW(PCWSTR(target.as_ptr()), CRED_TYPE_GENERIC, None) } {
            Err(e) if e.code() == ERROR_NOT_FOUND.to_hresult() => Ok(()),
            result => result.context("Windows could not delete the secret"),
        }
    }
}

/// Escapes the separator, so that no two pairs share a name.
fn target(owner: &str, field: &str) -> Result<Vec<u16>> {
    let named = |name: &str| !name.is_empty() && !name.contains('\0');
    ensure!(
        named(owner) && named(field),
        "A secret needs an owner and a field name"
    );
    let escape = |name: &str| name.replace('%', "%25").replace('/', "%2F");
    Ok(wide(&format!(
        "{PREFIX}{}/{}",
        escape(owner),
        escape(field)
    )))
}

struct Found(*mut CREDENTIALW);

impl Found {
    fn secret(&mut self) -> &mut [u8] {
        // SAFETY: a successful read returned one valid credential. Its data pointer covers
        // `CredentialBlobSize` bytes, and may be null when that is zero.
        unsafe {
            let credential = &*self.0;
            if credential.CredentialBlobSize == 0 || credential.CredentialBlob.is_null() {
                return &mut [];
            }
            let size = credential.CredentialBlobSize as usize;
            std::slice::from_raw_parts_mut(credential.CredentialBlob, size)
        }
    }
}

impl Drop for Found {
    fn drop(&mut self) {
        self.secret().fill(0); // do not leave the secret behind in freed memory
                               // SAFETY: Windows allocated this block for us.
        unsafe { CredFree(self.0.cast()) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_carry_the_prefix_and_never_collide() {
        let name = |o, f| String::from_utf16(&target(o, f).unwrap()).unwrap();
        assert_eq!(name("s3", "key"), "SpyglassCapture/s3/key\0");
        assert_ne!(name("a/b", "c"), name("a", "b/c"));
        assert_ne!(name("a%2Fb", "c"), name("a/b", "c"));
        assert!(target("", "key").is_err());
        assert!(target("a\0b", "key").is_err());
    }

    #[test]
    fn a_secret_that_does_not_fit_is_refused_before_windows_sees_it() {
        let long = "x".repeat(CRED_MAX_CREDENTIAL_BLOB_SIZE as usize + 1);
        let error = CredentialManager
            .set("spyglass-test", "long", &long)
            .unwrap_err();
        assert!(error.to_string().contains("too long"));
    }
}
