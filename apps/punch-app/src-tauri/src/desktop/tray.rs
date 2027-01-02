//! The icon next to the clock. It is an extra: some desktops do not show it, so
//! everything that is in its menu is in the window as well.

use super::*;
use punch_core::ConnectionKind;
use tauri::image::Image;
use tauri::menu::{Menu, MenuBuilder, MenuItem, MenuItemBuilder};
use tauri::tray::{MouseButton, TrayIconBuilder, TrayIconEvent};

const ID: &str = "punch";
const LINES: usize = 8;
/// The warning colour of the design rules.
const AMBER: [u8; 4] = [0xe8, 0xb0, 0x4b, 0xff];

/// What the icon and its menu show. They change only when this does, or an open
/// menu would close all the time.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Looks {
    lines: Vec<String>,
    /// Whoever controls this computer.
    controls: Vec<String>,
}

impl Looks {
    pub fn of(sessions: &[Session]) -> Self {
        let running = || sessions.iter().filter(|it| !it.state.is_over());
        let mut lines: Vec<_> = running().take(LINES).map(line).collect();
        let more = running().count().saturating_sub(LINES);
        if more > 0 {
            lines.push(format!("{more} more"));
        }
        let controls = sessions.iter().filter(|it| controls_this_computer(it));
        Self {
            lines,
            controls: controls.map(name_of).collect(),
        }
    }

    fn tooltip(&self) -> String {
        match self.controls.as_slice() {
            [] => "Punch".into(),
            [one] => format!("Punch: {} controls this computer", short(one)),
            all => format!("Punch: {} devices control this computer", all.len()),
        }
    }
}

/// Other people choose the names of files and devices. The end stays, because
/// `photo.jpg.exe` depends on it.
fn short(name: &str) -> String {
    const START: usize = 26;
    const END: usize = 12;
    let shown = punch_core::safety::visible(name);
    let letters: Vec<char> = shown.chars().collect();
    if letters.len() <= START + END + 3 {
        return shown;
    }
    let start: String = letters[..START].iter().collect();
    let end: String = letters[letters.len() - END..].iter().collect();
    format!("{start}...{end}")
}

fn name_of(session: &Session) -> String {
    let peer = session.peer.as_ref().filter(|it| !it.name.is_empty());
    peer.map_or_else(|| "Somebody".into(), |it| it.name.clone())
}

/// One line for one session. Never its code: menus are seen by everybody who
/// looks at the screen, and by other programs.
fn line(session: &Session) -> String {
    let files = || match session.files.as_slice() {
        [one] => short(&one.name),
        all => format!("{} files", all.len()),
    };
    let port = || session.port.as_ref().map_or(0, |it| it.port);
    let what = match session.kind {
        Kind::Collect => "Collecting files".into(),
        Kind::HandOut => "Files for several people".into(),
        Kind::Open => "A code".into(),
        Kind::Send => format!("Sending {}", files()),
        Kind::Receive => format!("Receiving {}", files()),
        Kind::SharePort => format!("Sharing port {}", port()),
        Kind::UsePort => format!("Port {}", port()),
        Kind::Chat => "Chat".into(),
        Kind::Terminal => "Terminal".into(),
        Kind::HostedTerminal => "Terminal on this computer".into(),
        Kind::Media | Kind::Pointer => "Remote".into(),
        Kind::HostedPointer => "Pointer of this computer".into(),
        Kind::Phone => "Screen of a phone".into(),
        Kind::HostedPhone | Kind::Tv => "This screen".into(),
        Kind::Pair => "Pairing".into(),
        Kind::SendClipboard | Kind::ReceiveClipboard => "Clipboard".into(),
    };
    let how = match (&session.state, &session.connection) {
        (State::Code { .. } | State::Lost { .. }, _) => "waiting for the other device",
        (State::Calling | State::Joining | State::Asking | State::Question { .. }, _) => "waiting",
        (State::Trying, _) => "trying a direct connection",
        (_, Some(ConnectionKind::Direct)) => "direct",
        (_, Some(ConnectionKind::Relay)) => "through a relay (encrypted)",
        _ => "",
    };
    let who = match &session.peer {
        Some(peer) => short(&peer.name),
        None => String::new(),
    };
    let parts = [what.as_str(), &who, how];
    let parts: Vec<_> = parts.into_iter().filter(|it| !it.is_empty()).collect();
    parts.join(", ")
}

type Line = MenuItem<Wry>;

/// The icon and its menu, as they are now. Only what is different changes: a new
/// menu would swallow the click of a person who has the old one open.
pub struct Shown {
    looks: Looks,
    menu: Menu<Wry>,
    lines: Vec<Line>,
    end: Line,
    stop: Line,
}

fn line_item(handle: &AppHandle, line: &str) -> tauri::Result<Line> {
    // A single `&` would underline the next letter instead.
    let text = line.replace('&', "&&");
    MenuItemBuilder::new(text).enabled(false).build(handle)
}

impl Shown {
    pub fn update(&mut self, handle: &AppHandle, sessions: &[Session]) -> tauri::Result<()> {
        let looks = Looks::of(sessions);
        if looks == self.looks {
            return Ok(());
        }
        self.show(handle, &looks)?;
        self.looks = looks;
        Ok(())
    }

