//! Android: one web view, and Kotlin for everything that only the system can do.
//! `Phone.kt` works without a window, and `Bridge.kt` needs one. No page can call
//! either: the first is no part of Tauri, and the other has no permission entry.
//!
//! A process can have no window: Android starts it after a restart of the phone,
//! or somebody threw the window away and wants to stay reachable. So whatever has
//! to go on belongs to the process, and a window only joins it.

use crate::pages::{self, Feel, Listening, Page, Reach, Showing, Terminals, MAIN};
use crate::phone;
use base64::{engine::general_purpose::STANDARD, Engine};
use punch_app::tv::{self, Film};
use punch_app::*;
use punch_core::devices::phone::{Screen as PhoneScreen, Wish};
use punch_core::devices::reach::ReadBattery;
use punch_core::devices::unlock::UnlockKey;
use punch_core::devices::SecretStore;
use punch_core::folder::{Folder, FolderFile};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::json;
use std::collections::{BTreeMap, HashMap};
use std::fs::File;
use std::os::fd::{FromRawFd, OwnedFd};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use tauri::plugin::PluginHandle;
use tauri::webview::{PageLoadEvent, PermissionResponse};
use tauri::{
    AppHandle, Manager, RunEvent, Webview, WebviewUrl, WebviewWindowBuilder, WindowEvent, Wry,
};
use tokio::sync::{broadcast, broadcast::error::RecvError, watch};
use tokio::task::AbortHandle;
use zeroize::Zeroizing;

#[derive(Clone)]
struct Bridge(PluginHandle<Wry>);

