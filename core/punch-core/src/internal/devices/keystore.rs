//! Where the permanent key of this device is kept.

use crate::internal::private_fs;
use anyhow::Context;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::Arc;
use zeroize::Zeroizing;

/// `system` or `file`. Without it, the system's store is used, and on Linux a
/// file if there is no such store.
pub const KEY_STORE_VARIABLE: &str = "PUNCH_KEY_STORE";

const KEY_FILE: &str = "devices.key";
const MAX_SECRET: u64 = 4096;

/// How well the key is protected. Shown to people as it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeyProtection {
    /// Credential Manager, Keychain or Secret Service.
    System,
    /// A file that only this user can read.
    File,
    /// The app keeps it, for example with Android Keystore.
    App,
}

/// One secret, kept by the system or by the app. Calls may block.
pub trait SecretStore: Send + Sync {
    /// `None` if nothing was ever saved.
    fn load(&self) -> anyhow::Result<Option<Zeroizing<Vec<u8>>>>;
    fn save(&self, secret: &[u8]) -> anyhow::Result<()>;
    fn delete(&self) -> anyhow::Result<()>;
}

/// The store for a new key. `entry` tells several Punch folders apart.
pub(super) fn choose(
    folder: &Path,
    entry: &str,
) -> anyhow::Result<(KeyProtection, Arc<dyn SecretStore>)> {
    match std::env::var(KEY_STORE_VARIABLE).as_deref() {
        Ok("file") => open(KeyProtection::File, folder, entry),
        Ok("system") => open(KeyProtection::System, folder, entry),
        Ok("") | Err(_) => match open(KeyProtection::System, folder, entry) {
            // Servers have no such store, and no better place either.
            Err(error) if cfg!(target_os = "linux") => {
                tracing::debug!("no key store: {error:#}");
                open(KeyProtection::File, folder, entry)
            }
            opened => opened,
        },
        Ok(_) => anyhow::bail!("{KEY_STORE_VARIABLE} must be 'system' or 'file'"),
    }
}

/// The store that holds an existing key. There is no second choice: using
/// another place without a word would hide that something is wrong.
pub(super) fn open(
    protection: KeyProtection,
    folder: &Path,
    entry: &str,
) -> anyhow::Result<(KeyProtection, Arc<dyn SecretStore>)> {
    let store: Arc<dyn SecretStore> = match protection {
        KeyProtection::File => Arc::new(FileStore(folder.join(KEY_FILE))),
        KeyProtection::System => system::open(entry)?,
        KeyProtection::App => anyhow::bail!("the key of this device is kept by the app"),
    };
    Ok((protection, store))
}

struct FileStore(std::path::PathBuf);

impl SecretStore for FileStore {
    fn load(&self) -> anyhow::Result<Option<Zeroizing<Vec<u8>>>> {
        match private_fs::read_now(&self.0, MAX_SECRET) {
            Ok(secret) => Ok(Some(Zeroizing::new(secret))),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error).context("the key of this device cannot be read"),
        }
    }

    fn save(&self, secret: &[u8]) -> anyhow::Result<()> {
        private_fs::replace_now(&self.0, secret).context("the key of this device cannot be saved")
    }

    fn delete(&self) -> anyhow::Result<()> {
        match std::fs::remove_file(&self.0) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error.into()),
            _ => Ok(()),
        }
    }
}

#[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
mod system {
    use super::*;
    use keyring_core::{Entry, Error};
    use std::collections::HashMap;

    const SERVICE: &str = "punch";

    struct SystemStore(Entry);

    pub fn open(entry: &str) -> anyhow::Result<Arc<dyn SecretStore>> {
        #[cfg(target_os = "windows")]
        let (store, modifiers) = (
            windows_native_keyring_store::Store::new(),
            // The default roams to other computers of the same account.
            HashMap::from([("persistence", "Local")]),
        );
        #[cfg(target_os = "macos")]
        let (store, modifiers) = (
            apple_native_keyring_store::keychain::Store::new(),
            HashMap::new(),
        );
        #[cfg(target_os = "linux")]
        let (store, modifiers) = (
            zbus_secret_service_keyring_store::Store::new(),
            HashMap::new(),
        );
        let unavailable = "the system's key store is not available";
        let store: Arc<keyring_core::CredentialStore> = store.context(unavailable)?;
        let entry = Entry::new_in_store_with_modifiers(&store, SERVICE, entry, &modifiers)
            .context(unavailable)?;
        Ok(Arc::new(SystemStore(entry)))
    }

    impl SecretStore for SystemStore {
        fn load(&self) -> anyhow::Result<Option<Zeroizing<Vec<u8>>>> {
            match self.0.get_secret() {
                Ok(secret) => Ok(Some(Zeroizing::new(secret))),
                Err(Error::NoEntry) => Ok(None),
                Err(error) => Err(describe(error)),
            }
        }

        fn save(&self, secret: &[u8]) -> anyhow::Result<()> {
            self.0.set_secret(secret).map_err(describe)
        }

        fn delete(&self) -> anyhow::Result<()> {
            match self.0.delete_credential() {
                Ok(()) | Err(Error::NoEntry) => Ok(()),
                Err(error) => Err(describe(error)),
            }
        }
    }

    /// Some of these errors contain the secret, so only the kind is passed on.
    fn describe(error: Error) -> anyhow::Error {
        let reason = match error {
            Error::NoStorageAccess(_) => "it is locked or refused access",
            Error::PlatformFailure(_) => "it reported an error",
            Error::Ambiguous(_) => "it has several entries for this device",
            _ => "it could not handle the key",
        };
        anyhow::anyhow!("the system's key store cannot be used: {reason}")
    }
}

#[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
mod system {
    use super::*;

    pub fn open(_entry: &str) -> anyhow::Result<Arc<dyn SecretStore>> {
        anyhow::bail!("this system has no key store that Punch can use by itself")
    }
}
