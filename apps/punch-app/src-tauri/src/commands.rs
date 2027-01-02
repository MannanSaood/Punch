//! Everything that a page can ask for. Each command says which page it is for,
//! and checks that itself, although the capabilities already say so: one
//! mistake in a JSON file must not be enough to approve something.

use crate::pages::{self, Desktop, Feel, Page, Sign, Updated};
use punch_app::*;
use punch_core::devices::phone::Input;
use punch_core::devices::remote::{Action, MediaKey};
use punch_core::devices::{DeviceInfo, Permission};
use serde::Serialize;
use serde_json::Value;
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, State, Webview};
use tokio::sync::broadcast;

type App<'a> = State<'a, punch_app::App>;

fn only(page: Page, webview: &Webview) -> Result<()> {
    if Page::of(webview) == Some(page) {
        return Ok(());
    }
    let message = "this page may not do that";
    Err(Error::new(Code::NotAllowed, message))
}

// ─── The main page ───────────────────────────────────────────────────────────

/// Tell the page what happens from now on. It gets everything that is there
/// already first, and again whenever it was too slow to hear all of it.
#[tauri::command]
pub fn listen(
    webview: Webview,
    handle: AppHandle,
    app: App<'_>,
    channel: Channel<Heard>,
) -> Result<()> {
    only(Page::Main, &webview)?;
    let number = handle.state::<pages::Listening>().next();
    let (app, mut events) = (app.inner().clone(), app.subscribe());
    tauri::async_runtime::spawn(async move {
        use tokio::sync::broadcast::error::RecvError;
        let mut next = Heard::Overview(app.overview());
        // A page that was loaded again asks again, and this one ends.
        while handle.state::<pages::Listening>().is(number) && channel.send(next).is_ok() {
            next = match events.recv().await {
                Ok(event) => Heard::Event(event),
                Err(RecvError::Lagged(_)) => Heard::Overview(app.overview()),
                Err(RecvError::Closed) => return,
            };
        }
    });
    Ok(())
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Heard {
    Overview(Overview),
    Event(Event),
}

#[tauri::command]
pub fn overview(webview: Webview, app: App<'_>) -> Result<Overview> {
    only(Page::Main, &webview)?;
    Ok(app.overview())
}

/// Opens the file dialog of the system. Empty if the person closed it.
#[tauri::command]
pub async fn choose_files(webview: Webview, handle: AppHandle) -> Result<Vec<Picked>> {
    only(Page::Main, &webview)?;
    pages::choose_files(&handle).await
}

/// The same for a whole folder to send. Nothing if none was chosen.
#[tauri::command]
pub async fn choose_whole_folder(webview: Webview, handle: AppHandle) -> Result<Vec<Picked>> {
    only(Page::Main, &webview)?;
    pages::choose_whole_folder(&handle).await
}

#[tauri::command]
pub fn unpick(webview: Webview, app: App<'_>, id: String) -> Result<()> {
    only(Page::Main, &webview)?;
    app.unpick(&id);
    Ok(())
}

/// Opens the folder dialog of the system. `false` if nothing was chosen.
#[tauri::command]
pub async fn choose_folder(webview: Webview, handle: AppHandle) -> Result<bool> {
    only(Page::Main, &webview)?;
    pages::choose_folder(&handle).await
}

/// Shows a received file in its folder. Never opens it.
#[tauri::command]
pub async fn show_saved(
    webview: Webview,
    handle: AppHandle,
    session: String,
    index: usize,
) -> Result<()> {
    only(Page::Main, &webview)?;
    pages::show_saved(&handle, &session, index).await
}

/// Opens the share menu of Android with the code of a session.
#[tauri::command]
pub async fn share_code(webview: Webview, handle: AppHandle, id: String) -> Result<()> {
    only(Page::Main, &webview)?;
    let session = handle.state::<punch_app::App>().session(&id)?;
    match session.state {
        punch_app::State::Code { code } => pages::share_code(&handle, &code).await,
        _ => Err(Error::new(
            Code::Unknown,
            "this code is not in use any more",
        )),
    }
}

/// Opens a port of another device in the browser. The page only says which one.
#[tauri::command]
pub async fn open_port(webview: Webview, handle: AppHandle, id: String) -> Result<()> {
    only(Page::Main, &webview)?;
    let session = handle.state::<punch_app::App>().session(&id)?;
    let open = session.kind == Kind::UsePort && session.state == punch_app::State::Running;
    let port = session.port.and_then(|it| it.local_port).filter(|_| open);
    let port = port.ok_or_else(|| Error::new(Code::Unknown, "this port is not open any more"))?;
    pages::open_local(&handle, &format!("http://localhost:{port}")).await
}

/// The code that somebody copied, on Android. A page never gets anything else
/// from the clipboard.
#[tauri::command]
pub async fn paste_code(webview: Webview, handle: AppHandle) -> Result<String> {
    only(Page::Main, &webview)?;
    #[cfg(target_os = "android")]
    let copied = pages::clipboard(&handle).await;
    #[cfg(not(target_os = "android"))]
    let copied = {
        let _ = handle;
        String::new()
    };
    let code = punch_core::code::PairingCode::parse(&copied)?;
    Ok(code.reveal().to_string())
}

/// The code in the QR code that somebody held the phone over, on Android, or
/// nothing if they closed the camera. A page never gets anything else from it.
#[tauri::command]
pub async fn scan_code(webview: Webview, handle: AppHandle) -> Result<Option<String>> {
    only(Page::Main, &webview)?;
    let Some(seen) = pages::scan(&handle).await? else {
        return Ok(None);
    };
    let code = punch_core::code::PairingCode::from_qr(&seen)?;
    Ok(Some(code.reveal().to_string()))
}

/// Android: whether paired devices reach this phone while the app is not open.
#[tauri::command]
pub async fn reach(webview: Webview) -> Result<pages::Reach> {
    only(Page::Main, &webview)?;
    pages::reach().await
}

/// Turning it on opens a question. Says what is true afterwards.
#[tauri::command]
pub async fn set_reach(webview: Webview, app: App<'_>, on: bool) -> Result<bool> {
    only(Page::Main, &webview)?;
    let on = on && app.ask_stay_reachable().await?;
    pages::set_reach(on).await?;
    Ok(on)
}

/// Android: the list of apps that may use the battery freely.
#[tauri::command]
pub async fn open_battery(webview: Webview) -> Result<()> {
    only(Page::Main, &webview)?;
    pages::open_battery().await
}

/// What the system has at the top of the screen. From then on, the main page
/// also draws behind it.
#[tauri::command]
pub async fn edges(webview: Webview, handle: AppHandle) -> Result<pages::Edges> {
    only(Page::Main, &webview)?;
    Ok(pages::edges(&handle).await)
}

/// Whether using the network now may cost the person money.
#[tauri::command]
pub async fn is_metered(webview: Webview, handle: AppHandle) -> Result<bool> {
    only(Page::Main, &webview)?;
    Ok(pages::is_metered(&handle).await)
}

#[tauri::command]
pub async fn send(
    webview: Webview,
    app: App<'_>,
    files: Vec<String>,
    to: Target,
    copies: u32,
) -> Result<String> {
    only(Page::Main, &webview)?;
    app.send(&files, &to, copies).await
}

/// The same files for several paired devices. Returns the group of their sessions.
#[tauri::command]
pub async fn send_to_all(
    webview: Webview,
    app: App<'_>,
    files: Vec<String>,
    devices: Vec<String>,
) -> Result<String> {
    only(Page::Main, &webview)?;
    app.send_to_all(&files, &devices).await
}

/// A code with which several people send files to this device. A question comes
/// before the files of each of them.
#[tauri::command]
pub async fn collect(webview: Webview, app: App<'_>) -> Result<String> {
    only(Page::Main, &webview)?;
    Ok(app.collect())
}

/// A code with which several people get these files. A question comes before each
/// of them gets any.
#[tauri::command]
pub async fn hand_out(webview: Webview, app: App<'_>, files: Vec<String>) -> Result<String> {
    only(Page::Main, &webview)?;
    app.hand_out(&files)
}

/// The name that somebody typed, and the files they chose, for the code of a
/// group that they entered.
#[tauri::command]
pub async fn join_group(
    webview: Webview,
    app: App<'_>,
    id: String,
    name: String,
    files: Vec<String>,
) -> Result<()> {
    only(Page::Main, &webview)?;
    app.join_group(&id, &name, &files)
}

/// Keep the port that a session uses, with a name.
#[tauri::command]
pub async fn save_port(webview: Webview, app: App<'_>, id: String, name: String) -> Result<()> {
    only(Page::Main, &webview)?;
    app.save_port(&id, &name).await
}

#[tauri::command]
pub async fn forget_port(webview: Webview, app: App<'_>, id: String) -> Result<()> {
    only(Page::Main, &webview)?;
    app.forget_port(&id).await
}

#[tauri::command]
pub async fn open_saved(webview: Webview, app: App<'_>, id: String) -> Result<String> {
    only(Page::Main, &webview)?;
    app.open_saved(&id).await
}

#[tauri::command]
pub async fn retry(webview: Webview, app: App<'_>, id: String) -> Result<String> {
    only(Page::Main, &webview)?;
    app.retry(&id).await
}

/// Asks whether a session that found no direct way may use a relay, and starts
/// it again then. Nothing if the person said no.
#[tauri::command]
pub async fn relay_once(webview: Webview, app: App<'_>, id: String) -> Result<Option<String>> {
    only(Page::Main, &webview)?;
    // Their own pages ask for that, because only those can start another.
    if matches!(app.session(&id)?.kind, Kind::Terminal | Kind::Pointer) {
        return Err(pages::other("open it again instead"));
    }
    app.relay_once(&id).await
}

// Commands that start something are async, so that they run where Tokio does.
#[tauri::command]
pub async fn open_code(webview: Webview, app: App<'_>, code: String) -> Result<String> {
    only(Page::Main, &webview)?;
    app.open_code(&code)
}

#[tauri::command]
pub async fn share_port(webview: Webview, app: App<'_>, share: SharePort) -> Result<String> {
    only(Page::Main, &webview)?;
    app.share_port(share).await
}

#[tauri::command]
pub async fn use_port(
    webview: Webview,
    app: App<'_>,
    device: String,
    port: SharedPort,
    local_port: Option<u16>,
) -> Result<String> {
    only(Page::Main, &webview)?;
    app.use_port(&device, port, local_port).await
}

#[tauri::command]
pub async fn chat(webview: Webview, app: App<'_>, with: Target) -> Result<String> {
    only(Page::Main, &webview)?;
    app.chat(&with).await
}

/// Sends the text on the clipboard to a paired device. The page never sees it.
#[tauri::command]
pub async fn send_clipboard(webview: Webview, handle: AppHandle, device: String) -> Result<String> {
    only(Page::Main, &webview)?;
    pages::send_clipboard(&handle, &device).await
}

/// Which device gets it with the shortcut. Choosing one asks first. No device turns the shortcut off.
#[tauri::command]
pub async fn set_clipboard_key(
    webview: Webview,
    handle: AppHandle,
    device: Option<String>,
) -> Result<bool> {
    only(Page::Main, &webview)?;
    pages::set_clipboard_key(&handle, device).await
}

#[tauri::command]
pub fn say(webview: Webview, app: App<'_>, id: String, text: String) -> Result<()> {
    only(Page::Main, &webview)?;
    app.say(&id, &text)
}

#[tauri::command]
pub fn messages(webview: Webview, app: App<'_>, id: String) -> Result<Vec<Message>> {
    only(Page::Main, &webview)?;
    app.messages(&id)
}

#[tauri::command]
pub async fn pair(webview: Webview, app: App<'_>) -> Result<String> {
    only(Page::Main, &webview)?;
    Ok(app.pair())
}

/// Opens the page of a terminal. That page starts it.
#[tauri::command]
pub async fn open_terminal(webview: Webview, handle: AppHandle, device: String) -> Result<()> {
    only(Page::Main, &webview)?;
    pages::open_terminal(&handle, &device).await
}

/// Phones only: opens the page for the pointer and the keyboard of a computer.
/// That page starts it.
#[tauri::command]
pub async fn open_pointer(webview: Webview, handle: AppHandle, device: String) -> Result<()> {
    only(Page::Main, &webview)?;
    pages::open_pointer(&handle, &device).await
}

/// Starts to use the keys for media of a computer. Nobody there is asked.
#[tauri::command]
pub async fn open_media(webview: Webview, app: App<'_>, device: String) -> Result<String> {
    only(Page::Main, &webview)?;
    app.open_media(&device).await
}

#[tauri::command]
pub async fn press_media(webview: Webview, app: App<'_>, id: String, key: MediaKey) -> Result<()> {
    only(Page::Main, &webview)?;
    app.press_media(&id, key)
}

#[tauri::command]
pub async fn stop(webview: Webview, app: App<'_>, id: String) -> Result<()> {
    only(Page::Main, &webview)?;
    app.stop(&id).await
}

#[tauri::command]
pub async fn stop_all(webview: Webview, app: App<'_>) -> Result<()> {
    only(Page::Main, &webview)?;
    app.stop_all().await;
    Ok(())
}

#[tauri::command]
pub async fn stop_terminals(webview: Webview, app: App<'_>) -> Result<()> {
    only(Page::Main, &webview)?;
    app.stop_terminals().await
}

#[tauri::command]
pub fn dismiss(webview: Webview, app: App<'_>, id: String) -> Result<()> {
    only(Page::Main, &webview)?;
    app.dismiss(&id)
}

#[tauri::command]
pub fn watched(webview: Webview, app: App<'_>) -> Result<String> {
    only(Page::Main, &webview)?;
    Ok(app.watched())
}

#[tauri::command]
pub async fn devices(webview: Webview, app: App<'_>) -> Result<Vec<DeviceInfo>> {
    only(Page::Main, &webview)?;
    app.list_devices().await
}

#[tauri::command]
pub async fn online(webview: Webview, app: App<'_>) -> Result<Vec<String>> {
    only(Page::Main, &webview)?;
    app.online().await
}

#[tauri::command]
pub async fn look(webview: Webview, app: App<'_>, device: String) -> Result<View> {
    only(Page::Main, &webview)?;
    app.look(&device).await
}

#[tauri::command]
pub async fn deny(
    webview: Webview,
    app: App<'_>,
    device: String,
    permission: Permission,
) -> Result<()> {
    only(Page::Main, &webview)?;
    app.deny(&device, permission).await
}

#[tauri::command]
pub async fn deny_unattended(webview: Webview, app: App<'_>, device: String) -> Result<()> {
    only(Page::Main, &webview)?;
    app.deny_unattended(&device).await
}

// These open a question. `false` means that nothing was changed.

#[tauri::command]
pub async fn ask_permissions(
    webview: Webview,
    app: App<'_>,
    device: String,
    wanted: Vec<Permission>,
) -> Result<bool> {
    only(Page::Main, &webview)?;
    app.ask_permissions(&device, wanted).await
}

/// Asks first. Then what is copied here goes to that device, and the other way
/// round, if somebody turned it on there too.
#[tauri::command]
pub async fn ask_shared_clipboard(webview: Webview, app: App<'_>, device: String) -> Result<bool> {
    only(Page::Main, &webview)?;
    #[cfg(target_os = "android")]
    let _nothing_old = pages::forget_copied(webview.app_handle());
    app.ask_shared_clipboard(&device).await
}

#[tauri::command]
pub async fn deny_shared_clipboard(webview: Webview, app: App<'_>, device: String) -> Result<()> {
    only(Page::Main, &webview)?;
    app.stop_sharing_clipboard(&device).await
}

/// Android: asks first. Then that computer gets the notifications of this phone,
/// once it allows that too.
#[tauri::command]
pub async fn ask_notifications(webview: Webview, app: App<'_>, device: String) -> Result<bool> {
    only(Page::Main, &webview)?;
    if !cfg!(target_os = "android") {
        return Err(Error::new(Code::Other, "this is only for phones"));
    }
    app.ask_notifications(&device).await
}

#[tauri::command]
pub async fn deny_notifications(webview: Webview, app: App<'_>, device: String) -> Result<()> {
    only(Page::Main, &webview)?;
    app.stop_notifications(&device).await
}

/// Whether Android lets Punch read notifications. Only a person can change that,
/// in its settings.
#[tauri::command]
pub async fn may_read_notifications(webview: Webview) -> Result<bool> {
    only(Page::Main, &webview)?;
    pages::may_read_notifications().await
}

#[tauri::command]
pub async fn open_notifications(webview: Webview) -> Result<()> {
    only(Page::Main, &webview)?;
    pages::open_notifications().await
}

/// Makes a phone ring that allows it.
#[tauri::command]
pub async fn ring(webview: Webview, app: App<'_>, device: String) -> Result<()> {
    only(Page::Main, &webview)?;
    app.ring(&device).await
}

/// Sends text that another app shared. The page only knows that it is there, and
/// where a link leads.
#[tauri::command]
pub async fn send_offered(
    webview: Webview,
    app: App<'_>,
    id: String,
    device: String,
) -> Result<String> {
    only(Page::Main, &webview)?;
    app.send_offered(&id, &device).await
}

#[tauri::command]
pub fn forget_offered(webview: Webview, app: App<'_>, id: String) -> Result<()> {
    only(Page::Main, &webview)?;
    app.forget_offered(&id);
    Ok(())
}

/// The window came to the front. Only then does Android let an app see what was
/// copied. A computer notices it by itself.
#[tauri::command]
pub async fn share_copied(webview: Webview, handle: AppHandle) -> Result<()> {
    only(Page::Main, &webview)?;
    #[cfg(target_os = "android")]
    pages::share_copied(&handle).await?;
    #[cfg(not(target_os = "android"))]
    let _ = handle;
    Ok(())
}

/// Asks first. Then pictures and the like of that device are saved without a
/// question for each of them.
#[tauri::command]
pub async fn ask_unasked_files(webview: Webview, app: App<'_>, device: String) -> Result<bool> {
    only(Page::Main, &webview)?;
    app.ask_unasked_files(&device).await
}

#[tauri::command]
pub async fn deny_unasked_files(webview: Webview, app: App<'_>, device: String) -> Result<()> {
    only(Page::Main, &webview)?;
    app.deny_unasked_files(&device).await
}

#[tauri::command]
pub async fn ask_unattended(
    webview: Webview,
    app: App<'_>,
    device: String,
    hours: u32,
) -> Result<bool> {
    only(Page::Main, &webview)?;
    app.ask_unattended(&device, hours).await
}

#[tauri::command]
pub async fn ask_hosting(webview: Webview, app: App<'_>) -> Result<bool> {
    only(Page::Main, &webview)?;
    app.ask_hosting().await
}

#[tauri::command]
pub async fn ask_remove(webview: Webview, app: App<'_>, device: String) -> Result<bool> {
    only(Page::Main, &webview)?;
    app.ask_remove(&device).await
}

#[tauri::command]
pub async fn ask_clear_history(webview: Webview, app: App<'_>) -> Result<bool> {
    only(Page::Main, &webview)?;
    app.ask_clear_history().await
}

#[tauri::command]
pub async fn this_device(webview: Webview, app: App<'_>) -> Result<ThisDevice> {
    only(Page::Main, &webview)?;
    app.this_device().await
}

/// The tray, starting with the system, and the shortcut.
#[tauri::command]
pub async fn desktop(webview: Webview, handle: AppHandle) -> Result<Desktop> {
    only(Page::Main, &webview)?;
    pages::desktop(&handle)
}

#[tauri::command]
pub async fn set_autostart(webview: Webview, on: bool) -> Result<()> {
    only(Page::Main, &webview)?;
    pages::set_autostart(on)
}

/// Looks for a new version, and asks before it installs one.
#[tauri::command]
pub async fn update(webview: Webview, handle: AppHandle, app: App<'_>) -> Result<Updated> {
    only(Page::Main, &webview)?;
    pages::update(&handle, &app).await
}

#[tauri::command]
pub async fn rename_device(
    webview: Webview,
    app: App<'_>,
    device: String,
    name: String,
) -> Result<()> {
    only(Page::Main, &webview)?;
    app.rename_device(&device, &name).await
}

#[tauri::command]
pub async fn set_name(webview: Webview, app: App<'_>, name: String) -> Result<()> {
    only(Page::Main, &webview)?;
    app.set_name(&name).await
}

#[tauri::command]
pub async fn set_terminal_limits(
    webview: Webview,
    app: App<'_>,
    idle_minutes: u32,
    max_minutes: u32,
) -> Result<bool> {
    only(Page::Main, &webview)?;
    app.set_terminal_limits(idle_minutes, max_minutes).await
}

#[tauri::command]
pub async fn stop_hosting(webview: Webview, app: App<'_>) -> Result<()> {
    only(Page::Main, &webview)?;
    app.stop_hosting().await
}

#[tauri::command]
pub async fn services(webview: Webview, app: App<'_>) -> Result<Vec<Service>> {
    only(Page::Main, &webview)?;
    app.services().await
}

#[tauri::command]
pub async fn history(webview: Webview, app: App<'_>) -> Result<Vec<Past>> {
    only(Page::Main, &webview)?;
    app.history().await
}

#[tauri::command]
pub async fn check_network(webview: Webview, app: App<'_>) -> Result<NetworkCheck> {
    only(Page::Main, &webview)?;
    app.check_network().await
}

#[derive(Serialize)]
pub struct ShownSettings {
    #[serde(flatten)]
    settings: Settings,
    /// Where received files go now.
    saved_in: String,
}

#[tauri::command]
pub fn settings(webview: Webview, app: App<'_>) -> Result<ShownSettings> {
    only(Page::Main, &webview)?;
    Ok(ShownSettings {
        settings: app.settings(),
        saved_in: app.saved_in(),
    })
}

#[tauri::command]
pub async fn change_settings(webview: Webview, app: App<'_>, change: Change) -> Result<bool> {
    only(Page::Main, &webview)?;
    app.change_settings(change).await
}

/// Phones only: lets the finger feel something, if the person wants that there.
#[tauri::command]
pub async fn feel(webview: Webview, app: App<'_>, part: HapticPart, what: Feel) -> Result<()> {
    only(Page::Main, &webview)?;
    pages::feel(&app, part, what).await
}

// ─── The page of a question ──────────────────────────────────────────────────
// Android has none. It asks with native dialogs, see `android.rs`.

/// The question that this window was opened for.
#[tauri::command]
pub fn question(webview: Webview, app: App<'_>) -> Result<Sheet> {
    only(Page::Question, &webview)?;
    Ok(app.question(pages::question_of(&webview)?)?.sheet())
}

#[tauri::command]
pub fn answer(webview: Webview, app: App<'_>, reply: Reply) -> Result<()> {
    only(Page::Question, &webview)?;
    let id = pages::question_of(&webview)?;
    app.answer(id, app.question(id)?.answer(&reply)?)
}

// ─── The sign ────────────────────────────────────────────────────────────────

/// `height` is what the text needs. The window becomes that high.
#[tauri::command]
pub async fn sign_read(webview: Webview, handle: AppHandle, height: f64) -> Result<Sign> {
    only(Page::Sign, &webview)?;
    pages::sign_read(&handle, height)
}

/// Shows what is done on this computer, in the main window.
#[tauri::command]
pub async fn sign_open(webview: Webview, handle: AppHandle) -> Result<()> {
    only(Page::Sign, &webview)?;
    pages::sign_open(&handle)
}

#[tauri::command]
pub async fn sign_stop(webview: Webview, app: App<'_>) -> Result<()> {
    only(Page::Sign, &webview)?;
    app.stop_terminals().await
}

// ─── The screen of this phone on a TV ────────────────────────────────────────

/// Takes some seconds. Only looks.
#[tauri::command]
pub async fn find_tvs(webview: Webview, app: App<'_>) -> Result<Vec<punch_app::tv::Found>> {
    only(Page::Main, &webview)?;
    Ok(app.find_tvs().await)
}

/// Phones only. Asks here, and then Android does.
#[tauri::command]
pub async fn show_on_tv(webview: Webview, app: App<'_>, id: String) -> Result<String> {
    only(Page::Main, &webview)?;
    app.show_on_tv(&id)
}

// ─── The window that shows this computer on a TV ─────────────────────────────
// What goes in and out is what `punch-tv` has, which phones do not.

#[tauri::command]
pub async fn open_tv(webview: Webview, handle: AppHandle) -> Result<()> {
    only(Page::Main, &webview)?;
    pages::open_tv(&handle).await
}

#[tauri::command]
pub async fn tv_find(webview: Webview, handle: AppHandle) -> Result<Value> {
    only(Page::Tv, &webview)?;
    pages::tv_find(&handle).await
}

#[tauri::command]
pub async fn tv_connect(webview: Webview, handle: AppHandle, id: String) -> Result<bool> {
    only(Page::Tv, &webview)?;
    pages::tv_connect(&handle, &id).await
}

/// `sure` if the person wants it although this may not be a TV.
#[tauri::command]
pub async fn tv_start(
    webview: Webview,
    handle: AppHandle,
    offer: Value,
    sure: bool,
) -> Result<Value> {
    only(Page::Tv, &webview)?;
    pages::tv_start(&handle, offer, sure).await
}

#[tauri::command]
pub async fn tv_add(
    webview: Webview,
    handle: AppHandle,
    request: tauri::ipc::Request<'_>,
) -> Result<Value> {
    only(Page::Tv, &webview)?;
    match request.body() {
        tauri::ipc::InvokeBody::Raw(pieces) => pages::tv_add(&handle, pieces).await,
        _ => Err(pages::other("these are no pictures")),
    }
}

#[tauri::command]
pub fn tv_stop(webview: Webview, handle: AppHandle) -> Result<()> {
    only(Page::Tv, &webview)?;
    pages::tv_stop(&handle)
}

// ─── The window with the screen of a phone ───────────────────────────────────

#[tauri::command]
pub async fn open_phone(webview: Webview, handle: AppHandle, device: String) -> Result<()> {
    only(Page::Main, &webview)?;
    pages::open_phone(&handle, &device).await
}

/// Android only: opens the settings where Punch may be allowed to touch the screen.
#[tauri::command]
pub async fn open_fingers(webview: Webview) -> Result<()> {
    only(Page::Main, &webview)?;
    pages::open_fingers().await
}

#[tauri::command]
pub async fn phone_start(
    webview: Webview,
    handle: AppHandle,
    app: App<'_>,
    session: Channel<Box<Session>>,
    pictures: Channel<tauri::ipc::InvokeResponseBody>,
) -> Result<Peer> {
    only(Page::Phone, &webview)?;
    let events = app.subscribe();
    let (id, peer) = pages::phone_start(&handle, pictures).await?;
    let told = move |it| session.send(it).is_ok();
    follow(app.inner().clone(), id, events, told);
    Ok(peer)
}

/// The page has drawn a picture.
#[tauri::command]
pub fn phone_seen(webview: Webview, handle: AppHandle) -> Result<()> {
    only(Page::Phone, &webview)?;
    pages::phone_seen(&handle)
}

/// The page cannot go on without a whole picture.
#[tauri::command]
pub fn phone_whole(webview: Webview, handle: AppHandle) -> Result<()> {
    only(Page::Phone, &webview)?;
    pages::phone_whole(&handle)
}

#[tauri::command]
pub fn phone_act(webview: Webview, handle: AppHandle, input: Input) -> Result<()> {
    only(Page::Phone, &webview)?;
    pages::phone_act(&handle, input)
}

// ─── The page of a terminal ──────────────────────────────────────────────────
// It cannot say which device or session: that belongs to the window. The ticket
// is in the address of the page, see `pages::Terminals`.

#[derive(Clone, Serialize)]
#[serde(tag = "is", rename_all = "snake_case")]
pub enum FromTerminal {
    /// To show, in this order. Tell [`terminal_shown`] once it is on the screen.
    Output {
        text: String,
    },
    Session {
        session: Box<Session>,
    },
}

/// Tells a page about its session until that is over or the page is gone.
fn follow(
    app: punch_app::App,
    id: String,
    mut events: broadcast::Receiver<Event>,
    tell: impl Fn(Box<Session>) -> bool + Send + 'static,
) {
    use broadcast::error::RecvError;
    tauri::async_runtime::spawn(async move {
        loop {
            let Ok(session) = app.session(&id) else {
                return;
            };
            let over = session.state.is_over();
            if !tell(Box::new(session)) || over {
                return;
            }
            // Until something about this session changes.
            loop {
                match events.recv().await {
                    Ok(Event::Session { session }) if session.id == id => break,
                    Err(RecvError::Lagged(_)) => break,
                    Err(RecvError::Closed) => return,
                    Ok(_) => {}
                }
            }
        }
    });
}

#[tauri::command]
pub async fn terminal_start(
    webview: Webview,
    app: App<'_>,
    terminals: State<'_, pages::Terminals>,
    ticket: String,
    columns: u16,
    rows: u16,
    channel: Channel<FromTerminal>,
) -> Result<Peer> {
    only(Page::Terminal, &webview)?;
    let device = terminals.start(webview.label(), Page::Terminal, &ticket)?;
    let events = app.subscribe();
    let screen = channel.clone();
    let screen: Screen = Box::new(move |text| {
        let _ = screen.send(FromTerminal::Output { text });
    });
    let id = app.open_terminal(&device.id, columns, rows, screen).await?;
    if !terminals.opened(webview.label(), &ticket, &id) {
        app.stop(&id).await?;
    }
    let told = move |session| channel.send(FromTerminal::Session { session }).is_ok();
    follow(app.inner().clone(), id, events, told);
    Ok(device)
}

#[tauri::command]
pub fn terminal_type(
    webview: Webview,
    app: App<'_>,
    terminals: State<'_, pages::Terminals>,
    ticket: String,
    keys: String,
) -> Result<()> {
    only(Page::Terminal, &webview)?;
    app.type_keys(&terminals.session(webview.label(), &ticket)?, &keys)
}

#[tauri::command]
pub fn terminal_resize(
    webview: Webview,
    app: App<'_>,
    terminals: State<'_, pages::Terminals>,
    ticket: String,
    columns: u16,
    rows: u16,
) -> Result<()> {
    only(Page::Terminal, &webview)?;
    app.resize(&terminals.session(webview.label(), &ticket)?, columns, rows)
}

#[tauri::command]
pub fn terminal_shown(
    webview: Webview,
    app: App<'_>,
    terminals: State<'_, pages::Terminals>,
    ticket: String,
    bytes: usize,
) -> Result<()> {
    only(Page::Terminal, &webview)?;
    app.shown(&terminals.session(webview.label(), &ticket)?, bytes);
    Ok(())
}

/// The same as [`relay_once`] for this terminal. Tells the page that has to take
/// the place of this one, because each page starts only one terminal.
#[tauri::command]
pub async fn terminal_relay(
    webview: Webview,
    app: App<'_>,
    terminals: State<'_, pages::Terminals>,
    ticket: String,
) -> Result<Option<String>> {
    only(Page::Terminal, &webview)?;
    relay_again(webview.label(), &app, &terminals, &ticket).await
}

async fn relay_again(
    label: &str,
    app: &punch_app::App,
    terminals: &pages::Terminals,
    ticket: &str,
) -> Result<Option<String>> {
    let session = terminals.session(label, ticket)?;
    let device = app.session(&session)?.peer;
    let device = device.ok_or_else(|| pages::other("this has no device"))?;
    if app.relay_once(&session).await?.is_none() {
        return Ok(None);
    }
    // The question may have been open for a while.
    terminals.expect_again(label, ticket, device).map(Some)
}

/// Ends the terminal, closes its page, and goes back to the main one.
#[tauri::command]
pub async fn terminal_close(webview: Webview, handle: AppHandle) -> Result<()> {
    only(Page::Terminal, &webview)?;
    pages::close_terminal(&handle, &webview).await
}

// ─── The page for the pointer of a computer ──────────────────────────────────
// Like that of a terminal, and as dangerous: it can do there whatever a person
// can.

#[tauri::command]
pub async fn pointer_start(
    webview: Webview,
    app: App<'_>,
    terminals: State<'_, pages::Terminals>,
    ticket: String,
    channel: Channel<Box<Session>>,
) -> Result<Peer> {
    only(Page::Pointer, &webview)?;
    let device = terminals.start(webview.label(), Page::Pointer, &ticket)?;
    let events = app.subscribe();
    let id = app.open_pointer(&device.id).await?;
    if !terminals.opened(webview.label(), &ticket, &id) {
        app.stop(&id).await?;
    }
    let told = move |session| channel.send(session).is_ok();
    follow(app.inner().clone(), id, events, told);
    Ok(device)
}

#[tauri::command]
pub async fn pointer_act(
    webview: Webview,
    app: App<'_>,
    terminals: State<'_, pages::Terminals>,
    ticket: String,
    action: Action,
) -> Result<()> {
    only(Page::Pointer, &webview)?;
    app.act(&terminals.session(webview.label(), &ticket)?, action)
}

#[tauri::command]
pub async fn pointer_relay(
    webview: Webview,
    app: App<'_>,
    terminals: State<'_, pages::Terminals>,
    ticket: String,
) -> Result<Option<String>> {
    only(Page::Pointer, &webview)?;
    relay_again(webview.label(), &app, &terminals, &ticket).await
}

#[tauri::command]
pub async fn pointer_close(webview: Webview, handle: AppHandle) -> Result<()> {
    only(Page::Pointer, &webview)?;
    pages::close_terminal(&handle, &webview).await
}

/// Like `feel`.
#[tauri::command]
pub async fn pointer_feel(
    webview: Webview,
    app: App<'_>,
    part: HapticPart,
    what: Feel,
) -> Result<()> {
    only(Page::Pointer, &webview)?;
    pages::feel(&app, part, what).await
}

#[cfg(test)]
mod tests {
    /// A command that is not declared in the build is open to every page.
    #[test]
    fn every_command_is_declared_checked_and_given_to_one_page() {
        // Git may check it out with the line ends of Windows.
        let source = include_str!("commands.rs").replace("\r\n", "\n");
        let declared: &[&str] = &include!("commands.in");
        let registered = include_str!("lib.rs");
        let mut written = vec![];
        for part in source.split("#[tauri::command]\n").skip(1) {
            let start = part.find("fn ").unwrap() + 3;
            let name = &part[start..start + part[start..].find('(').unwrap()];
            let body = part.find("{\n    only(Page::");
            assert!(body.is_some_and(|it| it < 600), "{name} does not check");
            let page = format!("{{\n    only(Page::{:?}, ", super::Page::for_command(name));
            assert!(part.contains(&page), "{name} is not for this page");
            assert!(registered.contains(&format!("commands::{name},")), "{name}");
            written.push(name);
        }
        let mut sorted = declared.to_vec();
        sorted.sort_unstable();
        written.sort_unstable();
        assert_eq!(written, sorted);

        let capabilities = [
            ("main", include_str!("../capabilities/main.json")),
            ("question", include_str!("../capabilities/question.json")),
            ("sign", include_str!("../capabilities/sign.json")),
            ("terminal", include_str!("../capabilities/terminal.json")),
            ("pointer", include_str!("../capabilities/pointer.json")),
            ("tv", include_str!("../capabilities/tv.json")),
            ("phone", include_str!("../capabilities/phone.json")),
        ];
        for name in declared {
            let allowed = format!("\"allow-{}\"", name.replace('_', "-"));
            let pages = capabilities.iter().filter(|it| it.1.contains(&allowed));
            let pages: Vec<_> = pages.map(|it| it.0).collect();
            let expected = match *name {
                "answer" | "question" => "question",
                it if it.starts_with("sign_") => "sign",
                it if it.starts_with("terminal_") => "terminal",
                it if it.starts_with("tv_") => "tv",
                it if it.starts_with("phone_") => "phone",
                it if it.starts_with("pointer_") => "pointer",
                _ => "main",
            };
            assert_eq!(pages, [expected], "{name}");
        }
    }
}
