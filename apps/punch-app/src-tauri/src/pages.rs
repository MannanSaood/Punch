//! Which page is which, and everything that opens a window, a dialog or a
//! folder. The differences between the desktop and Android are in
//! `desktop.rs` and `android.rs`, which have the same functions.

#[cfg(target_os = "android")]
pub use crate::android::*;
#[cfg(not(target_os = "android"))]
pub use crate::desktop::*;

use punch_app::{App, Code, Error, Peer, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use tauri::ipc::Invoke;
use tauri::{Url, Webview, Wry};

pub const MAIN: &str = "main";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Main,
    Question,
    Sign,
    Terminal,
    /// Shows this computer on a TV.
    Tv,
    /// Shows a paired phone on this computer.
    Phone,
    /// For the pointer and the keyboard of another computer. Only phones have it.
    Pointer,
}

impl Page {
    /// For those that control another computer.
    fn address(self) -> &'static str {
        match self {
            Self::Pointer => "pointer.html",
            _ => "terminal.html",
        }
    }

    #[cfg(target_os = "android")]
    pub fn controls(self) -> bool {
        matches!(self, Self::Terminal | Self::Pointer)
    }
}

/// Whether the shortcut that stops every terminal of this computer works.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(target_os = "android", allow(dead_code))]
pub enum Shortcut {
    Works,
    /// By another program.
    Taken,
    Unsupported,
}

/// What belongs to the computer and not to Punch.
#[derive(Serialize)]
pub struct Desktop {
    /// Whether the window goes to the tray when it closes.
    pub tray: bool,
    pub autostart: bool,
    pub shortcut: Shortcut,
    pub updates: Updates,
    /// A version that was found, and is not installed.
    pub newer: Option<String>,
    /// The device that gets the clipboard with a shortcut, if that is on.
    pub clipboard_to: Option<String>,
    pub clipboard_shortcut: Shortcut,
    /// Whether what is copied here can go to other devices by itself.
    pub shares_copied: bool,
}

/// Whether this Punch can replace itself by a new one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(target_os = "android", allow(dead_code))]
pub enum Updates {
    /// It has no key to check them with, so it does not even look.
    Off,
    /// It can look, but something else installed it.
    ByHand,
    Works,
}

/// How looking for an update ended, if Punch still runs.
#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case", tag = "is")]
#[cfg_attr(target_os = "android", allow(dead_code))]
pub enum Updated {
    Newest,
    /// The person does not want it now.
    Kept,
    ByHand {
        version: String,
    },
}

/// What the system has at the top of the screen, in pixels of the page.
#[derive(Default, Serialize)]
#[cfg_attr(target_os = "android", derive(serde::Deserialize))]
pub struct Edges {
    /// Where the status bar ends.
    pub top: f64,
    pub hole: Option<Hole>,
}

/// The camera in the screen, by its middle.
#[derive(Serialize)]
#[cfg_attr(target_os = "android", derive(serde::Deserialize))]
pub struct Hole {
    pub x: f64,
    pub y: f64,
    pub size: f64,
}

/// Who controls this computer now.
#[derive(Serialize)]
pub struct Sign {
    pub controls: Vec<Control>,
    pub shortcut: Shortcut,
}

#[derive(Serialize)]
pub struct Control {
    pub name: String,
    pub since: String,
}

/// Android has none of this, and no page there asks for it.
#[cfg(target_os = "android")]
mod no_desktop {
    use super::*;
    use serde_json::Value;
    use tauri::AppHandle;

    fn not_here<T>() -> Result<T> {
        Err(Error::new(Code::Other, "this is only for computers"))
    }

    pub fn desktop(_: &AppHandle) -> Result<Desktop> {
        not_here()
    }

    pub async fn set_clipboard_key(_: &AppHandle, _: Option<String>) -> Result<bool> {
        not_here()
    }

    pub fn set_autostart(_: bool) -> Result<()> {
        not_here()
    }

    pub async fn update(_: &AppHandle, _: &App) -> Result<Updated> {
        not_here()
    }

