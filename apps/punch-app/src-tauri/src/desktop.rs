//! Windows, macOS and Linux: windows, system dialogs, tray and the shortcut
//! that ends every terminal.

mod autostart;
mod clipboard;
mod copied;
mod hands;
mod notified;
mod seen;
#[cfg(target_os = "macos")]
mod service;
mod sign;
mod tray;
mod phone;
mod tv;
mod updates;

use crate::pages::{self, Desktop, Shortcut, Sign, Terminals, MAIN};
use punch_app::*;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;
use tauri::{
    AppHandle, DragDropEvent, Manager, UserAttentionType, Webview, WebviewUrl,
    WebviewWindowBuilder, Window, WindowEvent, Wry,
};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};
use tauri_plugin_opener::OpenerExt;

/// Ends every terminal of this computer, while there is one.
const KILL: &str = "Ctrl+Alt+K";
/// Sends the clipboard to the device chosen for that. Only while there is one.
/// Not Ctrl+Alt+V, which types a letter on some keyboards.
const CLIPBOARD: &str = "Ctrl+Alt+Shift+V";
/// The files after it are for sending. The menu of the file manager uses it.
const SEND: &str = "--send";
/// Comes last, after an update. What comes before it was for the old one.
const UPDATED: &str = "--updated";

/// Whether [`KILL`] and [`CLIPBOARD`] work, as far as anybody could find out.
struct Keys {
    kill: Mutex<Shortcut>,
    clipboard: Mutex<Shortcut>,
    /// Two that take the same shortcut at once would each think that another
    /// program has it.
    taking: Mutex<()>,
}

pub fn plugins(builder: tauri::Builder<Wry>) -> tauri::Builder<Wry> {
    let shortcut =
        tauri_plugin_global_shortcut::Builder::new().with_handler(|handle, keys, event| {
            if event.state() != ShortcutState::Pressed {
                return;
            }
            match CLIPBOARD.parse::<tauri_plugin_global_shortcut::Shortcut>() {
                Ok(clipboard) if clipboard == *keys => clipboard::pressed(handle),
                _ => stop_terminals(handle),
            }
        });
    // Has to be the first one.
    let builder = match may_run_twice() {
        true => builder,
        false => builder.plugin(tauri_plugin_single_instance::init(
            |handle, args, folder| {
                let args: Vec<_> = args.into_iter().map(OsString::from).collect();
                started(handle, &args, Path::new(&folder));
            },
        )),
    };
    builder
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(shortcut.build())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .on_window_event(on_window_event)
}

pub fn options(_: &tauri::App) -> anyhow::Result<Options> {
    let downloads = dirs::download_dir().or_else(dirs::home_dir);
    Ok(Options {
        downloads: downloads.unwrap_or_else(|| PathBuf::from(".")),
        clipboard: Some(std::sync::Arc::new(clipboard::put)),
        control: hands::take(),
        notify: Some(std::sync::Arc::new(notified::show)),
        open_link: Some(std::sync::Arc::new(|link: &str| {
            Ok(tauri_plugin_opener::open_url(link, None::<&str>)?)
        })),
        ..Options::default()
    })
}

pub fn open(handle: &AppHandle) -> anyhow::Result<()> {
    handle.manage(updates::Newer::default());
    handle.manage(tv::Tvs::default());
    handle.manage(phone::Phone::default());
    handle.manage(Keys {
        kill: Mutex::new(Shortcut::Works),
        clipboard: Mutex::new(Shortcut::Works),
        taking: Mutex::new(()),
    });
    // Some Linux desktops have no place for it.
    let tray = tray::build(handle);
    let tray = tray.inspect_err(|error| tracing::warn!("no tray icon: {error}"));
    // Not `args`, which ends the program if a file has a name that is not text.
    let args: Vec<_> = std::env::args_os().collect();
    let hidden = is_hidden(&args);
    let main = window(handle, MAIN, "index.html")
        .title("Punch")
        .inner_size(1120.0, 740.0)
        .min_inner_size(480.0, 400.0)
        .visible(!hidden)
        .build()?;
    if hidden && !tray::is_sure(handle) {
        main.minimize()?;
    }
    offer(
        handle,
        files(&args, &std::env::current_dir().unwrap_or_default()),
    );
    #[cfg(target_os = "macos")]
    service::offer(handle);

    let (handle, app) = (handle.clone(), app(handle));
    tauri::async_runtime::spawn(updates::watch(handle.clone(), app.clone()));
    tauri::async_runtime::spawn(copied::watch(app.clone()));
    tauri::async_runtime::spawn(watch(handle, app, tray.ok()));
    Ok(())
}

