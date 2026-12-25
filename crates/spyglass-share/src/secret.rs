//! Secrets come from the operating system's store through a trait. They never reach a file or a log.
use spyglass_core::registry::Problem;
use std::fmt;

/// A key or password. It cannot be printed or serialised by accident.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }
    /// The real value. Use it only to fill a request or the operating system's store.
    pub fn expose(&self) -> &str {
        &self.0
    }
}
impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(hidden)")
    }
}

/// One entry per plugin and field. The app implements it with the platform crate.
/// Errors from an implementation must not contain the value.
pub trait SecretStore: Send + Sync {
    fn get(&self, plugin: &str, field: &str) -> Result<Option<Secret>, Problem>;
    fn set(&self, plugin: &str, field: &str, value: &Secret) -> Result<(), Problem>;
    /// Succeeds when there was nothing to delete.
    fn delete(&self, plugin: &str, field: &str) -> Result<(), Problem>;
}
