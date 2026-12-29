//! Windows, macOS and Linux: windows, system dialogs, tray and the shortcut
//! that ends every terminal.

use crate::pages::{self, Terminals, MAIN};
use punch_app::*;
use std::path::PathBuf;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, TrayIconBuilder, TrayIconEvent};
use tauri::{
    AppHandle, DragDropEvent, Manager, Webview, WebviewUrl, WebviewWindowBuilder, Window,
    WindowEvent, Wry,
};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};
use tauri_plugin_opener::OpenerExt;

/// Ends every terminal of this computer, while there is one.
const KILL: &str = "Ctrl+Alt+K";

pub fn plugins(builder: tauri::Builder<Wry>) -> tauri::Builder<Wry> {
    let shortcut = tauri_plugin_global_shortcut::Builder::new().with_handler(|handle, _, event| {
        if event.state() == ShortcutState::Pressed {
            let app = app(handle);
            tauri::async_runtime::spawn(async move {
                if let Err(error) = app.stop_terminals().await {
                    tracing::error!("the terminals could not be stopped: {error}");
                }
            });
        }
    });
    builder
        // Has to be the first one.
        .plugin(tauri_plugin_single_instance::init(|handle, _, _| {
            show(handle);
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(shortcut.build())
        .on_window_event(on_window_event)
}

pub fn options(_: &tauri::App) -> anyhow::Result<Options> {
    let downloads = dirs::download_dir().or_else(dirs::home_dir);
    Ok(Options {
        downloads: downloads.unwrap_or_else(|| PathBuf::from(".")),
        ..Options::default()
    })
}

pub fn open(handle: &AppHandle) -> anyhow::Result<()> {
    window(handle, MAIN, "index.html")
        .title("Punch")
        .inner_size(1120.0, 740.0)
        .min_inner_size(480.0, 400.0)
        .build()?;

    let open = MenuItem::with_id(handle, "open", "Open Punch", true, None::<&str>)?;
    let end = MenuItem::with_id(handle, "end", "Stop all terminals", true, None::<&str>)?;
    let quit = MenuItem::with_id(handle, "quit", "Quit", true, None::<&str>)?;
    let mut tray = TrayIconBuilder::with_id("punch")
        .menu(&Menu::with_items(handle, &[&open, &end, &quit])?)
        .show_menu_on_left_click(false)
        .tooltip("Punch")
        .on_menu_event(|handle, event| match event.id.as_ref() {
            "open" => show(handle),
            "end" => {
                let app = app(handle);
                tauri::async_runtime::spawn(async move { app.stop_terminals().await });
            }
            "quit" => quit_app(handle),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                ..
            } = event
            {
                show(tray.app_handle());
            }
        });
    if let Some(icon) = handle.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    // Some Linux desktops have no place for it.
    if let Err(error) = tray.build(handle) {
        tracing::warn!("no tray icon: {error}");
    }

    let (handle, app) = (handle.clone(), app(handle));
    tauri::async_runtime::spawn(watch(handle, app));
    Ok(())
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
    window
        .additional_browser_args(&format!("--remote-debugging-port={port}"))
        .data_directory(folder.into())
}

fn app(handle: &AppHandle) -> App {
    handle.state::<App>().inner().clone()
}

fn show(handle: &AppHandle) {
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
            let tray = handle.tray_by_id("punch").is_some();
            match app.settings().keep_running {
                true if tray => drop(window.hide()),
                true => drop(window.minimize()),
                false => quit_app(handle),
            }
        }
        WindowEvent::Destroyed => {
            if let Some(id) = label.strip_prefix("question-") {
                // Closing it means no. It is gone already if it was answered.
                let _ = app.answer(id, Answer::default());
            } else {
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

/// Open a window for every question, and have the shortcut only while somebody
/// controls this computer.
async fn watch(handle: AppHandle, app: App) {
    use tokio::sync::broadcast::error::RecvError;
    let mut events = app.subscribe();
    let mut armed = false;
    loop {
        match events.recv().await {
            Ok(Event::Question { question }) => ask(&handle, &app, &question.id),
            Ok(Event::QuestionClosed { id }) => {
                if let Some(window) = handle.get_webview_window(&format!("question-{id}")) {
                    let _ = window.destroy();
                }
            }
            Ok(Event::Session { .. }) => {}
            Err(RecvError::Lagged(_)) => {
                for question in app.overview().questions {
                    ask(&handle, &app, &question.id);
                }
            }
            Err(RecvError::Closed) => return,
            Ok(_) => continue,
        }
        let sessions = app.overview().sessions;
        let hosting = sessions
            .iter()
            .any(|it| it.kind == Kind::HostedTerminal && it.state == State::Running);
        if hosting != armed {
            armed = hosting;
            let shortcuts = handle.global_shortcut();
            let done = match hosting {
                true => shortcuts.register(KILL),
                false => shortcuts.unregister(KILL),
            };
            if let Err(error) = done {
                tracing::warn!("{KILL} is not available: {error}");
            }
        }
    }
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
        .maximizable(false)
        .center()
        .build();
    if let Err(error) = opened {
        tracing::error!("the question could not be shown: {error}");
        let _ = app.answer(id, Answer::default());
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
    let page = terminals.expect(&label, device);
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

pub async fn choose_folder(handle: &AppHandle) -> Result<bool> {
    let dialog = handle.dialog().file().set_title("Save received files in");
    let dialog = match handle.get_webview_window(MAIN) {
        Some(window) => dialog.set_parent(&window),
        None => dialog,
    };
    let chosen = tokio::task::spawn_blocking(move || dialog.blocking_pick_folder()).await;
    let chosen = chosen
        .map_err(pages::other)?
        .and_then(|it| it.into_path().ok());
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

/// Whether using the network now may cost the person money.
pub async fn is_metered(_: &AppHandle) -> bool {
    false
}