/// Only when the system started it. Not if there are files to send.
fn is_hidden(args: &[OsString]) -> bool {
    args.get(1).is_some_and(|it| it == autostart::HIDDEN) && !is_updated(args)
}

fn is_updated(args: &[OsString]) -> bool {
    args.last().is_some_and(|it| it == UPDATED)
}

/// Punch was started again, while this one runs.
fn started(handle: &AppHandle, args: &[OsString], folder: &Path) {
    if handle.try_state::<App>().is_none() {
        // This one is not that far yet.
        return;
    }
    if !is_hidden(args) {
        show(handle);
    }
    offer(handle, files(args, folder));
}

/// Everything after [`SEND`], as a file of the folder where it was typed.
fn files(args: &[OsString], folder: &Path) -> Vec<PathBuf> {
    match args.get(1) {
        Some(first) if first == SEND && !is_updated(args) => {
            args[2..].iter().map(|it| folder.join(it)).collect()
        }
        _ => vec![],
    }
}

/// The person still chooses who gets them, and nothing is sent before that.
fn offer(handle: &AppHandle, files: Vec<PathBuf>) {
    let app = app(handle);
    if !files.is_empty() {
        tauri::async_runtime::spawn(async move { app.offer(pick(&app, files).await) });
    }
}

/// A window that shows nothing but pages of this app.
fn window<'a>(
    handle: &'a AppHandle,
    label: &str,
    page: &str,
) -> WebviewWindowBuilder<'a, Wry, AppHandle> {
    let window = WebviewWindowBuilder::new(handle, label, WebviewUrl::App(page.into()))
        .on_navigation(pages::is_own);
    #[cfg(all(windows, debug_assertions))]
    let window = for_tests(window);
    window
}

/// Two of them talk to each other in `test/pair.ts`. Never in a release.
fn may_run_twice() -> bool {
    cfg!(debug_assertions) && std::env::var_os("PUNCH_TEST_TWICE").is_some()
}

/// Lets `test/drive.ts` in. Never part of a release. The variables of WebView2
/// itself do not count when the app runs as Administrator, as on CI.
#[cfg(all(windows, debug_assertions))]
fn for_tests(
    window: WebviewWindowBuilder<'_, Wry, AppHandle>,
) -> WebviewWindowBuilder<'_, Wry, AppHandle> {
    let (port, folder) = ("PUNCH_TEST_PORT", "PUNCH_TEST_WEBVIEW");
    let (Ok(port), Some(folder)) = (std::env::var(port), std::env::var_os(folder)) else {
        return window;
    };
    // Such as which window is captured, where nobody can choose.
    let more = std::env::var("PUNCH_TEST_ARGUMENTS").unwrap_or_default();
    window
        .additional_browser_args(&format!("--remote-debugging-port={port} {more}"))
        .data_directory(folder.into())
}

fn app(handle: &AppHandle) -> App {
    handle.state::<App>().inner().clone()
}

fn controls_this_computer(session: &Session) -> bool {
    matches!(session.kind, Kind::HostedTerminal | Kind::HostedPointer)
        && session.state == State::Running
}

fn stop_terminals(handle: &AppHandle) {
    let app = app(handle);
    tauri::async_runtime::spawn(async move {
        if let Err(error) = app.stop_terminals().await {
            tracing::error!("the terminals could not be stopped: {error}");
        }
    });
}

/// Shows the main window, and a part of it that the menu of the tray names.
fn lead(handle: &AppHandle, place: &'static str) {
    show(handle);
    if let Some(window) = handle.get_webview_window(MAIN) {
        let event = format!("new CustomEvent('punch-go', {{ detail: '{place}' }})");
        let _ = window.eval(format!("window.dispatchEvent({event})"));
    }
}