    fn show(&mut self, handle: &AppHandle, looks: &Looks) -> tauri::Result<()> {
        // First what stops something, in case the rest fails.
        self.end.set_enabled(!looks.controls.is_empty())?;
        self.stop.set_enabled(!looks.lines.is_empty())?;
        let nothing = ["Nothing is running".to_string()];
        let lines = match looks.lines.as_slice() {
            [] => &nothing,
            lines => lines,
        };
        while self.lines.len() > lines.len() {
            if let Some(line) = self.lines.pop() {
                self.menu.remove(&line)?;
            }
        }
        for (index, line) in lines.iter().enumerate() {
            match self.lines.get(index) {
                Some(item) => item.set_text(line.replace('&', "&&"))?,
                None => {
                    let item = line_item(handle, line)?;
                    self.menu.insert(&item, index)?;
                    self.lines.push(item);
                }
            }
        }
        if let Some(tray) = handle.tray_by_id(ID) {
            tray.set_tooltip(Some(looks.tooltip()))?;
            tray.set_icon(icon(handle, !looks.controls.is_empty()))?;
        }
        Ok(())
    }
}

/// The icon, with a mark in a corner while somebody controls this computer.
fn icon(handle: &AppHandle, marked: bool) -> Option<Image<'static>> {
    let icon = handle.default_window_icon()?;
    let (width, height) = (icon.width(), icon.height());
    let mut dots = icon.rgba().to_vec();
    if marked {
        for (index, dot) in dots.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let (x, y) = (index as u32 % width, index as u32 / width);
            if x >= width / 2 && y >= height / 2 {
                *dot = AMBER;
            }
        }
    }
    Some(Image::new_owned(dots, width, height))
}

pub fn build(handle: &AppHandle) -> tauri::Result<Shown> {
    let item = |id: &str, text: &str| MenuItemBuilder::with_id(id, text).enabled(false);
    let end = item("end", "Stop all terminals").build(handle)?;
    let stop = item("stop", "Stop everything").build(handle)?;
    let line = line_item(handle, "Nothing is running")?;
    let menu = MenuBuilder::new(handle)
        .item(&line)
        .separator()
        .text("open", "Open Punch")
        .text("send", "Send files")
        .text("receive", "Receive with a code")
        .separator()
        .item(&end)
        .item(&stop)
        .text("quit", "Quit Punch")
        .build()?;
    let looks = Looks::default();
    let mut tray = TrayIconBuilder::with_id(ID)
        .menu(&menu)
        .show_menu_on_left_click(false)
        .tooltip(looks.tooltip())
        .on_menu_event(|handle, event| chosen(handle, event.id.as_ref()))
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                ..
            } = event
            {
                show(tray.app_handle());
            }
        });
    if let Some(icon) = icon(handle, false) {
        tray = tray.icon(icon);
    }
    tray.build(handle)?;
    Ok(Shown {
        looks,
        menu,
        lines: vec![line],
        end,
        stop,
    })
}

/// Whether the window can be hidden, because this icon brings it back. Linux
/// does not say whether anybody can see the icon.
pub fn is_sure(handle: &AppHandle) -> bool {
    cfg!(not(target_os = "linux")) && handle.tray_by_id(ID).is_some()
}

fn chosen(handle: &AppHandle, id: &str) {
    let app = app(handle);
    match id {
        "open" => show(handle),
        "send" => lead(handle, "send"),
        "receive" => lead(handle, "receive"),
        "end" => stop_terminals(handle),
        "stop" => {
            tauri::async_runtime::spawn(async move { app.stop_all().await });
        }
        "quit" => quit_app(handle),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(kind: Kind, state: State, name: &str) -> Session {
        let file = FileInfo {
            name: name.into(),
            size: 1,
            risk: Risk::Low,
            about: String::new(),
            disguised: false,
            fingerprint: String::new(),
            folder: None,
        };
        Session {
            id: "1".into(),
            kind,
            peer: Some(Peer {
                id: "2".into(),
                name: name.into(),
            }),
            state,
            connection: Some(ConnectionKind::Direct),
            files: vec![file],
            progress: None,
            saved: vec![],
            port: None,
            streams: 0,
            traffic: 0,
            can_relay: false,
            group: None,
            guest: None,
            words: vec![],
            unasked: false,
            paused: false,
            touches: false,
            types: false,
            end: None,
            since: Default::default(),
            ended: None,
        }
    }

    #[test]
    fn the_menu_never_shows_a_code() {
        let code = || "7421-K7M-Q2X".to_string();
        for state in [State::Code { code: code() }, State::Lost { code: code() }] {
            let looks = Looks::of(&[session(Kind::Send, state, "a")]);
            assert_eq!(looks.lines, ["Sending a, a, waiting for the other device"]);
        }
    }

    #[test]
    fn a_long_name_keeps_its_end_and_hides_nothing() {
        let name = format!("{}\u{202e}gpj.exe", "photo".repeat(30));
        let line = line(&session(Kind::Receive, State::Running, &name));
        assert!(line.contains("...") && line.contains("\u{fffd}gpj.exe"));
        assert!(!line.contains('\u{202e}') && line.chars().count() < 120);
    }

    #[test]
    fn only_a_running_terminal_counts_as_control() {
        let hosted = |state| Looks::of(&[session(Kind::HostedTerminal, state, "Pixel")]);
        assert_eq!(hosted(State::Running).controls, ["Pixel"]);
        assert!(hosted(State::Asking).controls.is_empty());
        let over = hosted(State::Stopped);
        assert!(over.controls.is_empty() && over.lines.is_empty());
        let pointer = Looks::of(&[session(Kind::HostedPointer, State::Running, "Pixel")]);
        assert_eq!(pointer.controls, ["Pixel"]);
        let other = Looks::of(&[session(Kind::Terminal, State::Running, "Pixel")]);
        assert!(other.controls.is_empty() && other.lines.len() == 1);
    }

    #[test]
    fn many_sessions_do_not_fill_the_screen() {
        let all = vec![session(Kind::Chat, State::Running, "a"); 30];
        let looks = Looks::of(&all);
        assert_eq!(looks.lines.len(), LINES + 1);
        assert_eq!(looks.lines[LINES], "22 more");
    }
}
