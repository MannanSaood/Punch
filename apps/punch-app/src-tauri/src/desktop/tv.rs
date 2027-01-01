//! Shows this computer on a TV. The page of this window captures the screen, and
//! for that the web view asks the person what to show, each time. What it gets
//! goes to the TV with `punch-tv`, and ends with the window.

use super::*;
use punch_tv::{Connected, Kind as PieceKind, Offer, Piece, Show, Tv};
use serde_json::{json, Value};
use std::sync::Arc;

const LABEL: &str = "tv";
const LOOK: Duration = Duration::from_secs(3);
const MOST: usize = 60;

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
        handle.state::<Tvs>().end();
    }
}

/// The TVs in this network. Takes some seconds.
pub async fn tv_find(handle: &AppHandle) -> Result<Value> {
    let tvs = handle.state::<Tvs>();
    // The page was loaded again, or went back.
    tvs.end();
    let mut all = punch_tv::find(LOOK).await;
    all.extend(for_tests());
    let names = all.iter().map(|it| {
        let name = punch_core::safety::visible(&it.name);
        let model = punch_core::safety::visible(&it.model);
        json!({ "id": it.id, "name": name, "model": model })
    });
    let names = names.collect();
    let found = &mut tvs.now().found;
    // The page still shows one whose answer was lost this time.
    found.retain(|it| all.iter().all(|new| new.id != it.id));
    found.splice(0..0, all);
    found.truncate(MOST);
    Ok(names)
}

/// Whether it surely is a TV. If not, [`tv_start`] needs to hear that a person
/// wants it anyway.
pub async fn tv_connect(handle: &AppHandle, id: &str) -> Result<bool> {
    let tvs = handle.state::<Tvs>();
    let number = tvs.end();
    let tv = tvs.now().found.iter().find(|it| it.id == id).cloned();
    let tv = tv.ok_or_else(|| Error::new(Code::Unknown, "this TV is not there any more"))?;
    let connected = Connected::to(&tv).await.map_err(problem)?;
    let is_real = connected.is_real;
    tvs.put(number, Stage::Connected(Box::new(connected)))?;
    Ok(is_real)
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

/// A pretended TV on this computer. Never in a release.
fn for_tests() -> Option<Tv> {
    let address = std::env::var("PUNCH_TEST_TV").ok()?.parse().ok()?;
    cfg!(debug_assertions).then(|| Tv {
        id: "test".into(),
        name: "Test TV".into(),
        model: "Pretended".into(),
        address,
    })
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
