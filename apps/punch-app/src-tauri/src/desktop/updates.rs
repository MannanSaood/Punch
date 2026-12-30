//! New versions of Punch. All of it is off until the owner of Punch has put a
//! key into `tauri.conf.json`: see docs/apps/DESKTOP_RELEASE.md.
//!
//! Only a person starts an update, by the answer to a question in a window of
//! its own. What GitHub says about a version is not signed, so nothing of it is
//! shown but the number, and that has to be the one in the signature.

use crate::pages::{self, Updated, Updates};
use punch_app::{App, Code, Error, Result};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};
use tauri_plugin_updater::{Update, UpdaterExt};

/// Nothing of Punch is that large.
const LARGEST: usize = 300 << 20;
const DAY: Duration = Duration::from_secs(24 * 60 * 60);

#[derive(Default)]
pub struct Newer {
    /// What was found last.
    version: Mutex<Option<String>>,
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
    // of the administrator, and Punch does not ask for that.
    if cfg!(target_os = "linux") && std::env::var_os("APPIMAGE").is_none() {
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
        return Err(Error::new(Code::Other, "this Punch cannot look for updates"));
    }
    let mut updater = handle.updater_builder().timeout(Duration::from_secs(30));
    match for_tests() {
        // Also what GitHub redirects to.
        None => updater = updater.configure_client(|it| it.https_only(true)),
        Some((address, key)) => {
            let address = address.parse().map_err(pages::other)?;
            updater = updater.pubkey(key).endpoints(vec![address]).map_err(failed)?;
        }
    }
    let update = updater.build().map_err(failed)?.check().await;
    let update = update.map_err(failed)?;
    found(handle, update.as_ref().map(|it| it.version.clone()));
    Ok(update)
}

fn found(handle: &AppHandle, version: Option<String>) {
    let state = handle.state::<Newer>();
    *state.version.lock().unwrap_or_else(PoisonError::into_inner) = version;
}

fn failed(error: tauri_plugin_updater::Error) -> Error {
    use tauri_plugin_updater::Error as E;
    tracing::warn!("no update: {error}");
    let message = match error {
        E::Reqwest(_) | E::Network(_) | E::ReleaseNotFound => {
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
    let Some(mut update) = look(handle).await? else {
        return Ok(Updated::Newest);
    };
    if state(handle) == Updates::ByHand {
        let version = update.version;
        return Ok(Updated::ByHand { version });
    }
    if !app.ask_update(&update.version).await? {
        // Said again after a day, if at all.
        found(handle, None);
        return Ok(Updated::Kept);
    }
    update.timeout = Some(Duration::from_secs(30 * 60));
    let bytes = download(&update).await?;
    app.stop_all().await;
    // On Windows this does not return: the installer starts Punch again.
    update.install(bytes).map_err(failed)?;
    handle.restart()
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

/// Says that there is something new, if the person wants that. Installs nothing.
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
