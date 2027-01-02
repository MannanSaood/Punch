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
#[cfg(target_os = "android")]
mod phone;

use punch_app::{Code, Error};
use tauri::ipc::Invoke;
use tauri::{Manager, Wry};

/// Connecting takes far more stack in a debug build than threads usually have.
const STACK: usize = 8 * 1024 * 1024;

/// What everything runs on.
fn threads() -> tokio::runtime::Runtime {
    let level = tracing_subscriber::filter::LevelFilter::WARN;
    tracing_subscriber::fmt().with_max_level(level).init();
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .thread_stack_size(STACK)
        .build()
        .expect("the app needs threads")
}

#[cfg_attr(target_os = "android", tauri::mobile_entry_point)]
pub fn run() {
    #[cfg(not(target_os = "android"))]
    let runtime = threads();
    #[cfg(not(target_os = "android"))]
    tauri::async_runtime::set(runtime.handle().clone());
    // They may be there already, without a window.
    #[cfg(target_os = "android")]
    phone::threads();

    let commands: Box<dyn Fn(Invoke<Wry>) -> bool + Send + Sync> =
        Box::new(tauri::generate_handler![
            commands::answer,
            commands::ask_clear_history,
            commands::ask_hosting,
            commands::ask_permissions,
            commands::ask_remove,
            commands::ask_notifications,
            commands::ask_shared_clipboard,
            commands::ask_unasked_files,
            commands::ask_unattended,
            commands::change_settings,
            commands::chat,
            commands::send_clipboard,
            commands::share_copied,
            commands::ring,
            commands::send_offered,
            commands::forget_offered,
            commands::set_clipboard_key,
            commands::check_network,
            commands::choose_files,
            commands::choose_folder,
            commands::choose_whole_folder,
            commands::deny,
            commands::deny_notifications,
            commands::deny_shared_clipboard,
            commands::deny_unasked_files,
            commands::deny_unattended,
            commands::desktop,
            commands::devices,
            commands::dismiss,
            commands::history,
            commands::edges,
            commands::feel,
            commands::find_tvs,
            commands::is_metered,
            commands::listen,
            commands::look,
            commands::may_read_notifications,
            commands::messages,
            commands::online,
            commands::open_battery,
            commands::open_code,
            commands::open_media,
            commands::open_notifications,
            commands::open_pointer,
            commands::open_port,
            commands::open_terminal,
            commands::open_tv,
            commands::open_phone,
            commands::open_fingers,
            commands::overview,
            commands::pair,
            commands::paste_code,
            commands::press_media,
            commands::question,
            commands::reach,
            commands::relay_once,
            commands::retry,
            commands::save_port,
            commands::forget_port,
            commands::open_saved,
            commands::say,
            commands::scan_code,
            commands::send,
            commands::send_to_all,
            commands::collect,
            commands::hand_out,
            commands::join_group,
            commands::services,
            commands::set_autostart,
            commands::rename_device,
            commands::set_name,
            commands::set_reach,
            commands::set_terminal_limits,
            commands::settings,
            commands::share_code,
            commands::share_port,
            commands::show_saved,
            commands::show_on_tv,
            commands::sign_open,
            commands::sign_read,
            commands::sign_stop,
            commands::stop,
            commands::stop_all,
            commands::stop_hosting,
            commands::stop_terminals,
            commands::terminal_close,
            commands::terminal_relay,
            commands::terminal_resize,
            commands::terminal_shown,
            commands::terminal_start,
            commands::terminal_type,
            commands::phone_act,
            commands::phone_seen,
            commands::phone_start,
            commands::phone_whole,
            commands::tv_add,
            commands::tv_connect,
            commands::tv_find,
            commands::tv_start,
            commands::tv_stop,
            commands::pointer_act,
            commands::pointer_close,
            commands::pointer_feel,
            commands::pointer_relay,
            commands::pointer_start,
            commands::this_device,
            commands::unpick,
            commands::use_port,
            commands::update,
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
            #[cfg(not(target_os = "android"))]
            let punch = punch_app::App::new(pages::options(app)?)?;
            #[cfg(target_os = "android")]
            let punch = pages::core()?;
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
            #[cfg(target_os = "android")]
            pages::heard(_handle, _event);
        }),
        Err(error) => {
            eprintln!("Punch cannot start: {error}");
            std::process::exit(1);
        }
    }
    // Only now, because everything runs on it.
    #[cfg(not(target_os = "android"))]
    runtime.shutdown_background();
}
