//! New versions of Punch. All of it is off until the owner of Punch has put a
//! key into `tauri.conf.json`: see docs/apps/DESKTOP_RELEASE.md.
//!
//! Only a person starts an update, by the answer to a question in a window of
//! its own. What GitHub says about a version is not signed until the file is
//! there, so nothing of it is shown but a plain number like 1.2.3, and only the
//! file whose signature has the same number is installed.

use crate::pages::{self, Updated, Updates};
use punch_app::{App, Code, Error, Result};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};
use tauri::utils::config::BundleType;
use tauri::{AppHandle, Manager};
use tauri_plugin_updater::{Update, UpdaterExt};

/// Nothing of Punch is that large.
const LARGEST: usize = 300 << 20;
/// After a no. The page can ask again as often as it likes.
const PAUSE: Duration = Duration::from_secs(60);
const DAY: Duration = Duration::from_secs(24 * 60 * 60);

#[derive(Default)]
pub struct Newer {
    /// What was found last.
    version: Mutex<Option<String>>,
    refused: Mutex<Option<Instant>>,
    /// One at a time.
    work: tokio::sync::Mutex<()>,
}

/// An address and a key for `test/drive.ts`. Never in a release.
fn for_tests() -> Option<(String, String)> {
    let read = |name| std::env::var(name).ok();
    cfg!(debug_assertions)
        .then(|| Some((read("PUNCH_TEST_UPDATES")?, read("PUNCH_TEST_UPDATE_KEY")?)))
        .flatten()
}

fn key(handle: &AppHandle) -> String {
    if let Some((_, key)) = for_tests() {
        return key;
    }
    let config = handle.config().plugins.0.get("updater");
    let key = config.and_then(|it| it["pubkey"].as_str());
    key.unwrap_or_default().trim().to_string()
}

pub fn state(handle: &AppHandle) -> Updates {
    if key(handle).is_empty() {
        return Updates::Off;
    }
    // Packages belong to the package manager. Replacing one needs the password
    // of the administrator, and Punch does not ask for that. The variable alone
    // does not count: it can come from another AppImage that started this one,
    // and names the file that would be replaced.
    let is_appimage = || {
        tauri::utils::platform::bundle_type() == Some(BundleType::AppImage)
            && std::env::var_os("APPIMAGE").is_some()
    };
    if cfg!(target_os = "linux") && !is_appimage() {
        return Updates::ByHand;
    }
    Updates::Works
}

pub fn newer(handle: &AppHandle) -> Option<String> {
    let state = handle.state::<Newer>();
    let version = state.version.lock().unwrap_or_else(PoisonError::into_inner);
    version.clone()
}

async fn look(handle: &AppHandle) -> Result<Option<Update>> {
    if state(handle) == Updates::Off {
        return Err(Error::new(
            Code::Other,
            "this Punch cannot look for updates",
        ));
    }
    let updater = handle.updater_builder().timeout(Duration::from_secs(30));
    // Windows starts the new one with the arguments of this one, and then this.
    let mut updater = updater.installer_arg(super::UPDATED);
    match for_tests() {
        // Also what GitHub redirects to.
        None => updater = updater.configure_client(|it| it.https_only(true)),
        Some((address, key)) => {
            let address = address.parse().map_err(pages::other)?;
            updater = updater
                .pubkey(key)
                .endpoints(vec![address])
                .map_err(failed)?;
        }
    }
    let update = updater.build().map_err(failed)?.check().await;
    let update = update.map_err(failed)?;
    if update.as_ref().is_some_and(|it| !is_plain(&it.version)) {
        let message = "the newest release has a version that Punch does not understand";
        return Err(Error::new(Code::Other, message));
    }
    found(handle, update.as_ref().map(|it| it.version.clone()));
    Ok(update)
}

fn found(handle: &AppHandle, version: Option<String>) {
    let state = handle.state::<Newer>();
    *state.version.lock().unwrap_or_else(PoisonError::into_inner) = version;
}

/// Like `1.2.3`. Anything longer could carry a message of its own.
fn is_plain(version: &str) -> bool {
    let parts: Vec<_> = version.split('.').collect();
    let is_number =
        |it: &&str| (1..=5).contains(&it.len()) && it.bytes().all(|it| it.is_ascii_digit());
    parts.len() == 3 && parts.iter().all(is_number)
}

