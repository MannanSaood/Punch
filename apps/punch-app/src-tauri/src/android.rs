//! Android: one web view, and `Bridge.kt` for everything that only the system
//! can do. No page can call that bridge, because it has no permission entry.

use crate::pages::{self, Listening, Page, Showing, Terminals, MAIN};
use base64::{engine::general_purpose::STANDARD, Engine};
use punch_app::*;
use punch_core::devices::unlock::UnlockKey;
use punch_core::devices::SecretStore;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::json;
use std::fs::File;
use std::os::fd::{FromRawFd, OwnedFd};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tauri::plugin::PluginHandle;
use tauri::webview::{PageLoadEvent, PermissionResponse};
use tauri::{AppHandle, Manager, Webview, WebviewUrl, WebviewWindowBuilder, Wry};
use tokio::sync::{broadcast::error::RecvError, watch};
use zeroize::Zeroizing;

#[derive(Clone)]
struct Bridge(PluginHandle<Wry>);

impl Bridge {
    async fn call<T: DeserializeOwned>(&self, what: &str, with: impl Serialize) -> Result<T> {
        let answer = self.0.run_mobile_plugin_async(what, with).await;
        answer.map_err(pages::other)
    }

    async fn is_metered(&self) -> bool {
        let metered: Result<Value<bool>> = self.call("isMetered", ()).await;
        metered.is_ok_and(|it| it.value)
    }

    /// Never on the thread of the user interface, which has to do the work.
    fn wait<T: DeserializeOwned>(&self, what: &str, with: impl Serialize) -> anyhow::Result<T> {
        Ok(self.0.run_mobile_plugin(what, with)?)
    }
}

#[derive(Deserialize)]
struct Value<T> {
    value: T,
}

pub fn plugins(builder: tauri::Builder<Wry>) -> tauri::Builder<Wry> {
    let plugin = tauri::plugin::Builder::<Wry>::new("bridge")
        .setup(|app, api| {
            let bridge = api.register_android_plugin("io.github.mannansaood.punch", "Bridge")?;
            app.manage(Bridge(bridge));
            Ok(())
        })
        .build();
    // The app may use the camera to scan a code. A page never may, and without
    // this it could as soon as the person has allowed it to the app.
    let deny = |_, _| PermissionResponse::Deny;
    builder.plugin(plugin).on_permission_request(deny)
}

pub fn options(app: &tauri::App) -> anyhow::Result<Options> {
    #[derive(Deserialize)]
    struct Folders {
        /// Private to this app, and in no backup.
        home: PathBuf,
    }
    let bridge = app.state::<Bridge>().inner().clone();
    let Folders { home } = bridge.wait("folders", ())?;
    // Parts of the core look there by themselves. Nothing else runs yet that
    // could read it at the same moment.
    std::env::set_var("PUNCH_HOME", home.join("punch"));
    let vault = Arc::new(bridge);
    let deliver = Arc::clone(&vault);
    Ok(Options {
        downloads: home.join("arriving"),
        home: None,
        key_store: Some(vault.clone()),
        unlock: Some(vault),
        deliver: Some(Arc::new(move |path: &Path| {
            let saved: Value<String> = deliver.wait("deliver", json!({ "path": path }))?;
            Ok(saved.value)
        })),
        only_files: true,
        clipboard: None,
        delivered_to: Some("Downloads/Punch".into()),
    })
}

/// The key of this device, encrypted with a key that never leaves Android
/// Keystore.
impl SecretStore for Bridge {
    fn load(&self) -> anyhow::Result<Option<Zeroizing<Vec<u8>>>> {
        let secret: Value<Option<String>> = self.wait("loadSecret", ())?;
        let Some(text) = secret.value.map(Zeroizing::new) else {
            return Ok(None);
        };
        Ok(Some(Zeroizing::new(STANDARD.decode(&*text)?)))
    }

    fn save(&self, secret: &[u8]) -> anyhow::Result<()> {
        let text = Zeroizing::new(STANDARD.encode(secret));
        self.wait("saveSecret", json!({ "value": &*text }))
    }

    fn delete(&self) -> anyhow::Result<()> {
        self.wait("deleteSecret", ())
    }
}

