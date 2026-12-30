//! The desktop and Android apps of Punch. What they do is in `punch-app`; this
//! only connects it to pages, windows and the system.
//!
//! `docs/apps/APP_CONTRACT.md` says what a page can rely on.

#[cfg(target_os = "android")]
mod android;
mod commands;
#[cfg(not(target_os = "android"))]
mod desktop;
mod pages;

use punch_app::{Code, Error};
use tauri::ipc::Invoke;
use tauri::{Manager, Wry};

/// Connecting takes far more stack in a debug build than threads usually have.
const STACK: usize = 8 * 1024 * 1024;

#[cfg_attr(target_os = "android", tauri::mobile_entry_point)]
pub fn run() {
    let level = tracing_subscriber::filter::LevelFilter::WARN;
    tracing_subscriber::fmt().with_max_level(level).init();
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .thread_stack_size(STACK)
        .build()
        .expect("the app needs threads");
    tauri::async_runtime::set(runtime.handle().clone());

    let commands: Box<dyn Fn(Invoke<Wry>) -> bool + Send + Sync> =
        Box::new(tauri::generate_handler![
            commands::answer,
            commands::ask_clear_history,
            commands::ask_hosting,
            commands::ask_permissions,
            commands::ask_remove,
            commands::ask_unasked_files,
            commands::ask_unattended,
            commands::change_settings,
            commands::chat,
            commands::send_clipboard,
            commands::set_clipboard_key,
            commands::check_network,
            commands::choose_files,
            commands::choose_folder,
            commands::choose_whole_folder,
            commands::deny,
            commands::deny_unasked_files,
            commands::deny_unattended,
            commands::desktop,
            commands::devices,
            commands::dismiss,
            commands::history,
            commands::edges,
            commands::is_metered,
            commands::listen,
            commands::look,
            commands::messages,
            commands::online,
            commands::open_code,
            commands::open_port,
            commands::open_terminal,
            commands::overview,
            commands::pair,
            commands::paste_code,
            commands::question,
            commands::relay_once,
            commands::retry,
            commands::save_port,
            commands::forget_port,
            commands::open_saved,
            commands::say,
            commands::send,
            commands::services,
            commands::set_autostart,
            commands::set_name,
            commands::set_terminal_limits,
            commands::settings,
            commands::share_code,
            commands::share_port,
            commands::show_saved,
            commands::sign_open,
            commands::sign_read,
            commands::sign_stop,
            commands::stop,
            commands::stop_all,
            commands::stop_hosting,
            commands::stop_terminals,
            commands::terminal_close,
            commands::terminal_resize,
            commands::terminal_shown,
            commands::terminal_start,
            commands::terminal_type,
            commands::this_device,
            commands::unpick,
            commands::use_port,
            commands::watched,
        ]);
    let app = pages::plugins(tauri::Builder::default())
        .manage(pages::Terminals::default())
        .manage(pages::Listening::default());
    #[cfg(target_os = "android")]
    let app = app.manage(pages::Showing::default());
    let app = app
        .invoke_handler(move |invoke| {
            if pages::is_current(&invoke) {
                return commands(invoke);
            }
            let gone = "this page may not do that";
            invoke.resolver.reject(Error::new(Code::NotAllowed, gone));
            true
        })
        .setup(|app| {
            let punch = punch_app::App::new(pages::options(app)?)?;
            app.manage(punch.clone());
            pages::open(app.handle())?;
            tauri::async_runtime::spawn(async move {
                if let Err(error) = punch.start().await {
                    tracing::warn!("paired devices cannot reach this one: {error}");
                }
            });
            Ok(())
        })
        .build(tauri::generate_context!());
    match app {
        Ok(app) => app.run(|_handle, _event| {
            // A click on the icon in the dock, while the window is hidden.
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen { .. } = _event {
                pages::show(_handle);
            }
            // Without its window, the app still has to end what runs. `android.rs`
            // does that, and then ends the app.
            #[cfg(target_os = "android")]
            if let tauri::RunEvent::ExitRequested { api, .. } = _event {
                api.prevent_exit();
            }
        }),
        Err(error) => {
            eprintln!("Punch cannot start: {error}");
            std::process::exit(1);
        }
    }
    // Only now, because everything runs on it.
    runtime.shutdown_background();
}
