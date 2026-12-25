//! Lets plugins keep their keys in the password store of the operating system.
use spyglass_core::registry::Problem;
use spyglass_platform as platform;
use spyglass_share::{Secret, SecretStore};

/// Joins the platform crate and the sharing crate, which do not know each other.
pub struct SystemSecrets(Box<dyn platform::SecretStore>);

impl SystemSecrets {
    pub fn new(store: Box<dyn platform::SecretStore>) -> Self {
        Self(store)
    }
}

/// The detail says which entry failed, never what it holds.
fn problem(message: &str, plugin: &str, field: &str, error: &anyhow::Error) -> Problem {
    Problem::new(message, format!("{plugin}/{field}: {error:#}"))
}

impl SecretStore for SystemSecrets {
    fn get(&self, plugin: &str, field: &str) -> Result<Option<Secret>, Problem> {
        let found = self.0.get(plugin, field);
        found
            .map(|value| value.map(Secret::new))
            .map_err(|e| problem("The stored key could not be read", plugin, field, &e))
    }
    fn set(&self, plugin: &str, field: &str, value: &Secret) -> Result<(), Problem> {
        self.0
            .set(plugin, field, value.expose())
            .map_err(|e| problem("The key could not be stored", plugin, field, &e))
    }
    fn delete(&self, plugin: &str, field: &str) -> Result<(), Problem> {
        self.0
            .delete(plugin, field)
            .map_err(|e| problem("The stored key could not be removed", plugin, field, &e))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::{bail, Result};
    use std::{collections::BTreeMap, sync::Mutex};

    #[derive(Default)]
    struct Memory {
        kept: Mutex<BTreeMap<(String, String), String>>,
        broken: bool,
    }

    impl platform::SecretStore for Memory {
        fn set(&self, owner: &str, field: &str, secret: &str) -> Result<()> {
            if self.broken {
                bail!("the store is locked");
            }
            let key = (owner.into(), field.into());
            self.kept.lock().unwrap().insert(key, secret.into());
            Ok(())
        }
        fn get(&self, owner: &str, field: &str) -> Result<Option<String>> {
            let key = (owner.into(), field.into());
            Ok(self.kept.lock().unwrap().get(&key).cloned())
        }
        fn delete(&self, owner: &str, field: &str) -> Result<()> {
            let key = (owner.into(), field.into());
            self.kept.lock().unwrap().remove(&key);
            Ok(())
        }
    }

    #[test]
    fn keys_go_to_the_system_store_and_errors_never_show_them() {
        let store = SystemSecrets::new(Box::new(Memory::default()));
        let key = Secret::new("fictional-key-4711");
        store.set("com.example.images", "api_key", &key).unwrap();
        let found = store.get("com.example.images", "api_key").unwrap();
        assert_eq!(found, Some(key.clone()));
        store.delete("com.example.images", "api_key").unwrap();
        assert_eq!(store.get("com.example.images", "api_key").unwrap(), None);

        let store = SystemSecrets::new(Box::new(Memory {
            broken: true,
            ..Memory::default()
        }));
        let error = store.set("com.example.images", "api_key", &key);
        let text = format!("{:?}", error.unwrap_err());
        assert!(text.contains("locked") && !text.contains("4711"), "{text}");
    }
}
