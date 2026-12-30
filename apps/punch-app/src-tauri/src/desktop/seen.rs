//! Whether a person can see a window. Tauri knows whether a window exists and is
//! shown, which is less: it can be on another desktop, or behind others.

use tauri::WebviewWindow;

/// The person works in this window now.
pub fn is_in_front(window: &WebviewWindow) -> bool {
    is_shown(window) && has_focus(window)
}

/// It is on the desktop that the person looks at. Other windows may cover it.
pub fn is_shown(window: &WebviewWindow) -> bool {
    window.is_visible().unwrap_or(false)
        && !window.is_minimized().unwrap_or(true)
        && !is_elsewhere(window)
}

#[cfg(windows)]
fn has_focus(window: &WebviewWindow) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
    // Not `is_focused`: while somebody types into the page, the focus belongs to
    // a window inside this one.
    let front = unsafe { GetForegroundWindow() };
    window.hwnd().is_ok_and(|it| it.0 == front)
}

#[cfg(not(windows))]
fn has_focus(window: &WebviewWindow) -> bool {
    window.is_focused().unwrap_or(false)
}

/// Windows calls it "cloaked" while it is on another virtual desktop.
#[cfg(windows)]
fn is_elsewhere(window: &WebviewWindow) -> bool {
    use windows_sys::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
    let Ok(window) = window.hwnd() else {
        return true;
    };
    let mut cloaked = 0u32;
    let size = size_of::<u32>() as u32;
    let result = unsafe {
        let cloaked = (&raw mut cloaked).cast();
        DwmGetWindowAttribute(window.0, DWMWA_CLOAKED as u32, cloaked, size)
    };
    result == 0 && cloaked != 0
}

#[cfg(not(windows))]
fn is_elsewhere(_: &WebviewWindow) -> bool {
    false
}

/// Puts it above the windows that came later, without taking the keys.
#[cfg(windows)]
pub fn above_everything(window: &WebviewWindow) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SetWindowPos, HWND_TOPMOST, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    };
    // Tauri does nothing if it thinks that the window is there already.
    if let Ok(window) = window.hwnd() {
        let how = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS;
        unsafe { SetWindowPos(window.0, HWND_TOPMOST, 0, 0, 0, 0, how) };
    }
}

/// Also above an app that fills the screen, and not hidden with Cmd+H.
#[cfg(target_os = "macos")]
pub fn above_everything(window: &WebviewWindow) {
    use objc2_app_kit::{NSWindow, NSWindowCollectionBehavior as Behavior};
    let own = window.clone();
    let _ = window.run_on_main_thread(move || {
        let Ok(window) = own.ns_window() else {
            return;
        };
        // Tauri owns it, and this runs where windows may be changed.
        let window = unsafe { &*window.cast::<NSWindow>() };
        window.setCanHide(false);
        let behavior = window.collectionBehavior();
        window.setCollectionBehavior(behavior | Behavior::FullScreenAuxiliary);
    });
}

#[cfg(target_os = "linux")]
pub fn above_everything(window: &WebviewWindow) {
    let _ = window.set_always_on_top(true);
}
