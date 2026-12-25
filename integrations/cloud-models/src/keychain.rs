//! The operating system keychain: macOS Keychain and Windows Credential Manager. Nothing from a
//! keychain error is kept, because it can carry the stored bytes.

use crate::{ApiKey, KeyStore, StoreError};

/// The real key store. Elsewhere than macOS and Windows every call is `Unsupported`.
pub struct Keychain;

#[cfg(any(target_os = "macos", windows))]
mod os {
    use keyring::{Entry, Error};
    use zeroize::Zeroizing;

    use super::*;

    const SERVICE: &str = "dev.sentinel.desktop.cloud";

    fn entry(account: &str) -> Result<Entry, StoreError> {
        Entry::new(SERVICE, account).map_err(|_| StoreError::Failed)
    }

    impl KeyStore for Keychain {
        fn get(&self, account: &str) -> Result<Option<ApiKey>, StoreError> {
            match entry(account)?.get_password() {
                Ok(text) => ApiKey::new(Zeroizing::new(text))
                    .map(Some)
                    .ok_or(StoreError::Failed),
                Err(Error::NoEntry) => Ok(None),
                Err(_) => Err(StoreError::Failed),
            }
        }

        fn set(&self, account: &str, key: &ApiKey) -> Result<(), StoreError> {
            entry(account)?
                .set_password(key.expose())
                .map_err(|_| StoreError::Failed)
        }

        fn delete(&self, account: &str) -> Result<(), StoreError> {
            match entry(account)?.delete_credential() {
                Ok(()) | Err(Error::NoEntry) => Ok(()),
                Err(_) => Err(StoreError::Failed),
            }
        }
    }
}

// shortcut: no Linux keychain, add the Secret Service (D-Bus) when a Linux user needs cloud keys.
#[cfg(not(any(target_os = "macos", windows)))]
impl KeyStore for Keychain {
    fn get(&self, _: &str) -> Result<Option<ApiKey>, StoreError> {
        Err(StoreError::Unsupported)
    }

    fn set(&self, _: &str, _: &ApiKey) -> Result<(), StoreError> {
        Err(StoreError::Unsupported)
    }

    fn delete(&self, _: &str) -> Result<(), StoreError> {
        Err(StoreError::Unsupported)
    }
}
