//! Where the client keeps what must outlive it: the server, the token, the cookie. The host
//! supplies the store — an OS keyring in the app; [`Ephemeral`] when nothing should persist.

use std::cell::RefCell;
use std::collections::BTreeMap;

/// A string-valued store. Keys are the ones in [`KEYS`], namespaced by the host.
pub trait SecretStore {
    fn get(&self, key: &str) -> Option<String>;
    fn set(&self, key: &str, value: &str) -> Result<(), String>;
    fn delete(&self, key: &str);
}

/// The keys the client stores under.
pub struct Keys {
    /// The server's origin, `https://velis.itbg.ru`.
    pub base: &'static str,
    /// The client token (`Authorization: Bearer`).
    pub token: &'static str,
    /// The signed `session` cookie's value; the cookie-only endpoints read it.
    pub cookie: &'static str,
    /// When the token expires, as the server wrote it.
    pub expires: &'static str,
    /// The device name the token was issued for.
    pub device: &'static str,
}

pub const KEYS: Keys = Keys { base: "velis.base", token: "velis.token", cookie: "velis.cookie", expires: "velis.expires", device: "velis.device" };

/// A boxed store is a store, so a host can hand in its own (`Box<dyn SecretStore + Send>`).
impl<S: SecretStore + ?Sized> SecretStore for Box<S> {
    fn get(&self, key: &str) -> Option<String> {
        (**self).get(key)
    }

    fn set(&self, key: &str, value: &str) -> Result<(), String> {
        (**self).set(key, value)
    }

    fn delete(&self, key: &str) {
        (**self).delete(key)
    }
}

/// Keeps secrets for the life of the process and writes nothing anywhere.
#[derive(Default)]
pub struct Ephemeral {
    values: RefCell<BTreeMap<String, String>>,
}

impl Ephemeral {
    pub fn new() -> Ephemeral {
        Ephemeral::default()
    }
}

impl SecretStore for Ephemeral {
    fn get(&self, key: &str) -> Option<String> {
        self.values.borrow().get(key).cloned()
    }

    fn set(&self, key: &str, value: &str) -> Result<(), String> {
        self.values.borrow_mut().insert(key.to_owned(), value.to_owned());
        Ok(())
    }

    fn delete(&self, key: &str) {
        self.values.borrow_mut().remove(key);
    }
}