impl Bridge {
    async fn call<T: DeserializeOwned>(&self, what: &str, with: impl Serialize) -> Result<T> {
        let answer = self.0.run_mobile_plugin_async(what, with).await;
        answer.map_err(pages::other)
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

/// The bridge as long as there is a window.
static WINDOW: LazyLock<watch::Sender<Option<Bridge>>> = LazyLock::new(|| watch::Sender::new(None));
/// It has a page of its own, for a remote control.
static TELEVISION: AtomicBool = AtomicBool::new(false);
static VISIBLE: LazyLock<watch::Sender<bool>> = LazyLock::new(|| watch::Sender::new(false));
/// Whether to stay reachable without a window. `Phone.kt` keeps it.
static REACH: LazyLock<watch::Sender<bool>> = LazyLock::new(|| watch::Sender::new(false));
/// Changes when Android ended the service, although Punch still wants it.
static ENDED: LazyLock<watch::Sender<()>> = LazyLock::new(|| watch::Sender::new(()));

fn lock<T>(it: &Mutex<T>) -> MutexGuard<'_, T> {
    it.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The app of this process, which starts at the first call.
pub fn core() -> anyhow::Result<App> {
    static CORE: Mutex<Option<App>> = Mutex::new(None);
    let mut core = lock(&CORE);
    if let Some(app) = &*core {
        return Ok(app.clone());
    }
    let app = App::new(options()?)?;
    REACH.send_replace(phone::call("reach", ())?);
    // Questions of a process that Android ended. Nobody can answer them now.
    phone::call::<()>("forgetAll", ())?;
    let threads = phone::threads();
    threads.spawn(ask_all(app.clone(), app.subscribe()));
    threads.spawn(keep(app.clone(), app.subscribe()));
    threads.spawn(tell(app.clone(), app.subscribe()));
    threads.spawn(live(app.clone()));
    threads.spawn(mirror(app.clone(), app.subscribe()));
    threads.spawn(hear(app.clone()));
    *core = Some(app.clone());
    Ok(app)
}

/// Android started a service. There may be no window, now or ever.
pub fn alone() {
    phone::threads().spawn(async {
        match tokio::task::spawn_blocking(core).await {
            Ok(Ok(app)) if *REACH.borrow() => start(&app).await,
            // Only to hear about notifications. Nobody has to call it for that.
            Ok(Ok(_)) => {}
            Ok(Err(error)) => tracing::error!("Punch cannot start: {error:#}"),
            Err(error) => tracing::error!("Punch cannot start: {error}"),
        }
    });
}

async fn start(app: &App) {
    if let Err(error) = app.start().await {
        tracing::warn!("paired devices cannot reach this one: {error}");
    }
    // It takes a while, and somebody may have turned it off meanwhile.
    pause(app);
}

/// Unless there is a reason to be reachable now.
fn pause(app: &App) {
    let needed = *VISIBLE.borrow() || *REACH.borrow();
    if !needed && !app.is_busy() {
        app.pause();
    }
}

fn options() -> anyhow::Result<Options> {
    #[derive(Deserialize)]
    struct Folders {
        /// Private to this app, and in no backup.
        home: PathBuf,
    }
    #[derive(Deserialize)]
    struct Kind {
        television: bool,
        /// It can touch the screen and read notifications.
        full: bool,
        /// What its owner or its maker calls it.
        name: String,
    }
    let Folders { home } = phone::call("folders", ())?;
    let Kind {
        television,
        full,
        name,
    } = phone::call("kind", ())?;
    // Parts of the core look there by themselves. Nothing else runs yet that
    // could read it at the same moment.
    std::env::set_var("PUNCH_HOME", home.join("punch"));
    if television {
        // Nobody likes to type a name with a remote control. The core starts
        // with this one.
        std::env::set_var("HOSTNAME", name);
    }
    TELEVISION.store(television, Ordering::Relaxed);
    Ok(Options {
        downloads: home.join("arriving"),
        home: None,
        key_store: Some(Arc::new(Vault)),
        unlock: Some(Arc::new(Finger)),
        deliver: Some(Arc::new(|path: &Path| {
            phone::call("deliver", json!({ "path": path }))
        })),
        clipboard: (!television).then(|| {
            let put: Clipboard = Arc::new(
                |text: &str, is_wanted: &dyn Fn() -> bool| match is_wanted() {
                    true => phone::call("putText", BTreeMap::from([("text", text)])),
                    false => Ok(()),
                },
            );
            put
        }),
        open_link: Some(Arc::new(|link: &str| {
            phone::call("openLink", json!({ "link": link }))
        })),
        ring: (!television).then(|| {
            let ring: Ring = Arc::new(|name: &str| phone::call("ring", json!({ "name": name })));
            ring
        }),
        battery: (!television).then(|| {
            let read: ReadBattery = Arc::new(|| phone::call("battery", ()).ok());
            read
        }),
        television,
        basic: !full,
        metered: Some(Arc::new(|| {
            // Rather one question too many.
            phone::call("isMetered", ()).unwrap_or(true)
        })),
        delivered_to: Some("Downloads/Punch".into()),
        // Nobody controls a phone that way.
        control: None,
        // Only to see it from a computer is of little use, so the basic version
        // does not offer that.
        screen: (!television && full).then(|| {
            let screen: Arc<dyn Display> = Arc::new(Own);
            screen
        }),
        film: (!television).then(|| {
            let film: Arc<dyn Filming> = Arc::new(Own);
            film
        }),
        // Nor does it show what others do.
        notify: None,
        awake: Some(Arc::new(|time: Duration| {
            let millis = u64::try_from(time.as_millis()).unwrap_or(u64::MAX);
            if let Err(error) = phone::call::<()>("stayAwake", json!({ "millis": millis })) {
                tracing::debug!("the phone may sleep: {error:#}");
            }
        })),
    })
}

/// The key of this device, encrypted with a key that never leaves Android
/// Keystore.
struct Vault;

impl SecretStore for Vault {
    fn load(&self) -> anyhow::Result<Option<Zeroizing<Vec<u8>>>> {
        let secret: Option<String> = phone::call("loadSecret", ())?;
        let Some(text) = secret.map(Zeroizing::new) else {
            return Ok(None);
        };
        Ok(Some(Zeroizing::new(STANDARD.decode(&*text)?)))
    }

    fn save(&self, secret: &[u8]) -> anyhow::Result<()> {
        let text = Zeroizing::new(STANDARD.encode(secret));
        phone::call("saveSecret", json!({ "value": &*text }))
    }

    fn delete(&self) -> anyhow::Result<()> {
        phone::call("deleteSecret", ())
    }
}

/// The screen of this phone, for `Screen.kt` and `Fingers.kt`.
struct Own;

/// Enough to read small text, and a slow line can still carry it.
const LONGEST: u32 = 1600;

impl Own {
    fn show(sees: phone::Sees, width: u32, height: u32) -> anyhow::Result<()> {
        *lock(&phone::SCREEN) = Some(sees);
        let size = json!({ "width": width, "height": height });
        let started = phone::call("screenStart", size);
        if started.is_err() {
            lock(&phone::SCREEN).take();
        }
        started
    }
}

impl Filming for Own {
    fn start(&self, film: Film) -> anyhow::Result<bool> {
        Self::show(phone::Sees::Tv(film), tv::WIDTH, tv::HEIGHT)?;
        Ok(phone::call("screenHeard", ()).unwrap_or(false))
    }

    fn fit(&self, width: u32, height: u32) -> anyhow::Result<()> {
        phone::call("screenRoom", json!({ "width": width, "height": height }))
    }

    fn wish(&self, wish: &Wish) -> anyhow::Result<()> {
        Display::wish(self, wish)
    }

    fn stop(&self) {
        Display::stop(self);
    }
}

impl Display for Own {
    fn start(&self, _: &str, screen: PhoneScreen) -> anyhow::Result<()> {
        Self::show(phone::Sees::Computer(screen), LONGEST, LONGEST)
    }

    fn wish(&self, wish: &Wish) -> anyhow::Result<()> {
        match wish {
            Wish::Bits(bits) => phone::call("screenBits", json!({ "bits": bits })),
            Wish::Whole => phone::call("screenWhole", ()),
            Wish::Input(input) => phone::call("screenInput", input),
        }
    }

    fn touches(&self) -> bool {
        phone::call("screenTouches", ()).unwrap_or(false)
    }

    fn types(&self) -> bool {
        phone::call("screenTypes", ()).unwrap_or(false)
    }

    fn stop(&self) {
        lock(&phone::SCREEN).take();
        if let Err(error) = phone::call::<()>("screenStop", ()) {
            tracing::warn!("the screen may still be shown: {error:#}");
        }
    }
}

/// The settings of Android where Punch may be allowed to touch the screen.
pub async fn open_fingers() -> Result<()> {
    phone::ask("openFingers", ()).await
}

/// A key that needs a finger, the face or the screen lock for each use.
struct Finger;

impl UnlockKey for Finger {
    fn public_key(&self) -> anyhow::Result<Vec<u8>> {
        let key: String = phone::call("unlockKey", ())?;
        Ok(STANDARD.decode(key)?)
    }

    fn sign(&self, message: &[u8], computer: &str) -> anyhow::Result<Vec<u8>> {
        let window = WINDOW.borrow().clone();
        let bridge = window.ok_or_else(|| anyhow::anyhow!("open Punch to unlock"))?;
        let message = STANDARD.encode(message);
        let computer = punch_core::safety::visible(computer);
        let with = json!({ "message": message, "computer": computer });
        let signature: Value<String> = bridge.wait("unlock", with)?;
        Ok(STANDARD.decode(signature.value)?)
    }
}

/// The first window of this process.
pub fn open(handle: &AppHandle) -> anyhow::Result<()> {
    let (app, bridge) = parts(handle);
    tauri::async_runtime::spawn(shared(app, bridge));
    window(handle, None)
}

/// An activity that came while the window before it was still there.
static NEXT: Mutex<Option<i32>> = Mutex::new(None);

/// What Tauri says about the windows, on its own thread.
pub fn heard(handle: &AppHandle, event: RunEvent) {
    let opened = match event {
        // Without its window, the app still has to end what runs. `leave` does
        // that, and then ends the app.
        RunEvent::ExitRequested { api, .. } => return api.prevent_exit(),
        // Somebody opened the app, and this process had no window any more.
        RunEvent::ActivityRequested { activity_id, .. } => {
            if handle.get_webview_window(MAIN).is_some() {
                *lock(&NEXT) = Some(activity_id);
                return;
            }
            window(handle, Some(activity_id))
        }
        RunEvent::WindowEvent {
            label,
            event: WindowEvent::Destroyed,
            ..
        } if label == MAIN => {
            WINDOW.send_replace(None);
            match lock(&NEXT).take() {
                Some(activity) => window(handle, Some(activity)),
                None => return,
            }
        }
        _ => return,
    };
    if let Err(error) = opened {
        tracing::error!("the app cannot be opened again: {error:#}");
        // An empty window helps nobody. The app starts again from the beginning.
        let app = parts(handle).0;
        tauri::async_runtime::spawn(async move { leave(&app, true).await });
    }
}

fn window(handle: &AppHandle, activity: Option<i32>) -> anyhow::Result<()> {
    let page = match TELEVISION.load(Ordering::Relaxed) {
        true => "television.html",
        false => "index.html",
    };
    let mut new = WebviewWindowBuilder::new(handle, MAIN, WebviewUrl::App(page.into()));
    if let Some(activity) = activity {
        new = new.activity_id(activity);
    }
    new.on_navigation(pages::is_own)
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
            // What the main page hears is not for the page of a terminal or a pointer.
            window.state::<Listening>().next();
            // Going back leaves a terminal without a word, and so does loading its
            // page again.
            let terminals = window.state::<Terminals>();
            if !page.is_some_and(Page::controls) || terminals.is_started(MAIN) {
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
    WINDOW.send_replace(Some(parts(handle).1));
    Ok(())
}

fn parts(handle: &AppHandle) -> (App, Bridge) {
    let app = handle.state::<App>().inner().clone();
    (app, handle.state::<Bridge>().inner().clone())
}

/// Ask every question with a native dialog, where no script can touch it.
async fn ask_all(app: App, mut events: broadcast::Receiver<Event>) {
    let mut asked: HashMap<String, AbortHandle> = HashMap::new();
    loop {
        let new = match events.recv().await {
            Ok(Event::Question { question }) => vec![question],
            Ok(Event::QuestionClosed { id }) => {
                if let Some(task) = asked.remove(&id) {
                    task.abort();
                }
                unask(&id).await;
                continue;
            }
            Err(RecvError::Lagged(_)) => {
                // Some may have ended without a word.
                for (id, task) in std::mem::take(&mut asked) {
                    task.abort();
                    unask(&id).await;
                }
                app.overview().questions
            }
            Err(RecvError::Closed) => return,
            Ok(_) => continue,
        };
        for question in new {
            let id = question.id.clone();
            asked
                .entry(id)
                .or_insert_with(|| tokio::spawn(ask(app.clone(), question)).abort_handle());
        }
    }
}

/// Say which files came without a question. That is all that a person hears
/// about them while the app is closed.
async fn tell(app: App, mut events: broadcast::Receiver<Event>) {
    let (mut all, mut late) = (Arrivals::default(), app.late());
    // Some may be there already.
    late.mark_changed();
    loop {
        let (sessions, names) = tokio::select! {
            event = events.recv() => match event {
                Ok(Event::Session { session }) => (vec![session], vec![]),
                Ok(_) => continue,
                Err(RecvError::Lagged(_)) => (app.overview().sessions, vec![]),
                Err(RecvError::Closed) => return,
            },
            Ok(()) = late.changed() => (vec![], late.borrow_and_update().clone()),
        };
        // Most events are progress, and asking Android each time would be slow.
        let over = |it: &Session| it.unasked && it.state.is_over();
        if !sessions.iter().any(over) && names.is_empty() {
            continue;
        }
        if !phone::ask("isArrivedShown", ()).await.unwrap_or(false) {
            all.told();
        }
        let new = sessions.iter().filter(|it| all.add(it)).count() > 0;
        if !(all.add_late(names) || new) {
            continue;
        }
        if let Err(error) = phone::ask::<()>("arrived", all.notice()).await {
            tracing::warn!("nobody hears about files that arrived: {error}");
        }
    }
}

/// Nobody has to answer any more.
async fn unask(id: &str) {
    let with = json!({ "id": id });
    let _: Result<()> = phone::ask("forget", &with).await;
    let window = WINDOW.borrow().clone();
    if let Some(bridge) = window {
        let _: Result<()> = bridge.call("unask", with).await;
    }
}

async fn ask(app: App, question: Question) {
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
    let with = async || {
        let warn = app.settings().warn_mobile_data;
        let sheet = match warn && metered().await {
            true => question.sheet_on_mobile_data(),
            false => question.sheet(),
        };
        json!({ "id": question.id, "sheet": sheet, "notice": sheet.notice() })
    };
    // While the app is not visible, a notification says that there is a
    // question. It can only open the app, and never answer.
    let mut window = WINDOW.subscribe();
    let closed = window.borrow().is_none();
    if closed {
        if let Err(error) = phone::ask::<()>("notice", with().await).await {
            tracing::warn!("nobody hears about a question: {error}");
        }
    }
    let bridge = match window.wait_for(|it| it.is_some()).await {
        Ok(bridge) => bridge.clone(),
        Err(_) => return,
    };
    let Some(bridge) = bridge else { return };
    // Only now, because the phone may be on another network than before.
    let said: Result<Said> = bridge.call("ask", with().await).await;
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
}

/// What the permanent notification says.
#[derive(PartialEq)]
enum Shown {
    Nothing,
    /// What runs.
    Running(Notice),
    /// That paired devices reach this phone, or that it is not connected.
    Reachable(bool),
}

/// As long as something runs, or somebody wants to stay reachable, Android lets
/// the app go on without its window, and shows a notification about it.
async fn keep(app: App, mut events: broadcast::Receiver<Event>) {
    let (mut reach, mut ended) = (REACH.subscribe(), ENDED.subscribe());
    let mut shown = Some(Shown::Nothing);
    loop {
        let wanted = *reach.borrow_and_update();
        let all = app.overview();
        let now = match all.notice() {
            Some(notice) => Shown::Running(notice),
            None if wanted => Shown::Reachable(all.online),
            None => Shown::Nothing,
        };
        if shown.as_ref() != Some(&now) {
            let done: Result<()> = match &now {
                Shown::Running(notice) => phone::ask("keep", notice).await,
                Shown::Reachable(online) => phone::ask("wait", json!({ "online": online })).await,
                Shown::Nothing => phone::ask("rest", ()).await,
            };
            if now == Shown::Nothing {
                pause(&app);
            }
            // What did not work is tried again when something changes.
            shown = match done {
                Ok(()) => Some(now),
                Err(error) => {
                    tracing::warn!("this may stop when the app is left: {error}");
                    None
                }
            };
            // Often enough for a person, and Android ignores more than that.
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
        loop {
            tokio::select! {
                it = events.recv() => match it {
                    Err(RecvError::Closed) => return,
                    _ => break,
                },
                _ = reach.changed() => break,
                // Not at once: Android had a reason, and could do it again.
                _ = ended.changed() => shown = None,
            }
        }
    }
}

/// Paired devices reach this phone while the app is visible or something runs.
/// Somebody who only looks up a code elsewhere is back before this ends.
const GRACE: Duration = Duration::from_secs(10);

/// What happens to the app outside its pages.
async fn live(app: App) {
    let Some(mut events) = phone::events() else {
        return;
    };
    while let Some(event) = events.recv().await {
        let reach = *REACH.borrow();
        match event.as_str() {
            "visible" => {
                VISIBLE.send_replace(true);
                start(&app).await;
                // Android may have refused something while nobody saw the app.
                REACH.send_modify(|_| {});
                // Somebody may come from the settings, and have allowed it there.
                if let Ok(on) = app.sends_notifications().await {
                    let _: Result<()> = phone::ask("setMirror", json!({ "on": on })).await;
                }
            }
            "hidden" => {
                VISIBLE.send_replace(false);
                let app = app.clone();
                tokio::spawn(async move {
                    let mut visible = VISIBLE.subscribe();
                    let back = visible.wait_for(|it| *it);
                    let back = tokio::time::timeout(GRACE, back).await.is_ok();
                    if !back {
                        pause(&app);
                    }
                });
            }
            // From the notification
            "stop" => app.stop_all().await,
            // Somebody threw the window away, so nothing that they started may
            // go on without them. Paired devices may still call.
            "gone" if reach => app.stop_all().await,
            "gone" if is_mirror_needed().await => {
                app.stop_all().await;
                pause(&app);
            }
            "gone" => leave(&app, false).await,
            // The switch, the notification or the tile
            "reach" => {
                let on = phone::ask("reach", ()).await.unwrap_or(false);
                REACH.send_replace(on);
                match on {
                    true => start(&app).await,
                    false => pause(&app),
                }
            }
            "ended" => ENDED.send_replace(()),
            // The tile, before anybody agreed to it
            "ask" => {
                let app = app.clone();
                tokio::spawn(async move {
                    if let Ok(true) = app.ask_stay_reachable().await {
                        if let Err(error) = set_reach(true).await {
                            tracing::warn!("this phone does not stay reachable: {error}");
                        }
                    }
                });
            }
            _ => {}
        }
    }
}

/// Other apps on this phone show notifications.
async fn hear(app: App) {
    #[derive(Deserialize)]
    struct Notified {
        key: String,
        app: String,
        title: String,
        text: String,
    }
    let Some(mut all) = phone::notified() else {
        return;
    };
    while let Some(it) = all.recv().await {
        // The error would repeat what it says.
        if let Ok(it) = serde_json::from_str::<Notified>(&it) {
            app.notified(&it.key, &it.app, &it.title, &it.text).await;
        }
    }
}

/// Android only tells Punch about notifications while a computer gets them.
async fn mirror(app: App, mut events: broadcast::Receiver<Event>) {
    let mut told = None;
    loop {
        // What is not known changes nothing.
        if let Ok(on) = app.sends_notifications().await {
            if told != Some(on) {
                let done: Result<()> = phone::ask("setMirror", json!({ "on": on })).await;
                told = done.is_ok().then_some(on);
            }
        }
        loop {
            match events.recv().await {
                Ok(Event::Devices) | Err(RecvError::Lagged(_)) => break,
                Ok(_) => {}
                Err(RecvError::Closed) => return,
            }
        }
    }
}

async fn is_mirror_needed() -> bool {
    phone::ask("isMirrorNeeded", ()).await.unwrap_or(false)
}

pub async fn may_read_notifications() -> Result<bool> {
    phone::ask("mayMirror", ()).await
}

pub async fn open_notifications() -> Result<()> {
    phone::ask("openMirror", ()).await
}

pub async fn feel(app: &App, part: HapticPart, what: Feel) -> Result<()> {
    if !app.settings().haptics.is_on(part) {
        return Ok(());
    }
    phone::ask("feel", json!({ "what": what })).await
}

pub async fn reach() -> Result<Reach> {
    let on = phone::ask("reach", ()).await?;
    let limited = phone::ask("limited", ()).await?;
    Ok(Reach { on, limited })
}

/// Only after a person agreed, or to turn it off.
pub async fn set_reach(on: bool) -> Result<()> {
    phone::ask("setReach", json!({ "on": on })).await
}

pub async fn open_battery() -> Result<()> {
    phone::ask("openBattery", ()).await
}

/// Nothing may go on, so the process ends once the other side knows. Not if
/// somebody wants to stay reachable by then, unless it is `broken`: then it
/// starts again.
async fn leave(app: &App, broken: bool) {
    app.pause();
    app.stop_all().await;
    let ended = async {
        while app.is_busy() {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    };
    let _ = tokio::time::timeout(Duration::from_secs(3), ended).await;
    // Starts the app again if somebody opened it in the meantime. The service
    // and its notification end together with the process.
    let left: Result<()> = phone::ask("leave", json!({ "broken": broken })).await;
    if left.is_err() {
        // `std::process::exit` cleans up what other threads still use, and then
        // Android reports a crash.
        unsafe { libc::_exit(0) }
    }
}

/// Files that other apps share with this one.
async fn shared(app: App, bridge: Bridge) {
    let mut window = WINDOW.subscribe();
    loop {
        // Nothing answers without one.
        if window.wait_for(|it| it.is_some()).await.is_err() {
            return;
        }
        match bridge.call::<Files>("shared", ()).await {
            Ok(mut files) => match files.text.take() {
                Some(text) => match app.offer_text(text) {
                    Ok(()) => {}
                    Err(problem) => app.offer(vec![Err(problem)]),
                },
                None => app.offer(files.pick(&app)),
            },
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
    /// Instead of files.
    #[serde(default)]
    text: Option<String>,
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
    open_control(handle, Page::Terminal, device).await
}

pub async fn open_pointer(handle: &AppHandle, device: &str) -> Result<()> {
    open_control(handle, Page::Pointer, device).await
}

async fn open_control(handle: &AppHandle, page: Page, device: &str) -> Result<()> {
    let (app, _) = parts(handle);
    let device = pages::device(&app, device).await?;
    let window = handle.get_webview_window(MAIN);
    let window = window.ok_or_else(|| pages::other("there is no window"))?;
    let own = window.url().map_err(pages::other)?;
    let terminals = handle.state::<Terminals>();
    terminals.end(MAIN, &app);
    let page = terminals.expect(MAIN, page, device);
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

pub async fn choose_whole_folder(handle: &AppHandle) -> Result<Vec<Picked>> {
    #[derive(Deserialize)]
    struct Chosen {
        folder: Option<Listed>,
    }
    #[derive(Deserialize)]
    struct Listed {
        name: String,
        tree: String,
        files: Vec<Inside>,
        empty: Vec<String>,
        left_out: u32,
    }
    #[derive(Deserialize)]
    struct Inside {
        path: String,
        id: String,
        size: i64,
    }
    let (app, bridge) = parts(handle);
    let Chosen { folder } = bridge.call("chooseFolder", ()).await?;
    let Some(listed) = folder else {
        return Ok(vec![]);
    };
    let tree: Arc<str> = listed.tree.into();
    // Files stay closed until they are read: there can be thousands. All of this
    // comes from another app, so `Folder` checks every path.
    let files = listed.files.into_iter().map(|Inside { path, id, size }| {
        let tree = Arc::clone(&tree);
        let open = move || {
            let with = json!({ "tree": &*tree, "id": id });
            let fd: i32 = phone::call("openInside", with).map_err(std::io::Error::other)?;
            // SAFETY: `Files.kt` detached it, so nothing else closes it.
            Ok(File::from(unsafe { OwnedFd::from_raw_fd(fd) }))
        };
        FolderFile {
            path,
            size: size.try_into().unwrap_or_default(),
            open: Arc::new(open),
        }
    });
    let folder = Folder::new(listed.name, files.collect(), listed.empty, listed.left_out)?;
    Ok(vec![app.pick_folder(folder)?])
}

pub async fn send_clipboard(handle: &AppHandle, device: &str) -> Result<String> {
    let (app, bridge) = parts(handle);
    // Reading it shows a notice of Android, so not for nothing.
    if !app.list_devices().await?.iter().any(|it| it.id == device) {
        let message = "this device is not paired any more";
        return Err(Error::new(Code::Removed, message));
    }
    // Android refuses this while no window of Punch is in front.
    let copied: Value<String> = bridge.call("copied", ()).await?;
    app.send_clipboard(device, copied.value).await
}

/// How many wait for that.
static ASKING: AtomicUsize = AtomicUsize::new(0);

/// What was copied before somebody turned on sharing is not meant for anybody.
/// Nothing is shared until this is dropped, and nothing older after that.
pub struct Forget(AppHandle);

pub fn forget_copied(handle: &AppHandle) -> Forget {
    ASKING.fetch_add(1, Ordering::SeqCst);
    Forget(handle.clone())
}

impl Drop for Forget {
    fn drop(&mut self) {
        let handle = self.0.clone();
        tauri::async_runtime::spawn(async move {
            let forgotten: Result<Value<Option<String>>> =
                parts(&handle).1.call("forgetCopied", ()).await;
            // Otherwise nothing goes until Punch starts again.
            if forgotten.is_ok() {
                ASKING.fetch_sub(1, Ordering::SeqCst);
            }
        });
    }
}

/// For the devices that share the clipboard. Android says which text is secret,
/// and the phone leaves that out, and what it told before.
pub async fn share_copied(handle: &AppHandle) -> Result<()> {
    let (app, bridge) = parts(handle);
    if app.shares_clipboard().await && ASKING.load(Ordering::SeqCst) == 0 {
        let copied: Value<Option<String>> = bridge.call("newlyCopied", ()).await?;
        if let Some(text) = copied.value {
            app.copied(text).await;
        }
    }
    Ok(())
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

pub async fn is_metered(_: &AppHandle) -> bool {
    metered().await
}

async fn metered() -> bool {
    phone::ask("isMetered", ()).await.unwrap_or(false)
}