fn failed(error: tauri_plugin_updater::Error) -> Error {
    use tauri_plugin_updater::Error as E;
    tracing::warn!("no update: {error}");
    let message = match error {
        E::ReleaseNotFound => {
            "the releases of Punch have no update for this app, or cannot be read now"
        }
        E::PreviousAppNotRestored(path) => {
            let path = path.display();
            let message = format!("the update failed. Punch is now here: {path}. Move it back");
            return Error::new(Code::Other, message);
        }
        E::Reqwest(_) | E::Network(_) => {
            let message = "the releases of Punch cannot be reached now";
            return Error::new(Code::Offline, message);
        }
        E::TargetNotFound(_) | E::TargetsNotFound(_) => {
            "the new version is not there for this kind of computer"
        }
        E::Minisign(_)
        | E::Base64(_)
        | E::SignatureUtf8(_)
        | E::MissingSignedVersion
        | E::SignedVersionMismatch { .. } => {
            "the new version does not have the signature of Punch, so it was not installed"
        }
        _ if cfg!(target_os = "macos") => {
            "the new version could not be installed. Move Punch to Applications and try again"
        }
        _ => "the new version could not be installed",
    };
    Error::new(Code::Other, message)
}

/// Looks for a new version, asks, and installs it. Ends the app if it does.
pub async fn update(handle: &AppHandle, app: &App) -> Result<Updated> {
    let shared = handle.state::<Newer>();
    let Ok(_one) = shared.work.try_lock() else {
        return Err(Error::new(Code::Busy, "Punch is looking already"));
    };
    let refused = || {
        shared
            .refused
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    };
    if refused().is_some_and(|it| it.elapsed() < PAUSE) {
        let message = "you said no a moment ago; try again in a minute";
        return Err(Error::new(Code::Busy, message));
    }
    let Some(mut update) = look(handle).await? else {
        return Ok(Updated::Newest);
    };
    if state(handle) == Updates::ByHand {
        let version = update.version;
        return Ok(Updated::ByHand { version });
    }
    if !app.ask_update(&update.version).await? {
        *refused() = Some(Instant::now());
        // Said again after a day, if at all.
        found(handle, None);
        return Ok(Updated::Kept);
    }
    update.timeout = Some(Duration::from_secs(30 * 60));
    let bytes = download(&update).await?;
    app.stop_all().await;
    // On Windows this does not return: the installer starts Punch again.
    update.install(bytes).map_err(failed)?;
    // Not `restart`, which repeats the arguments: `--hidden` would show nothing,
    // and `--send` would offer the same files again.
    handle.cleanup_before_exit();
    let mut env = handle.env();
    env.args_os.truncate(1);
    tauri::process::restart(&env)
}

/// Checks the signature too.
async fn download(update: &Update) -> Result<Vec<u8>> {
    let (full, mut is_full) = tokio::sync::mpsc::channel(1);
    let mut size = 0;
    let count = move |bytes, _| {
        size += bytes;
        if size > LARGEST {
            let _ = full.try_send(());
        }
    };
    tokio::select! {
        biased;
        Some(()) = is_full.recv() => Err(Error::new(Code::Other, "the new version is too large")),
        bytes = update.download(count, || {}) => bytes.map_err(failed),
    }
}

/// Says that there is something new, if the person wants that: soon after the
/// start, and then once a day. Installs nothing.
pub async fn watch(handle: AppHandle, app: App) {
    let mut last: Option<Instant> = None;
    loop {
        tokio::time::sleep(Duration::from_secs(60)).await;
        let due = last.is_none_or(|it| it.elapsed() >= DAY);
        if due && app.settings().look_for_updates && state(&handle) != Updates::Off {
            last = Some(Instant::now());
            let _ = look(&handle).await;
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_version_is_a_number_and_no_message() {
        assert!(super::is_plain("0.11.0") && super::is_plain("10.0.12345"));
        for bad in [
            "",
            "1.2",
            "1.2.3.4",
            "1.2.",
            "1.2.123456",
            "9.0.0-get.it.from.example.org",
            "1.0.0+x",
        ] {
            assert!(!super::is_plain(bad), "{bad}");
        }
    }
}
