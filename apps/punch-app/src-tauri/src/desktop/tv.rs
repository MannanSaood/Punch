//! Shows this computer on a TV. The page of this window captures the screen, and
//! for that the web view asks the person what to show, each time. What it gets
//! goes to the TV with `punch-tv`, and ends with the window.
//!
//! A TV in another network needs a paired device near it. While the window is
//! open, those that allow it look for TVs as well.

use super::*;
use punch_core::devices::tv::{FarTv, TvHelper};
use punch_tv::{Connected, Far, FarPackets, Kind as PieceKind, Offer, Piece, Show, Tv};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use tauri::async_runtime::JoinHandle;

const LABEL: &str = "tv";
const MOST: usize = 60;
/// Between two times that somebody looks.
const PAUSE: Duration = Duration::from_secs(4);
/// How often to see whether another device came online.
const AGAIN: Duration = Duration::from_secs(30);

/// A paired device that looks for TVs near it.
struct Helper {
    name: String,
    tvs: Vec<FarTv>,
    way: Arc<tokio::sync::Mutex<TvHelper>>,
}

#[derive(Default)]
enum Stage {
    #[default]
    Nothing,
    Connected(Box<Connected>),
    Shows(Arc<Show>),
}

#[derive(Default)]
struct Now {
    found: Vec<Tv>,
    helpers: HashMap<String, Helper>,
    /// Looks for them.
    asking: Option<JoinHandle<()>>,
    stage: Stage,
    /// Goes up when everything before it is not wanted any more.
    number: u64,
}

#[derive(Default)]
pub struct Tvs(Mutex<Now>);

impl Tvs {
    fn now(&self) -> std::sync::MutexGuard<'_, Now> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Ends whatever is there, also what only starts. Returns the new number.
    fn end(&self) -> u64 {
        let mut now = self.now();
        now.number += 1;
        now.stage = Stage::Nothing;
        now.number
    }

    /// The window is gone, so nobody has to help any more.
    fn close(&self) {
        self.end();
        let mut now = self.now();
        now.helpers.clear();
        if let Some(asking) = now.asking.take() {
            asking.abort();
        }
    }

    /// Unless it was ended meanwhile.
    fn put(&self, number: u64, stage: Stage) -> Result<()> {
        let mut now = self.now();
        if now.number != number {
            return Err(Error::new(Code::Unknown, "this was ended"));
        }
        now.stage = stage;
        Ok(())
    }
}

/// Call it from an async task, see [`sign::update`].
pub async fn open_tv(handle: &AppHandle) -> Result<()> {
    if let Some(window) = handle.get_webview_window(LABEL) {
        let _ = window.unminimize();
        return window.set_focus().map_err(pages::other);
    }
    let opened = window(handle, LABEL, "tv.html")
        .title("Show on a TV")
        .inner_size(560.0, 620.0)
        .min_inner_size(400.0, 420.0)
        .build();
    opened.map(drop).map_err(pages::other)
}

/// The window is gone.
pub fn closed(handle: &AppHandle, label: &str) {
    if label == LABEL {
        handle.state::<Tvs>().close();
    }
}

/// Asks each paired device once whether it helps, for as long as the window is open.
async fn ask_all(handle: AppHandle) {
    let app = app(&handle);
    let mut asked = HashSet::new();
    let mut helping = tokio::task::JoinSet::new();
    loop {
        let online = app.online().await.unwrap_or_default();
        let devices = app.list_devices().await.unwrap_or_default();
        for device in devices {
            if online.contains(&device.id) && asked.insert(device.id.clone()) {
                helping.spawn(helped(handle.clone(), device.id, device.name));
            }
        }
        while helping.try_join_next().is_some() {}
        tokio::time::sleep(AGAIN).await;
    }
}

/// Until the device is gone.
async fn helped(handle: AppHandle, id: String, name: String) {
    let way = match app(&handle).tv_helper(&id).await {
        Ok(helper) => Arc::new(tokio::sync::Mutex::new(helper)),
        // Most devices do not allow it, which is no problem.
        Err(error) => return tracing::debug!("no help with TVs: {error}"),
    };
    let tvs = handle.state::<Tvs>();
    loop {
        // Not while something is shown, which has the way for itself.
        if matches!(tvs.now().stage, Stage::Nothing) {
            let found = way.lock().await.find().await;
            let mut now = tvs.now();
            let Ok(found) = found else {
                now.helpers.remove(&id);
                return;
            };
            let helper = Helper {
                name: name.clone(),
                tvs: found,
                way: way.clone(),
            };
            now.helpers.insert(id.clone(), helper);
        }
        tokio::time::sleep(PAUSE).await;
    }
}

/// The TVs in this network, and those that others found. Takes some seconds.
pub async fn tv_find(handle: &AppHandle) -> Result<Value> {
    let tvs = handle.state::<Tvs>();
    // The page was loaded again, or went back.
    tvs.end();
    if tvs.now().asking.is_none() {
        let asking = tauri::async_runtime::spawn(ask_all(handle.clone()));
        tvs.now().asking = Some(asking);
    }
    let all = punch_app::tv::tvs_here().await;
    let clean = punch_core::safety::visible;
    let about = |id: &str, name: &str, model: &str, through: Option<&str>| json!({ "id": id, "name": clean(name), "model": clean(model), "through": through });
    let mut known: HashSet<String> = all.iter().map(|it| it.id.clone()).collect();
    let mut names: Vec<_> = all
        .iter()
        .map(|it| about(&it.id, &it.name, &it.model, None))
        .collect();
    let mut now = tvs.now();
    for helper in now.helpers.values() {
        for it in &helper.tvs {
            if known.insert(it.id.clone()) {
                names.push(about(&it.id, &it.name, &it.model, Some(&helper.name)));
            }
        }
    }
    let found = &mut now.found;
    // The page still shows one whose answer was lost this time.
    found.retain(|it| all.iter().all(|new| new.id != it.id));
    found.splice(0..0, all);
    found.truncate(MOST);
    Ok(names.into())
}