    pub fn sign_read(_: &AppHandle, _: f64) -> Result<Sign> {
        not_here()
    }

    pub fn sign_open(_: &AppHandle) -> Result<()> {
        not_here()
    }

    pub async fn open_tv(_: &AppHandle) -> Result<()> {
        not_here()
    }

    pub async fn tv_find(_: &AppHandle) -> Result<Value> {
        not_here()
    }

    pub async fn tv_connect(_: &AppHandle, _: &str) -> Result<bool> {
        not_here()
    }

    pub async fn tv_start(_: &AppHandle, _: Value, _: bool) -> Result<Value> {
        not_here()
    }

    pub async fn tv_add(_: &AppHandle, _: &[u8]) -> Result<Value> {
        not_here()
    }

    pub fn tv_stop(_: &AppHandle) -> Result<()> {
        not_here()
    }

    pub async fn open_phone(_: &AppHandle, _: &str) -> Result<()> {
        not_here()
    }

    pub async fn phone_start(
        _: &AppHandle,
        _: tauri::ipc::Channel<tauri::ipc::InvokeResponseBody>,
    ) -> Result<(String, punch_app::Peer)> {
        not_here()
    }

    pub fn phone_seen(_: &AppHandle) -> Result<()> {
        not_here()
    }

    pub fn phone_whole(_: &AppHandle) -> Result<()> {
        not_here()
    }

    pub fn phone_act(_: &AppHandle, _: punch_core::devices::phone::Input) -> Result<()> {
        not_here()
    }
}
#[cfg(target_os = "android")]
pub use no_desktop::*;

impl Page {
    #[cfg(not(target_os = "android"))]
    pub fn of(webview: &Webview) -> Option<Self> {
        let url = webview.url().ok()?;
        Self::at(webview.label(), &url)
    }

    /// Not by the address: a script can change that without loading anything.
    #[cfg(target_os = "android")]
    pub fn of(webview: &Webview) -> Option<Self> {
        use tauri::Manager;
        webview.state::<Showing>().page()
    }

    /// The page that a command is for. A test compares this with the commands.
    #[cfg(any(test, target_os = "android"))]
    pub fn for_command(name: &str) -> Self {
        match name {
            "question" | "answer" => Self::Question,
            name if name.starts_with("sign_") => Self::Sign,
            name if name.starts_with("terminal_") => Self::Terminal,
            name if name.starts_with("tv_") => Self::Tv,
            name if name.starts_with("phone_") => Self::Phone,
            name if name.starts_with("pointer_") => Self::Pointer,
            _ => Self::Main,
        }
    }

    /// Which page belongs to this window and address. Both have to fit.
    pub fn at(label: &str, url: &Url) -> Option<Self> {
        if !is_own(url) {
            return None;
        }
        let page = match url.path() {
            "/" | "/index.html" => Self::Main,
            // The same for a remote control.
            "/television.html" if cfg!(target_os = "android") => Self::Main,
            "/question.html" => Self::Question,
            "/sign.html" => Self::Sign,
            "/terminal.html" => Self::Terminal,
            "/tv.html" => Self::Tv,
            "/phone.html" => Self::Phone,
            "/pointer.html" => Self::Pointer,
            _ => return None,
        };
        let fits = match page {
            Self::Main => label == MAIN,
            Self::Question => label.starts_with("question-"),
            Self::Sign => label == "sign",
            Self::Tv => label == "tv",
            Self::Phone => label == "phone",
            Self::Terminal if cfg!(target_os = "android") => label == MAIN,
            Self::Terminal => label.starts_with("terminal-"),
            Self::Pointer => cfg!(target_os = "android") && label == MAIN,
        };
        fits.then_some(page)
    }
}

/// Whether paired devices reach this phone while the app is not open.
#[derive(Serialize)]
pub struct Reach {
    pub on: bool,
    /// Android may still pause the app to save battery.
    pub limited: bool,
}

