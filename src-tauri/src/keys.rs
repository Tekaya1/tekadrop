//! Where the private key of this device is kept.

use std::path::Path;

use tekadrop_core::net::KeyStore;

/// Windows Credential Manager or the macOS keychain.
#[cfg(any(windows, target_os = "macos"))]
pub fn store(_data_dir: &Path) -> Box<dyn KeyStore> {
    system_store("TekaDrop")
}

#[cfg(any(windows, target_os = "macos"))]
fn system_store(name: &'static str) -> Box<dyn KeyStore> {
    use tekadrop_core::{Error, Result};

    struct System(&'static str);

    fn failed(error: keyring::Error) -> Error {
        // Not `{error:?}`: some variants carry the stored bytes.
        Error::System(format!("credential store: {error}"))
    }

    impl System {
        fn entry(&self) -> Result<keyring::Entry> {
            keyring::Entry::new(self.0, "device key").map_err(failed)
        }
    }

    impl KeyStore for System {
        fn load(&self) -> Result<Option<Vec<u8>>> {
            match self.entry()?.get_secret() {
                Ok(key) => Ok(Some(key)),
                Err(keyring::Error::NoEntry) => Ok(None),
                Err(error) => Err(failed(error)),
            }
        }
        fn save(&self, key: &[u8]) -> Result<()> {
            self.entry()?.set_secret(key).map_err(failed)
        }
    }
    Box::new(System(name))
}

/// Linux desktops do not all run a secret service, so the key is a file only
/// its owner can read, like an SSH key.
#[cfg(not(any(windows, target_os = "macos")))]
pub fn store(data_dir: &Path) -> Box<dyn KeyStore> {
    Box::new(tekadrop_core::net::FileKeyStore(
        data_dir.join("device.key"),
    ))
}

#[cfg(all(test, windows))]
mod tests {
    #[test]
    fn the_credential_store_keeps_a_key() {
        const NAME: &str = "TekaDrop test";
        let clean = || drop(keyring::Entry::new(NAME, "device key").map(|e| e.delete_credential()));
        clean();
        let store = super::system_store(NAME);
        assert_eq!(store.load().unwrap(), None);
        store.save(&[1, 0, 255, 7]).unwrap();
        assert_eq!(store.load().unwrap().as_deref(), Some(&[1, 0, 255, 7][..]));
        clean();
    }
}