/// A key that needs a finger, the face or the screen lock for each use.
impl UnlockKey for Bridge {
    fn public_key(&self) -> anyhow::Result<Vec<u8>> {
        let key: Value<String> = self.wait("unlockKey", ())?;
        Ok(STANDARD.decode(key.value)?)
    }

    fn sign(&self, message: &[u8], computer: &str) -> anyhow::Result<Vec<u8>> {
        let message = STANDARD.encode(message);
        let computer = punch_core::safety::visible(computer);
        let with = json!({ "message": message, "computer": computer });
        let signature: Value<String> = self.wait("unlock", with)?;
        Ok(STANDARD.decode(signature.value)?)
    }
}

pub fn open(handle: &AppHandle) -> anyhow::Result<()> {
    WebviewWindowBuilder::new(handle, MAIN, WebviewUrl::App("index.html".into()))
        .on_navigation(pages::is_own)
        .on_page_load(|window, load| {
            // Only for a page that is really loaded, and not when a script
            // changes the address.
            if load.event() != PageLoadEvent::Started {
                return;
            }
            let page = Page::at(MAIN, load.url());
            // Only the main page knows how to stay clear of the status bar.
            if page != Some(Page::Main) {
                let bridge = window.state::<Bridge>().inner().clone();
                tauri::async_runtime::spawn(async move {
                    let _: Result<pages::Edges> =
                        bridge.call("edges", json!({ "all": false })).await;
                });
            }
            let secret = window.state::<Showing>().load(page);
            // What the main page hears is not for the page of a terminal.
            window.state::<Listening>().next();
            // Going back leaves a terminal without a word, and so does loading its
            // page again.
            let terminals = window.state::<Terminals>();
            if page != Some(Page::Terminal) || terminals.is_started(MAIN) {
                terminals.end(MAIN, &window.state::<App>());
            }
            let tell = format!(
                "window.punchPage = '{secret}'; window.dispatchEvent(new Event('punch-page'))"
            );
            if let Err(error) = window.eval(tell) {
                tracing::error!("the page cannot be used: {error}");
            }
        })
        .build()?;
    let (app, bridge) = parts(handle);
    tauri::async_runtime::spawn(ask_all(app.clone(), bridge.clone()));
    tauri::async_runtime::spawn(shared(app.clone(), bridge.clone()));
    let (visible, watch) = watch::channel(true);
    tauri::async_runtime::spawn(keep(app.clone(), bridge.clone(), watch));
    tauri::async_runtime::spawn(live(app, bridge, visible));
    Ok(())
}

fn parts(handle: &AppHandle) -> (App, Bridge) {
    let app = handle.state::<App>().inner().clone();
    (app, handle.state::<Bridge>().inner().clone())
}

/// Ask every question with a native dialog, where no script can touch it.
async fn ask_all(app: App, bridge: Bridge) {
    let mut events = app.subscribe();
    let mut asked = std::collections::HashSet::new();
    loop {
        let new = match events.recv().await {
            Ok(Event::Question { question }) => vec![question],
            Ok(Event::QuestionClosed { id }) => {
                asked.remove(&id);
                let _: Result<()> = bridge.call("unask", json!({ "id": id })).await;
                continue;
            }
            Err(RecvError::Lagged(_)) => {
                // Some may have ended without a word.
                let _: Result<()> = bridge.call("unaskAll", ()).await;
                asked.clear();
                app.overview().questions
            }
            Err(RecvError::Closed) => return,
            Ok(_) => continue,
        };
        for question in new {
            if !asked.insert(question.id.clone()) {
                continue;
            }
            let (app, bridge) = (app.clone(), bridge.clone());
            tauri::async_runtime::spawn(async move {
                #[derive(Deserialize)]
                struct Said {
                    /// The dialog is gone because the question is.
                    #[serde(default)]
                    gone: bool,
                    #[serde(default)]
                    yes: bool,
                    #[serde(default)]
                    chosen: Vec<usize>,
                }
                let warn = app.settings().warn_mobile_data;
                let sheet = match warn && bridge.is_metered().await {
                    true => question.sheet_on_mobile_data(),
                    false => question.sheet(),
                };
                // While the app is not visible, a notification says that there
                // is a question. It can only open the app.
                let with = json!({ "sheet": sheet, "notice": sheet.notice() });
                let said: Result<Said> = bridge.call("ask", with).await;
                let answer = match said {
                    Ok(Said { gone: true, .. }) => return,
                    Ok(Said { yes, chosen, .. }) => question.answer(&Reply { yes, chosen }),
                    Err(error) => Err(error),
                };
                if let Err(error) = &answer {
                    tracing::warn!("no answer to a question: {error}");
                }
                let answered = app.answer(&question.id, answer.unwrap_or_default());
                if answered.is_err_and(|it| it.code == Code::TooSoon) {
                    let _ = app.answer(&question.id, Answer::default());
                }
            });
        }
    }
}