/// What a finger feels. `Phone.kt` knows how each of them feels.
#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Feel {
    /// Something gives way.
    Soft,
    Press,
    Release,
    /// Something is held, and moves with the finger.
    Hold,
    /// One of many small steps.
    Tick,
    Done,
    Wrong,
}

/// No computer has this, and no page there asks for it.
#[cfg(not(target_os = "android"))]
mod no_phone {
    use super::*;
    use punch_app::HapticPart;

    fn not_here<T>() -> Result<T> {
        Err(Error::new(Code::Other, "this is only for phones"))
    }

    /// Nobody holds a computer over a code.
    pub async fn scan(_: &tauri::AppHandle) -> Result<Option<String>> {
        not_here()
    }

    pub async fn reach() -> Result<Reach> {
        not_here()
    }

    pub async fn set_reach(_: bool) -> Result<()> {
        not_here()
    }

    pub async fn open_battery() -> Result<()> {
        not_here()
    }

    pub async fn may_read_notifications() -> Result<bool> {
        not_here()
    }

    pub async fn open_notifications() -> Result<()> {
        not_here()
    }

    pub async fn open_fingers() -> Result<()> {
        not_here()
    }

    pub async fn feel(_: &App, _: HapticPart, _: Feel) -> Result<()> {
        not_here()
    }

    pub async fn open_pointer(_: &tauri::AppHandle, _: &str) -> Result<()> {
        not_here()
    }
}
#[cfg(not(target_os = "android"))]
pub use no_phone::*;

/// A page of this app, and not of a website.
pub fn is_own(url: &Url) -> bool {
    match (url.scheme(), url.host_str()) {
        ("tauri", Some("localhost")) => true,
        ("http" | "https", Some("tauri.localhost")) => true,
        // `npm run tauri dev`
        ("http", Some("localhost")) => cfg!(debug_assertions) && url.port() == Some(1420),
        _ => false,
    }
}

/// The header with which a page on Android shows which one it is.
#[cfg(target_os = "android")]
const PROOF: &str = "punch-page";

/// Which page the only web view of Android shows, as Rust saw it being loaded.
///
/// Every page that is loaded gets a new secret, and has to send it with each
/// command. Commands wait in a queue, so without it, one from a page that is
/// gone by now would count as coming from the current page.
#[cfg(any(test, target_os = "android"))]
#[derive(Default)]
pub struct Showing(Mutex<Option<(Page, String)>>);

#[cfg(any(test, target_os = "android"))]
impl Showing {
    fn now(&self) -> MutexGuard<'_, Option<(Page, String)>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The secret for the page that is being loaded.
    pub fn load(&self, page: Option<Page>) -> String {
        let secret = uuid::Uuid::new_v4().to_string();
        *self.now() = page.map(|page| (page, secret.clone()));
        secret
    }

    fn page(&self) -> Option<Page> {
        self.now().as_ref().map(|(page, _)| *page)
    }

    /// Whether what sent `secret` is the page that is there now, and this one.
    fn is_from(&self, page: Page, secret: Option<&str>) -> bool {
        let now = self.now();
        now.as_ref()
            .is_some_and(|(is, right)| *is == page && secret == Some(right.as_str()))
    }
}

/// Checked for every command as it arrives, before anything else. Not later:
/// by the time that a command runs, another page can be there.
pub fn is_current(invoke: &Invoke<Wry>) -> bool {
    #[cfg(target_os = "android")]
    {
        use tauri::Manager;
        let message = &invoke.message;
        let secret = message.headers().get(PROOF);
        let showing = message.webview_ref().state::<Showing>();
        let page = Page::for_command(message.command());
        showing.is_from(page, secret.and_then(|it| it.to_str().ok()))
    }
    // Every page has a window of its own there, which stays the same.
    #[cfg(not(target_os = "android"))]
    {
        let _ = invoke;
        true
    }
}

/// Counts the main page, because the one before it cannot be told apart from
/// one that still listens.
#[derive(Default)]
pub struct Listening(AtomicU64);

impl Listening {
    pub fn next(&self) -> u64 {
        self.0.fetch_add(1, Ordering::SeqCst) + 1
    }

