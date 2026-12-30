//! A small window that stays above all others while somebody controls this
//! computer and the window of Punch, which says so too, is not in front.

use super::*;
use crate::pages::{Control, Sign};
use tauri::LogicalSize;

const LABEL: &str = "sign";
const WIDTH: f64 = 400.0;
const HEIGHT: f64 = 130.0;
const EDGE: f64 = 16.0;

/// Opens or closes it. Call it from an async task: on Windows, a window that is
/// made inside an event of another one hangs.
pub fn update(handle: &AppHandle, controlled: bool) {
    // The main window has a bar that says the same.
    let main = handle.get_webview_window(MAIN);
    let needed = controlled && !main.is_some_and(|it| seen::is_in_front(&it));
    match handle.get_webview_window(LABEL) {
        Some(sign) if !needed => drop(sign.destroy()),
        // Hidden by another program, or left on another desktop. The next call
        // makes a new one where the person is.
        Some(sign) if !seen::is_shown(&sign) => drop(sign.destroy()),
        Some(sign) => seen::above_everything(&sign),
        None if needed => {
            if let Err(error) = open(handle) {
                tracing::error!("the sign could not be shown: {error}");
            }
        }
        _ => {}
    }
}

fn open(handle: &AppHandle) -> tauri::Result<()> {
    let mut sign = window(handle, LABEL, "sign.html")
        .title("Someone controls this computer")
        .inner_size(WIDTH, HEIGHT)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .decorations(false)
        .always_on_top(true)
        .visible_on_all_workspaces(true)
        // Wayland does not let a window stay above others, so it has to be found.
        .skip_taskbar(!is_wayland())
        // It must not take the keys that somebody is typing.
        .focused(false);
    if let Some(screen) = handle.primary_monitor()? {
        let (area, scale) = (screen.work_area(), screen.scale_factor());
        let right = f64::from(area.position.x) + f64::from(area.size.width);
        let x = right / scale - WIDTH - EDGE;
        sign = sign.position(x, f64::from(area.position.y) / scale + EDGE);
    }
    seen::above_everything(&sign.build()?);
    Ok(())
}

/// What it shows. It gets as high as its text needs, but never fills the screen.
pub fn read(handle: &AppHandle, height: f64) -> Sign {
    if let Some(sign) = handle.get_webview_window(LABEL) {
        let wanted = match height.is_finite() {
            true => height.clamp(HEIGHT / 2.0, 480.0),
            false => HEIGHT,
        };
        let scale = sign.scale_factor().unwrap_or(1.0);
        let now = sign.inner_size().map(|it| it.to_logical::<f64>(scale));
        if now.is_ok_and(|it| (it.height - wanted).abs() > 1.0) {
            let _ = sign.set_size(LogicalSize::new(WIDTH, wanted));
        }
    }
    let sessions = app(handle).overview().sessions;
    let controls = sessions.iter().filter(|it| controls_this_computer(it));
    Sign {
        controls: controls
            .map(|it| Control {
                name: it
                    .peer
                    .as_ref()
                    .map(|it| it.name.clone())
                    .unwrap_or_default(),
                since: it.since.to_rfc3339(),
            })
            .collect(),
        shortcut: shortcut(handle),
    }
}

/// It goes away when nobody controls this computer any more, and not before.
pub fn is(label: &str) -> bool {
    label == LABEL
}