/// As long as something runs, Android lets the app go on without its window, and
/// shows a notification about it.
async fn keep(app: App, bridge: Bridge, visible: watch::Receiver<bool>) {
    let mut events = app.subscribe();
    let mut shown = None;
    loop {
        let now = app.overview().notice();
        if now != shown {
            let done: Result<()> = match &now {
                Some(notice) => bridge.call("keep", notice).await,
                None => bridge.call("rest", ()).await,
            };
            if let Err(error) = done {
                tracing::warn!("this may stop when the app is left: {error}");
            }
            if now.is_none() && !*visible.borrow() {
                app.pause();
            }
            shown = now;
            // Often enough for a person, and Android ignores more than that.
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
        if let Err(RecvError::Closed) = events.recv().await {
            return;
        }
    }
}

/// Paired devices reach this phone while the app is visible or something runs.
/// Somebody who only looks up a code elsewhere is back before this ends.
const GRACE: Duration = Duration::from_secs(10);

/// Without its activity, the bridge refuses every call. A new activity is there
/// within this time if somebody opened the app again.
const PATIENCE: u32 = 3;

/// What happens to the app outside its pages.
async fn live(app: App, bridge: Bridge, visible: watch::Sender<bool>) {
    let mut refused = 0;
    loop {
        let event: Result<Value<String>> = bridge.call("life", ()).await;
        refused = if event.is_ok() { 0 } else { refused + 1 };
        match event.as_ref().map(|it| it.value.as_str()) {
            Ok("visible") => {
                visible.send_replace(true);
                if let Err(error) = app.start().await {
                    tracing::warn!("paired devices cannot reach this one: {error}");
                }
            }
            Ok("hidden") => {
                visible.send_replace(false);
                let (app, mut visible) = (app.clone(), visible.subscribe());
                tauri::async_runtime::spawn(async move {
                    let back = tokio::time::timeout(GRACE, visible.wait_for(|it| *it));
                    if back.await.is_err() && !app.is_busy() {
                        app.pause();
                    }
                });
            }
            // From the notification
            Ok("stop") => app.stop_all().await,
            // Somebody threw the app away, so nothing may go on without them.
            Ok("gone") => leave(&app, &bridge).await,
            Ok(_) => {}
            // It went while something else was going on here.
            Err(_) if refused >= PATIENCE => leave(&app, &bridge).await,
            Err(error) => {
                tracing::warn!("nobody says what happens to the app: {error}");
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
        }
    }
}

/// The window cannot come back in this process, so it ends once the other side
/// knows.
async fn leave(app: &App, bridge: &Bridge) {
    app.pause();
    app.stop_all().await;
    let ended = async {
        while app.is_busy() {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    };
    let _ = tokio::time::timeout(Duration::from_secs(3), ended).await;
    // Starts the app again if somebody opened it in the meantime. Usually nobody
    // did, and without an activity the bridge cannot be reached. The service and
    // its notification end together with the process.
    let left: Result<()> = bridge.call("leave", ()).await;
    if left.is_err() {
        // `std::process::exit` cleans up what other threads still use, and then
        // Android reports a crash.
        unsafe { libc::_exit(0) }
    }
}

/// Files that other apps share with this one.
async fn shared(app: App, bridge: Bridge) {
    loop {
        match bridge.call::<Files>("shared", ()).await {
            Ok(files) => app.offer(files.pick(&app)),
            Err(error) => {
                // Another app may have shared nonsense. The next one may not.
                tracing::warn!("this cannot be shared with Punch: {error}");
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
        }
    }
}

#[derive(Deserialize)]
struct Files {
    files: Vec<Opened>,
}

#[derive(Deserialize)]
struct Opened {
    name: String,
    /// Ours from now on.
    fd: Option<i32>,
    #[serde(default)]
    problem: String,
}

impl Files {
    fn pick(self, app: &App) -> Vec<Result<Picked>> {
        let pick = |it: Opened| {
            let Some(fd) = it.fd.filter(|fd| *fd >= 0) else {
                let message = format!("{} cannot be read: {}", it.name, it.problem);
                return Err(pages::other(message));
            };
            // SAFETY: `Bridge.kt` detached it, so nothing else closes it.
            let fd = unsafe { OwnedFd::from_raw_fd(fd) };
            app.pick(&it.name, File::from(fd))
        };
        self.files.into_iter().map(pick).collect()
    }
}

/// Questions have no page here.
pub fn question_of(_: &Webview) -> Result<&str> {
    Err(Error::new(Code::NotAllowed, "this page may not do that"))
}

pub async fn open_terminal(handle: &AppHandle, device: &str) -> Result<()> {
    let (app, _) = parts(handle);
    let device = pages::device(&app, device).await?;
    let window = handle.get_webview_window(MAIN);
    let window = window.ok_or_else(|| pages::other("there is no window"))?;
    let own = window.url().map_err(pages::other)?;
    let terminals = handle.state::<Terminals>();
    terminals.end(MAIN, &app);
    let page = terminals.expect(MAIN, device);
    let page = own.join(&format!("/{page}")).map_err(pages::other)?;
    window.navigate(page).map_err(pages::other)
}

pub async fn close_terminal(handle: &AppHandle, webview: &Webview) -> Result<()> {
    handle.state::<Terminals>().end(MAIN, &parts(handle).0);
    webview.eval("history.back()").map_err(pages::other)
}

pub async fn choose_files(handle: &AppHandle) -> Result<Vec<Picked>> {
    let (app, bridge) = parts(handle);
    let files: Files = bridge.call("chooseFiles", ()).await?;
    files.pick(&app).into_iter().collect()
}

/// The bridge only tells the first characters, which is enough for a code.
pub async fn send_clipboard(_: &AppHandle, _: &str) -> Result<String> {
    let message = "the clipboard cannot be sent from this device yet";
    Err(Error::new(Code::Other, message))
}

pub async fn choose_whole_folder(_: &AppHandle) -> Result<Vec<Picked>> {
    let message = "whole folders cannot be chosen on this device yet";
    Err(Error::new(Code::Other, message))
}

/// Received files always go to Downloads/Punch, where other apps find them.
pub async fn choose_folder(_: &AppHandle) -> Result<bool> {
    let message = "files are always saved in Downloads on this device";
    Err(Error::new(Code::Other, message))
}

/// Opens the list of downloads.
pub async fn show_saved(handle: &AppHandle, _: &str, _: usize) -> Result<()> {
    parts(handle).1.call("showDownloads", ()).await
}

pub async fn open_local(handle: &AppHandle, address: &str) -> Result<()> {
    let with = json!({ "value": address });
    parts(handle).1.call("openAddress", with).await
}

pub async fn share_code(handle: &AppHandle, code: &str) -> Result<()> {
    let with = json!({ "value": code });
    parts(handle).1.call("shareText", with).await
}

/// Everything that was copied. `commands.rs` lets only a code through.
pub async fn clipboard(handle: &AppHandle) -> String {
    let copied: Result<Value<String>> = parts(handle).1.call("clipboard", ()).await;
    copied.map(|it| it.value).unwrap_or_default()
}

/// What a QR code says that looks like one of Punch, or nothing if somebody
/// closed the camera. `commands.rs` lets only a code through.
pub async fn scan(handle: &AppHandle) -> Result<Option<String>> {
    let seen: Value<Option<String>> = parts(handle).1.call("scan", ()).await?;
    Ok(seen.value)
}

/// The main page asks for this, and keeps its content below the status bar then.
pub async fn edges(handle: &AppHandle) -> pages::Edges {
    let edges = parts(handle).1.call("edges", json!({ "all": true })).await;
    edges.unwrap_or_default()
}

pub async fn is_metered(handle: &AppHandle) -> bool {
    parts(handle).1.is_metered().await
}