    pub fn is(&self, number: u64) -> bool {
        self.0.load(Ordering::SeqCst) == number
    }
}

struct Terminal {
    page: Page,
    /// Only the page that was opened for this terminal knows it.
    ticket: String,
    device: Peer,
    started: bool,
    session: Option<String>,
}

/// What the page in each window is a terminal or a pointer of, by the label of
/// the window.
#[derive(Default)]
pub struct Terminals(Mutex<HashMap<String, Terminal>>);

impl Terminals {
    fn all(&self) -> MutexGuard<'_, HashMap<String, Terminal>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The address of the page that may start it.
    pub fn expect(&self, label: &str, page: Page, device: Peer) -> String {
        Self::put(&mut self.all(), label, page, device)
    }

    /// The same, if the page with this ticket is still there.
    pub fn expect_again(&self, label: &str, ticket: &str, device: Peer) -> Result<String> {
        let mut all = self.all();
        let now = all.get(label).filter(|it| it.ticket == ticket);
        let page = now.ok_or_else(gone)?.page;
        Ok(Self::put(&mut all, label, page, device))
    }

    fn put(all: &mut HashMap<String, Terminal>, label: &str, page: Page, device: Peer) -> String {
        let ticket = uuid::Uuid::new_v4().to_string();
        // Not after a `#`: then a script that is at this address already could
        // stay, because nothing would be loaded.
        let address = format!("{}?{ticket}", page.address());
        let terminal = Terminal {
            page,
            ticket,
            device,
            started: false,
            session: None,
        };
        all.insert(label.into(), terminal);
        address
    }

    /// Once for each page.
    pub fn start(&self, label: &str, page: Page, ticket: &str) -> Result<Peer> {
        let mut all = self.all();
        let terminal = all
            .get_mut(label)
            .filter(|it| it.page == page && it.ticket == ticket);
        let terminal = terminal.ok_or_else(gone)?;
        if std::mem::replace(&mut terminal.started, true) {
            return Err(Error::new(Code::Busy, "this is open already"));
        }
        Ok(terminal.device.clone())
    }

    #[cfg(any(test, target_os = "android"))]
    pub fn is_started(&self, label: &str) -> bool {
        self.all().get(label).is_some_and(|it| it.started)
    }

    /// `false` if the page is gone by now.
    pub fn opened(&self, label: &str, ticket: &str, session: &str) -> bool {
        let mut all = self.all();
        let terminal = all.get_mut(label).filter(|it| it.ticket == ticket);
        terminal
            .map(|it| it.session = Some(session.into()))
            .is_some()
    }

    pub fn session(&self, label: &str, ticket: &str) -> Result<String> {
        let all = self.all();
        let terminal = all.get(label).filter(|it| it.ticket == ticket);
        let session = terminal.and_then(|it| it.session.clone());
        session.ok_or_else(gone)
    }

    /// The page is gone, so nobody sees the terminal any more.
    pub fn end(&self, label: &str, app: &App) {
        let terminal = self.all().remove(label);
        if let Some(session) = terminal.and_then(|it| it.session) {
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                let _ = app.stop(&session).await;
            });
        }
    }
}

fn gone() -> Error {
    Error::new(Code::Unknown, "this does not exist any more")
}

/// The device behind an id, before a page for it opens.
pub async fn device(app: &App, id: &str) -> Result<Peer> {
    let all = app.list_devices().await?;
    let found = all.iter().find(|it| it.id == id).map(Peer::from);
    found.ok_or_else(|| Error::new(Code::Removed, "this device is not paired any more"))
}