pub fn show(handle: &AppHandle) {
    if let Some(window) = handle.get_webview_window(MAIN) {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

/// Asks first if something would stop.
fn quit_app(handle: &AppHandle) {
    if !app(handle).is_busy() {
        return handle.exit(0);
    }
    let handle = handle.clone();
    let (quit, stay) = ("Quit and stop", "Keep running");
    handle
        .dialog()
        .message("Everything that is running stops if you quit.")
        .title("Something is still running")
        .kind(MessageDialogKind::Warning)
        .buttons(MessageDialogButtons::OkCancelCustom(
            quit.into(),
            stay.into(),
        ))
        .show({
            let handle = handle.clone();
            move |quit| {
                if quit {
                    tauri::async_runtime::spawn(async move {
                        app(&handle).stop_all().await;
                        handle.exit(0);
                    });
                }
            }
        });
}

fn on_window_event(window: &Window, event: &WindowEvent) {
    let (handle, label) = (window.app_handle(), window.label());
    let app = app(handle);
    match event {
        WindowEvent::CloseRequested { api, .. } if label == MAIN => {
            api.prevent_close();
            match app.settings().keep_running {
                true if tray::is_sure(handle) => drop(window.hide()),
                true => drop(window.minimize()),
                false => quit_app(handle),
            }
        }
        WindowEvent::CloseRequested { api, .. } if sign::is(label) => api.prevent_close(),
        WindowEvent::Destroyed => {
            if let Some(id) = label.strip_prefix("question-") {
                // Closing it means no. It is gone already if it was answered.
                let _ = app.answer(id, Answer::default());
            } else {
                tv::closed(handle, label);
                phone::closed(handle, label);
                handle.state::<Terminals>().end(label, &app);
            }
        }
        WindowEvent::DragDrop(event) if label == MAIN => match event {
            DragDropEvent::Enter { .. } => app.dragging(true),
            DragDropEvent::Leave => app.dragging(false),
            DragDropEvent::Drop { paths, .. } => {
                app.dragging(false);
                let paths = paths.clone();
                tauri::async_runtime::spawn(async move { app.offer(pick(&app, paths).await) });
            }
            _ => {}
        },
        _ => {}
    }
}

async fn pick(app: &App, paths: Vec<PathBuf>) -> Vec<Result<Picked>> {
    let mut picked = vec![];
    for path in paths {
        picked.push(app.pick_path(path).await);
    }
    picked
}

/// Opens a window for every question. While somebody controls this computer, it
/// also has the shortcut and shows the sign.
async fn watch(handle: AppHandle, app: App, mut tray: Option<tray::Shown>) {
    use tokio::sync::broadcast::error::RecvError;
    let mut events = app.subscribe();
    // Whether the main window is in front changes without an event of the app.
    let mut tick = tokio::time::interval(Duration::from_millis(500));
    // It only runs now and then, and must not make up for the hours between.
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    // Once at the start, so that the settings can say that it is taken.
    arm(&handle, true);
    let mut armed = true;
    take_clipboard_key(&handle);
    loop {
        let sessions = app.overview().sessions;
        let controlled = sessions.iter().any(controls_this_computer);
        // Also again and again: the other program may have ended.
        if controlled != armed || (controlled && shortcut(&handle) == Shortcut::Taken) {
            arm(&handle, controlled);
            armed = controlled;
        }
        sign::update(&handle, controlled);
        if let Some(Err(error)) = tray.as_mut().map(|it| it.update(&handle, &sessions)) {
            tracing::warn!("the tray icon could not be changed: {error}");
        }
        let event = tokio::select! {
            event = events.recv() => event,
            _ = tick.tick(), if controlled => continue,
        };
        match event {
            Ok(Event::Question { question }) => ask(&handle, &app, &question.id),
            // Its device may have been removed.
            Ok(Event::Settings) => take_clipboard_key(&handle),
            Ok(Event::QuestionClosed { id }) => {
                if let Some(window) = handle.get_webview_window(&format!("question-{id}")) {
                    let _ = window.destroy();
                }
            }
            Err(RecvError::Lagged(_)) => {
                let open = app.overview().questions;
                for (label, window) in handle.webview_windows() {
                    let id = label.strip_prefix("question-");
                    if id.is_some_and(|id| open.iter().all(|it| it.id != id)) {
                        let _ = window.destroy();
                    }
                }
                for question in open {
                    ask(&handle, &app, &question.id);
                }
            }
            Err(RecvError::Closed) => return,
            Ok(_) => {}
        }
    }
}

/// Wayland has no shortcuts for programs in the background. Asking for one
/// seems to work there, but only windows of X11 programs would notice it.
fn has_shortcuts() -> bool {
    !is_wayland()
}

fn is_wayland() -> bool {
    let is_set = |name| std::env::var_os(name).is_some_and(|it| !it.is_empty());
    cfg!(target_os = "linux") && is_set("WAYLAND_DISPLAY")
}

type Which = fn(&Keys) -> &Mutex<Shortcut>;

fn arm(handle: &AppHandle, on: bool) {
    take_keys(handle, KILL, on, |it| &it.kill);
}

/// Takes a shortcut, or gives it back.
fn take_keys(handle: &AppHandle, wanted: &str, on: bool, which: Which) {
    let keys = handle.state::<Keys>();
    let _one = keys.taking.lock().unwrap_or_else(PoisonError::into_inner);
    let shortcuts = handle.global_shortcut();
    let has = shortcuts.is_registered(wanted);
    if !on {
        if has {
            let _ = shortcuts.unregister(wanted);
        }
        return;
    }
    let now = match has_shortcuts() {
        false => Shortcut::Unsupported,
        true if has => Shortcut::Works,
        true => match shortcuts.register(wanted) {
            Ok(()) => Shortcut::Works,
            Err(_) => Shortcut::Taken,
        },
    };
    *lock(which(&keys)) = now;
}

fn lock(now: &Mutex<Shortcut>) -> std::sync::MutexGuard<'_, Shortcut> {
    now.lock().unwrap_or_else(PoisonError::into_inner)
}

fn shortcut(handle: &AppHandle) -> Shortcut {
    *lock(&handle.state::<Keys>().kill)
}

pub async fn set_clipboard_key(handle: &AppHandle, device: Option<String>) -> Result<bool> {
    let changed = app(handle).set_clipboard_to(device).await?;
    take_clipboard_key(handle);
    Ok(changed)
}

fn take_clipboard_key(handle: &AppHandle) {
    let on = app(handle).settings().clipboard_to.is_some();
    take_keys(handle, CLIPBOARD, on, |it| &it.clipboard);
}

pub async fn send_clipboard(handle: &AppHandle, device: &str) -> Result<String> {
    // Nothing leaves the clipboard while somebody does something else.
    let main = handle.get_webview_window(MAIN);
    if !may_run_twice() && !main.is_some_and(|it| it.is_focused().unwrap_or_default()) {
        let message = "the clipboard is only sent while Punch is in front";
        return Err(Error::new(Code::NotAllowed, message));
    }
    clipboard::send(handle, device).await
}

pub fn desktop(handle: &AppHandle) -> Result<Desktop> {
    Ok(Desktop {
        tray: tray::is_sure(handle),
        autostart: autostart::is_on(),
        shortcut: shortcut(handle),
        updates: updates::state(handle),
        newer: updates::newer(handle),
        clipboard_to: app(handle).settings().clipboard_to,
        shares_copied: copied::WORKS,
        clipboard_shortcut: *lock(&handle.state::<Keys>().clipboard),
    })
}

pub use phone::{open_phone, phone_act, phone_seen, phone_start, phone_whole};
pub use tv::{open_tv, tv_add, tv_connect, tv_find, tv_start, tv_stop};
pub use updates::update;

pub fn set_autostart(on: bool) -> Result<()> {
    autostart::set(on).map_err(pages::other)
}

pub fn sign_read(handle: &AppHandle, height: f64) -> Result<Sign> {
    Ok(sign::read(handle, height))
}

pub fn sign_open(handle: &AppHandle) -> Result<()> {
    lead(handle, "watch");
    Ok(())
}

fn ask(handle: &AppHandle, app: &App, id: &str) {
    let label = format!("question-{id}");
    if handle.get_webview_window(&label).is_some() {
        return;
    }
    let opened = window(handle, &label, "question.html")
        .title("Punch asks you")
        .inner_size(560.0, 640.0)
        .min_inner_size(400.0, 360.0)
        .always_on_top(true)
        .visible_on_all_workspaces(true)
        .maximizable(false)
        // Nothing would say that it still waits.
        .minimizable(false)
        .center()
        .build();
    match opened {
        // Windows does not let a program in the background take the focus.
        Ok(window) => {
            seen::above_everything(&window);
            drop(window.request_user_attention(Some(UserAttentionType::Critical)));
        }
        Err(error) => {
            tracing::error!("the question could not be shown: {error}");
            let _ = app.answer(id, Answer::default());
        }
    }
}

/// The number of the question that a window is for.
pub fn question_of(webview: &Webview) -> Result<&str> {
    let id = webview.label().strip_prefix("question-");
    id.ok_or_else(|| Error::new(Code::Unknown, "this is not a question"))
}

pub async fn open_terminal(handle: &AppHandle, device: &str) -> Result<()> {
    let device = pages::device(&app(handle), device).await?;
    static NUMBER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let number = NUMBER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let label = format!("terminal-{number}");
    let title = format!("{} - Punch", punch_core::safety::visible(&device.name));
    let terminals = handle.state::<Terminals>();
    let page = terminals.expect(&label, pages::Page::Terminal, device);
    let opened = window(handle, &label, &page)
        .title(title)
        .inner_size(900.0, 600.0)
        .min_inner_size(400.0, 240.0)
        .build();
    opened.map(drop).map_err(|error| {
        terminals.end(&label, &app(handle));
        pages::other(error)
    })
}

/// Its end is noticed in [`on_window_event`].
pub async fn close_terminal(_: &AppHandle, webview: &Webview) -> Result<()> {
    webview.window().destroy().map_err(pages::other)
}

pub async fn choose_files(handle: &AppHandle) -> Result<Vec<Picked>> {
    let dialog = handle.dialog().file().set_title("Choose files to send");
    let dialog = match handle.get_webview_window(MAIN) {
        Some(window) => dialog.set_parent(&window),
        None => dialog,
    };
    let chosen = tokio::task::spawn_blocking(move || dialog.blocking_pick_files()).await;
    let chosen = chosen.map_err(pages::other)?.unwrap_or_default();
    let paths = chosen.into_iter().filter_map(|it| it.into_path().ok());
    pick(&app(handle), paths.collect())
        .await
        .into_iter()
        .collect()
}

async fn folder_dialog(handle: &AppHandle, title: &str) -> Result<Option<PathBuf>> {
    let dialog = handle.dialog().file().set_title(title);
    let dialog = match handle.get_webview_window(MAIN) {
        Some(window) => dialog.set_parent(&window),
        None => dialog,
    };
    let chosen = tokio::task::spawn_blocking(move || dialog.blocking_pick_folder()).await;
    let chosen = chosen.map_err(pages::other)?;
    Ok(chosen.and_then(|it| it.into_path().ok()))
}

pub async fn choose_whole_folder(handle: &AppHandle) -> Result<Vec<Picked>> {
    let chosen = folder_dialog(handle, "Choose a folder to send").await?;
    let picked = pick(&app(handle), chosen.into_iter().collect()).await;
    picked.into_iter().collect()
}

pub async fn choose_folder(handle: &AppHandle) -> Result<bool> {
    let chosen = folder_dialog(handle, "Save received files in").await?;
    let Some(folder) = chosen else {
        return Ok(false);
    };
    app(handle).set_folder(folder).await?;
    Ok(true)
}

pub async fn show_saved(handle: &AppHandle, session: &str, index: usize) -> Result<()> {
    let path = app(handle)
        .saved_at(session, index)
        .filter(|it| it.exists());
    let path = path.ok_or_else(|| Error::new(Code::Unknown, "this file is not there any more"))?;
    let shown = handle.opener().reveal_item_in_dir(path);
    shown.map_err(pages::other)
}

pub async fn open_local(handle: &AppHandle, address: &str) -> Result<()> {
    let opened = handle.opener().open_url(address, None::<&str>);
    opened.map_err(pages::other)
}

/// Android has a menu for that. Here a page copies the code instead.
pub async fn share_code(_: &AppHandle, _: &str) -> Result<()> {
    Err(Error::new(Code::Other, "there is no share menu here"))
}

/// A window has a bar of its own, and no camera in it.
pub async fn edges(_: &AppHandle) -> pages::Edges {
    pages::Edges::default()
}

/// Whether using the network now may cost the person money.
pub async fn is_metered(_: &AppHandle) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_follows_the_word_is_sent() {
        let folder = Path::new("folder");
        let read = |args: &[&str]| {
            let args: Vec<_> = args.iter().map(OsString::from).collect();
            (files(&args, folder), is_hidden(&args))
        };
        assert_eq!(read(&["punch"]), (vec![], false));
        assert_eq!(read(&["punch", "--hidden"]), (vec![], true));
        let nothing = (vec![], false);
        assert_eq!(read(&["punch", "--hidden", "--updated"]), nothing);
        assert_eq!(read(&["punch", "--send", "a", "--updated"]), nothing);
        assert_eq!(read(&["punch", "a.txt"]), (vec![], false));
        assert_eq!(read(&["punch", "--send"]), (vec![], false));
        let sent = vec![folder.join("a b.txt"), folder.join("--hidden")];
        assert_eq!(
            read(&["punch", "--send", "a b.txt", "--hidden"]),
            (sent, false)
        );
    }
}
