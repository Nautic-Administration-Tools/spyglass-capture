//! Uses the real Credential Manager with names that only this test uses, and removes them again.
#![cfg(windows)]
use spyglass_platform::secret_store;

struct Cleanup(String);

impl Drop for Cleanup {
    fn drop(&mut self) {
        for field in ["token", "empty", "long"] {
            let _ = secret_store().delete(&self.0, field);
        }
    }
}

#[test]
#[ignore = "writes to and cleans up the user's Credential Manager"]
fn secrets_are_stored_replaced_and_deleted() {
    let owner = format!("automated-test/{}", std::process::id());
    let store = secret_store();
    assert_eq!(store.get(&owner, "token").unwrap(), None);
    let _cleanup = Cleanup(owner.clone());

    for secret in ["fictional \u{20ac} secret", "replaced"] {
        store.set(&owner, "token", secret).unwrap();
        assert_eq!(store.get(&owner, "token").unwrap().as_deref(), Some(secret));
    }
    let longest = "x".repeat(2560);
    store.set(&owner, "long", &longest).unwrap();
    assert_eq!(store.get(&owner, "long").unwrap(), Some(longest));
    store.set(&owner, "empty", "").unwrap();
    assert_eq!(store.get(&owner, "empty").unwrap().as_deref(), Some(""));

    for field in ["token", "long", "empty"] {
        store.delete(&owner, field).unwrap();
        store.delete(&owner, field).unwrap(); // nothing left to delete is fine
        assert_eq!(store.get(&owner, field).unwrap(), None);
    }
}
