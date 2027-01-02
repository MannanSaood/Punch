//! The window with the screen of a paired phone. It is used with the mouse and the
//! keyboard, and ends with the window.

use super::*;
use punch_core::devices::phone::{Hand, Input, Picture};
use std::sync::Arc;
use tauri::ipc::{Channel, InvokeResponseBody};
use tokio::sync::Notify;

const LABEL: &str = "phone";
/// The page is busy or gone. The phone should not wait for it forever.
const DRAWING: Duration = Duration::from_secs(2);

#[derive(Default)]
struct Now {
    device: String,
    session: Option<String>,
    /// The page has drawn the last one.
    drawn: Arc<Notify>,
}

/// The one window of that kind.
#[derive(Default)]
pub struct Phone(Mutex<Now>);

impl Phone {
    fn now(&self) -> std::sync::MutexGuard<'_, Now> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn session(&self) -> Result<String> {
        let session = self.now().session.clone();
        session.ok_or_else(|| Error::new(Code::Unknown, "no phone is shown"))
    }
}

/// Call it from an async task, see [`sign::update`].
pub async fn open_phone(handle: &AppHandle, device: &str) -> Result<()> {
    let all = app(handle).list_devices().await?;
    let known = all.into_iter().find(|it| it.id == device);
    let known = known.ok_or_else(|| Error::new(Code::Unknown, "this device is not known"))?;
    let phone = handle.state::<Phone>();
    if let Some(window) = handle.get_webview_window(LABEL) {
        if phone.now().device == device {
            let _ = window.unminimize();
            return window.set_focus().map_err(pages::other);
        }
        end(handle).await;
        phone.now().device = device.into();
        let _ = window.set_focus();
        return window.reload().map_err(pages::other);
    }
    phone.now().device = device.into();
    let opened = window(handle, LABEL, "phone.html")
        .title(punch_core::safety::visible(&known.name))
        .inner_size(400.0, 860.0)
        .min_inner_size(280.0, 400.0)
        .build();
    opened.map(drop).map_err(pages::other)
}

async fn end(handle: &AppHandle) {
    let session = handle.state::<Phone>().now().session.take();
    if let Some(session) = session {
        let _ = app(handle).stop(&session).await;
    }
}

/// The window is gone.
pub fn closed(handle: &AppHandle, label: &str) {
    if label == LABEL {
        let handle = handle.clone();
        tauri::async_runtime::spawn(async move { end(&handle).await });
    }
}

/// Asks the phone. Returns the session, and who it is.
pub async fn phone_start(
    handle: &AppHandle,
    pictures: Channel<InvokeResponseBody>,
) -> Result<(String, Peer)> {
    // The page was loaded again, or somebody tries again.
    end(handle).await;
    let drawn = Arc::new(Notify::new());
    let device = {
        let phone = handle.state::<Phone>();
        let mut now = phone.now();
        now.drawn = Arc::clone(&drawn);
        now.device.clone()
    };
    let sounds = pictures.clone();
    let play = move |piece: Vec<u8>| {
        let message = [&[SOUND], piece.as_slice()].concat();
        let _ = sounds.send(InvokeResponseBody::Raw(message));
    };
    let show = move |picture: Picture| {
        let sent = pictures.send(InvokeResponseBody::Raw(message(&picture)));
        let drawn = Arc::clone(&drawn);
        async move {
            if sent.is_ok() {
                let _ = tokio::time::timeout(DRAWING, drawn.notified()).await;
            }
        }
    };
    let app = app(handle);
    let id = app.open_phone(&device, show, play).await?;
    handle.state::<Phone>().now().session = Some(id.clone());
    if handle.get_webview_window(LABEL).is_none() {
        // It was closed meanwhile.
        end(handle).await;
    }
    let peer = app.session(&id)?.peer;
    Ok((id, peer.ok_or_else(|| pages::other("no device"))?))
}

/// In front of a piece of sound, where a picture says whether it is a whole one.
const SOUND: u8 = 2;

/// `phone/film.ts` reads it.
fn message(picture: &Picture) -> Vec<u8> {
    let mut all = Vec::with_capacity(5 + picture.data.len());
    all.push(picture.is_whole.into());
    all.extend(picture.width.to_be_bytes());
    all.extend(picture.height.to_be_bytes());
    all.extend(&picture.data);
    all
}

pub fn phone_seen(handle: &AppHandle) -> Result<()> {
    handle.state::<Phone>().now().drawn.notify_one();
    Ok(())
}

pub fn phone_whole(handle: &AppHandle) -> Result<()> {
    let session = handle.state::<Phone>().session()?;
    app(handle).use_phone(&session, Hand::Whole)
}

pub fn phone_act(handle: &AppHandle, input: Input) -> Result<()> {
    let session = handle.state::<Phone>().session()?;
    app(handle).use_phone(&session, Hand::Act(input))
}