/// Whether it surely is a TV. If not, [`tv_start`] needs to hear that a person
/// wants it anyway.
pub async fn tv_connect(handle: &AppHandle, id: &str) -> Result<bool> {
    let tvs = handle.state::<Tvs>();
    let number = tvs.end();
    let (tv, way) = {
        let now = tvs.now();
        let tv = now.found.iter().find(|it| it.id == id).cloned();
        let mut helpers = now.helpers.values();
        let helper = helpers.find(|it| it.tvs.iter().any(|tv| tv.id == id));
        (tv, helper.map(|it| it.way.clone()))
    };
    let connected = match (tv, way) {
        (Some(tv), _) => Connected::to(&tv).await,
        (None, Some(way)) => connect_far(&way, id).await,
        _ => return Err(Error::new(Code::Unknown, "this TV is not there any more")),
    };
    let connected = connected.map_err(problem)?;
    let is_real = connected.is_real;
    tvs.put(number, Stage::Connected(Box::new(connected)))?;
    Ok(is_real)
}

async fn connect_far(way: &tokio::sync::Mutex<TvHelper>, id: &str) -> anyhow::Result<Connected> {
    let through = way.lock().await.connect(id).await?;
    let packets = FarPackets {
        port: through.port,
        send: through.send,
        receive: through.receive,
    };
    let stream = Box::new(through.stream);
    Connected::through(Far { stream, packets }).await
}

pub async fn tv_start(handle: &AppHandle, offer: Value, sure: bool) -> Result<Value> {
    let offer: Offer = serde_json::from_value(offer).map_err(pages::other)?;
    let tvs = handle.state::<Tvs>();
    let (number, connected) = {
        let mut now = tvs.now();
        match std::mem::take(&mut now.stage) {
            Stage::Connected(it) if it.is_real || sure => (now.number, *it),
            _ => return Err(Error::new(Code::NotAllowed, "this is not connected")),
        }
    };
    let show = Show::start(connected, &offer).await.map_err(problem)?;
    let chosen = serde_json::to_value(&show.chosen).map_err(pages::other)?;
    tvs.put(number, Stage::Shows(Arc::new(show)))?;
    Ok(chosen)
}

/// Pictures and sound, and how to go on after them.
pub async fn tv_add(handle: &AppHandle, pieces: &[u8]) -> Result<Value> {
    let show = match &handle.state::<Tvs>().now().stage {
        Stage::Shows(it) => it.clone(),
        _ => return Err(Error::new(Code::Unknown, "nothing is shown")),
    };
    let mut now = show.now();
    for piece in read(pieces).ok_or_else(|| pages::other("these are no pictures"))? {
        now = show.add(piece).await;
    }
    serde_json::to_value(now).map_err(pages::other)
}

pub fn tv_stop(handle: &AppHandle) -> Result<()> {
    handle.state::<Tvs>().end();
    Ok(())
}

fn problem(error: anyhow::Error) -> Error {
    tracing::warn!("the TV: {error:#}");
    Error::new(Code::NotReachable, error.to_string())
}

/// For each: how long it is, what it is (1 for sound, 2 for a whole picture), and
/// the time in microseconds. `tv/pieces.ts` writes it.
fn read(mut all: &[u8]) -> Option<Vec<Piece>> {
    let mut pieces = vec![];
    while !all.is_empty() {
        let (length, rest) = all.split_first_chunk()?;
        let (what, rest) = rest.split_first()?;
        let (time, rest) = rest.split_first_chunk()?;
        let (data, rest) = rest.split_at_checked(u32::from_le_bytes(*length) as usize)?;
        let kind = match what & 1 {
            1 => PieceKind::Sound,
            _ => PieceKind::Picture,
        };
        pieces.push(Piece {
            kind,
            is_key: what & 2 != 0,
            time: i64::from_le_bytes(*time),
            data: data.to_vec(),
        });
        all = rest;
    }
    Some(pieces)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pieces_of_the_page() {
        let mut all = vec![3, 0, 0, 0, 2, 64, 226, 1, 0, 0, 0, 0, 0, 7, 8, 9];
        all.extend([0, 0, 0, 0, 1, 255, 255, 255, 255, 255, 255, 255, 255]);
        let pieces = read(&all).unwrap();
        let [picture, sound] = &pieces[..] else {
            panic!("{}", pieces.len())
        };
        assert!(picture.kind == PieceKind::Picture && picture.is_key);
        assert_eq!(
            (picture.time, picture.data.as_slice()),
            (123_456, &[7, 8, 9][..])
        );
        assert!(sound.kind == PieceKind::Sound && !sound.is_key);
        assert_eq!((sound.time, sound.data.len()), (-1, 0));
        for end in (1..all.len()).filter(|it| *it != 16) {
            assert!(read(&all[..end]).is_none(), "{end}");
        }
    }

    #[test]
    fn what_was_ended_does_not_come_back() {
        let tvs = Tvs::default();
        let number = tvs.end();
        assert!(tvs.put(number, Stage::Nothing).is_ok());
        tvs.end();
        assert!(tvs.put(number, Stage::Nothing).is_err());
    }
}