pub fn other(error: impl std::fmt::Display) -> Error {
    Error::new(Code::Other, error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_terminal_belongs_to_the_page_that_was_opened_for_it() {
        let terminals = Terminals::default();
        let device = Peer {
            id: "1".into(),
            name: "Pixel".into(),
        };
        let page = terminals.expect("main", Page::Terminal, device.clone());
        let ticket = page.strip_prefix("terminal.html?").unwrap();
        assert!(terminals.start("main", Page::Terminal, "").is_err());
        assert!(terminals.start("other", Page::Terminal, ticket).is_err());
        assert!(terminals.start("main", Page::Pointer, ticket).is_err());
        assert!(!terminals.is_started("main"));
        assert_eq!(
            terminals.start("main", Page::Terminal, ticket).unwrap(),
            device
        );
        assert!(terminals.is_started("main"));
        assert!(terminals.start("main", Page::Terminal, ticket).is_err());
        assert!(terminals.session("main", ticket).is_err());
        assert!(terminals.opened("main", ticket, "7"));
        assert_eq!(terminals.session("main", ticket).unwrap(), "7");
        assert!(terminals.session("main", "guess").is_err());
        // The next page starts from the beginning.
        assert!(terminals
            .expect_again("main", "guess", device.clone())
            .is_err());
        assert!(terminals.expect_again("main", ticket, device).is_ok());
        assert!(terminals.session("main", ticket).is_err());
        assert!(!terminals.opened("main", ticket, "8"));
    }

    #[test]
    fn a_page_that_is_gone_cannot_ask_for_anything() {
        let showing = Showing::default();
        let main = |secret: &str| showing.is_from(Page::Main, Some(secret));
        assert!(!showing.is_from(Page::Main, None));
        let first = showing.load(Some(Page::Main));
        assert!(main(&first) && showing.page() == Some(Page::Main));
        assert!(!showing.is_from(Page::Main, None) && !main(""));
        assert!(!showing.is_from(Page::Terminal, Some(&first)));
        let terminal = showing.load(Some(Page::Terminal));
        assert!(showing.is_from(Page::Terminal, Some(&terminal)));
        // Neither the page before it, nor this one for what the other may do.
        assert!(!main(&first) && !main(&terminal));
        // Back again, but not with what the terminal knew.
        let again = showing.load(Some(Page::Main));
        assert!(!main(&terminal) && !main(&first) && main(&again));
        // An address that is no page of this app.
        let nothing = showing.load(None);
        assert!(!main(&nothing) && showing.page().is_none());
    }

    #[test]
    fn a_page_is_only_what_its_window_and_address_say() {
        let at = |label: &str, url: &str| Page::at(label, &Url::parse(url).unwrap());
        let own = "http://tauri.localhost";
        assert_eq!(at("main", &format!("{own}/")), Some(Page::Main));
        assert_eq!(at("main", "tauri://localhost/index.html"), Some(Page::Main));
        assert_eq!(
            at("question-7", &format!("{own}/question.html")),
            Some(Page::Question)
        );
        assert_eq!(
            at("terminal-7", &format!("{own}/terminal.html")),
            Some(Page::Terminal)
        );
        assert_eq!(at("sign", &format!("{own}/sign.html")), Some(Page::Sign));
        assert_eq!(at("tv", &format!("{own}/tv.html")), Some(Page::Tv));
        let phone = at("phone", &format!("{own}/phone.html"));
        assert_eq!(phone, Some(Page::Phone));
        for (label, url) in [
            ("main", format!("{own}/sign.html")),
            ("sign", format!("{own}/question.html")),
            ("sign", format!("{own}/")),
            ("main", format!("{own}/question.html")),
            ("main", format!("{own}/terminal.html")),
            ("main", format!("{own}/pointer.html")),
            ("main", format!("{own}/tv.html")),
            ("tv", format!("{own}/")),
            ("phone", format!("{own}/")),
            ("main", format!("{own}/phone.html")),
            ("terminal-7", format!("{own}/pointer.html")),
            ("terminal-7", format!("{own}/question.html")),
            ("terminal-7", format!("{own}/")),
            ("question-7", format!("{own}/")),
            ("question-7", "https://evil.example/question.html".into()),
            ("main", "http://tauri.localhost.evil.example/".into()),
            ("main", "data:text/html,hello".into()),
        ] {
            assert_eq!(at(label, &url), None, "{label} {url}");
        }
    }
}
