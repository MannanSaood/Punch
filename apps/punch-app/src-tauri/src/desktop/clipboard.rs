//! The clipboard of the system. It is only read when a person sends it, and
//! only written when a person accepts what another device sent.

use super::app;
use crate::pages;
use punch_app::*;
use std::sync::{Mutex, PoisonError};
use tauri::AppHandle;
use tauri_plugin_dialog::{DialogExt, MessageDialogKind};

/// On Linux, what was put there is gone once this is.
static CLIPBOARD: Mutex<Option<arboard::Clipboard>> = Mutex::new(None);

/// One after the other: Windows lets only one at a time have it.
fn with<T>(
    work: impl FnOnce(&mut arboard::Clipboard) -> std::result::Result<T, arboard::Error>,
) -> std::result::Result<T, arboard::Error> {
    let mut kept = CLIPBOARD.lock().unwrap_or_else(PoisonError::into_inner);
    let mut clipboard = match kept.take() {
        Some(clipboard) => clipboard,
        None => arboard::Clipboard::new()?,
    };
    let done = work(&mut clipboard);
    *kept = Some(clipboard);
    done
}

/// It could be a password, so it stays out of the lists of what was copied, and
/// out of the clipboard that Windows shares between computers.
pub fn put(text: &str) -> anyhow::Result<()> {
    let put = with(|clipboard| {
        let set = clipboard.set();
        #[cfg(windows)]
        let set = arboard::SetExtWindows::exclude_from_monitoring(set);
        #[cfg(target_os = "macos")]
        let set = arboard::SetExtApple::exclude_from_history(set);
        #[cfg(target_os = "linux")]
        let set = arboard::SetExtLinux::exclude_from_history(set);
        set.text(text)
    });
    put.map_err(|error| anyhow::anyhow!("the clipboard cannot be used now: {error}"))
}

pub async fn send(handle: &AppHandle, device: &str) -> Result<String> {
    let read = tokio::task::spawn_blocking(|| with(arboard::Clipboard::get_text)).await;
    let copied = match read.map_err(pages::other)? {
        Ok(copied) => copied,
        // A picture, for example.
        Err(arboard::Error::ContentNotAvailable) => String::new(),
        Err(error) => return Err(pages::other(error)),
    };
    app(handle).send_clipboard(device, copied).await
}

/// Somebody pressed the shortcut. The window may be closed, so a problem gets a
/// message of its own. If it works, the other device is where to look.
pub fn pressed(handle: &AppHandle) {
    let handle = handle.clone();
    tauri::async_runtime::spawn(async move {
        let app = app(&handle);
        let Some(device) = app.settings().clipboard_to else {
            return;
        };
        let mut events = app.subscribe();
        let failed = match send(&handle, &device).await {
            Err(error) if error.code == Code::Busy => return,
            Err(error) => error,
            Ok(id) => loop {
                match app.session(&id).map(|it| it.state) {
                    Ok(State::Failed { error }) => break error,
                    Ok(state) if !state.is_over() => {}
                    _ => return,
                }
                // Also if some were missed.
                if let Err(tokio::sync::broadcast::error::RecvError::Closed) = events.recv().await {
                    return;
                }
            },
        };
        handle
            .dialog()
            .message(failed.message)
            .title("The clipboard was not sent")
            .kind(MessageDialogKind::Info)
            .show(|_| {});
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Changes the real clipboard, so only on machines that nobody uses.
    #[test]
    fn text_can_be_put_there_and_read() {
        if std::env::var_os("CI").is_none() || cfg!(target_os = "linux") {
            return;
        }
        put("from Punch").unwrap();
        assert_eq!(with(arboard::Clipboard::get_text).unwrap(), "from Punch");
    }
}
