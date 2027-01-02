//! TVs with Google Cast: those in this network, and those near paired devices.
//! A computer shows its screen there from a window of its own, and a phone with
//! a session, because the person leaves Punch to show something else.

use crate::phone::{Shown, ONE};
use crate::work::{refusal, Answered, Run};
use crate::{lock, App, Ask, Code, Error, Kind, Result, State};
use punch_core::devices::phone::Wish;
use punch_core::devices::tv::{FarTv, Near, TvHelper, TvRequest};
use punch_core::safety::visible;
use punch_tv::{Codec, Connected, End, Far, FarPackets, Offer, Piece, Show, Tv};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Arc, PoisonError};
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;

const LOOK: Duration = Duration::from_secs(3);
const MOST: usize = 60;
/// Between two times that a paired device looks.
const PAUSE: Duration = Duration::from_secs(4);
/// How often to see whether another device came online.
const AGAIN: Duration = Duration::from_secs(30);
/// Nobody asks for TVs any more after that long without a question.
const LEFT: Duration = Duration::from_secs(20);

/// The TVs in this network. Takes some seconds.
async fn tvs_here(home: &Path) -> Vec<Tv> {
    let mut all = punch_tv::find(LOOK).await;
    all.extend(pretended(home));
    all
}

/// A TV for tests, which can be anywhere. Never in a release.
fn pretended(home: &Path) -> Option<Tv> {
    if !cfg!(debug_assertions) {
        return None;
    }
    // An app on a phone has no environment of its own.
    let file = || std::fs::read_to_string(home.join("test-tv")).ok();
    let address = std::env::var("PUNCH_TEST_TV").ok().or_else(file)?;
    let address = address.trim().parse().ok()?;
    Some(Tv {
        id: "test".into(),
        name: "Test TV".into(),
        model: "Pretended".into(),
        address,
    })
}

/// What a page shows of a TV. Never its address.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Found {
    pub id: String,
    /// **Anybody in that network can say that they are a TV, with any name.**
    pub name: String,
    pub model: String,
    /// The paired device near it, if it is in another network.
    pub through: Option<String>,
}

/// A paired device that looks for TVs near it.
struct Helper {
    name: String,
    tvs: Vec<FarTv>,
    way: Way,
}

type Way = Arc<tokio::sync::Mutex<TvHelper>>;

#[derive(Default)]
pub(crate) struct Tvs {
    found: Vec<Tv>,
    helpers: HashMap<String, Helper>,
    /// Asks the paired devices, as long as somebody looks for TVs.
    asking: Option<JoinHandle<()>>,
    /// When somebody looked last.
    looked: Option<Instant>,
    /// How many are connected. What is shown has the way for itself.
    links: usize,
}

/// A TV that nothing was shown on yet.
pub struct Link {
    pub tv: Connected,
    pub name: String,
    pub through: Option<String>,
    pub held: Held,
}

/// Keeps the way to a TV open. Drop it after the TV.
pub struct Held(App, #[allow(dead_code)] Option<Way>);

impl Drop for Held {
    fn drop(&mut self) {
        lock(&self.0 .0.tvs).links -= 1;
    }
}

impl App {
    /// The TVs in this network, and those that paired devices found near them.
    /// Takes some seconds. The devices stop some time after the last call.
    pub async fn find_tvs(&self) -> Vec<Found> {
        {
            let mut tvs = lock(&self.0.tvs);
            tvs.looked = Some(Instant::now());
            if tvs.asking.is_none() {
                tvs.asking = Some(tokio::spawn(self.clone().ask_helpers()));
            }
        }
        let all = tvs_here(&self.0.home).await;
        let about = |id: &str, name: &str, model: &str, through: Option<&str>| Found {
            id: id.into(),
            name: visible(name),
            model: visible(model),
            through: through.map(visible),
        };
        let mut known: HashSet<String> = all.iter().map(|it| it.id.clone()).collect();
        let mut names: Vec<_> = all
            .iter()
            .map(|it| about(&it.id, &it.name, &it.model, None))
            .collect();
        let mut tvs = lock(&self.0.tvs);
        tvs.looked = Some(Instant::now());
        for helper in tvs.helpers.values() {
            for it in &helper.tvs {
                if known.insert(it.id.clone()) {
                    names.push(about(&it.id, &it.name, &it.model, Some(&helper.name)));
                }
            }
        }
        let found = &mut tvs.found;
        // The page still shows one whose answer was lost this time.
        found.retain(|it| all.iter().all(|new| new.id != it.id));
        found.splice(0..0, all);
        found.truncate(MOST);
        names
    }

    /// Nobody looks any more, so nobody has to help. What is shown goes on.
    pub fn leave_tvs(&self) {
        let mut tvs = lock(&self.0.tvs);
        tvs.helpers.clear();
        if let Some(asking) = tvs.asking.take() {
            asking.abort();
        }
    }

    /// One that [`App::find_tvs`] found. **Ask a person before anything is shown
    /// there, if it is not [real](Connected::is_real).**
    pub async fn connect_tv(&self, id: &str) -> Result<Link> {
        let gone = || Error::new(Code::Unknown, "this TV is not there any more");
        let (tv, far, held) = {
            let mut tvs = lock(&self.0.tvs);
            let tv = tvs.found.iter().find(|it| it.id == id).cloned();
            let far = tvs.helpers.values().find_map(|it| {
                let tv = it.tvs.iter().find(|tv| tv.id == id)?;
                Some((tv.name.clone(), it.name.clone(), it.way.clone()))
            });
            if tv.is_none() && far.is_none() {
                return Err(gone());
            }
            let far = far.filter(|_| tv.is_none());
            tvs.links += 1;
            let held = Held(self.clone(), far.as_ref().map(|it| it.2.clone()));
            (tv, far, held)
        };
        let (connected, name, through) = match (tv, far) {
            (Some(tv), _) => (Connected::to(&tv).await, tv.name, None),
            (None, Some((name, through, way))) => {
                (connect_far(&way, id).await, name, Some(through))
            }
            (None, None) => return Err(gone()),
        };
        let tv = connected.map_err(problem)?;
        Ok(Link {
            tv,
            name,
            through,
            held,
        })
    }

    /// As long as somebody looks, or shows something.
    async fn ask_helpers(self) {
        let nobody = async {
            loop {
                tokio::time::sleep(PAUSE).await;
                let tvs = lock(&self.0.tvs);
                if tvs.links == 0 && tvs.looked.is_none_or(|it| it.elapsed() > LEFT) {
                    return;
                }
            }
        };
        tokio::select! {
            () = nobody => self.leave_tvs(),
            () = self.clone().ask_each_helper() => {}
        }
    }

    /// Asks each paired device once whether it helps.
    async fn ask_each_helper(self) {
        let mut asked = HashSet::new();
        let mut helping = tokio::task::JoinSet::new();
        loop {
            let online = self.online().await.unwrap_or_default();
            let devices = self.list_devices().await.unwrap_or_default();
            for device in devices {
                if online.contains(&device.id) && asked.insert(device.id.clone()) {
                    helping.spawn(self.clone().helped(device.id, device.name));
                }
            }
            while helping.try_join_next().is_some() {}
            tokio::time::sleep(AGAIN).await;
        }
    }

    /// Until the device is gone.
    async fn helped(self, id: String, name: String) {
        let way = match self.tv_helper(&id).await {
            Ok(helper) => Arc::new(tokio::sync::Mutex::new(helper)),
            // Most devices do not allow it, which is no problem.
            Err(error) => return tracing::debug!("no help with TVs: {error}"),
        };
        loop {
            if lock(&self.0.tvs).links == 0 {
                let found = way.lock().await.find().await;
                let mut tvs = lock(&self.0.tvs);
                let Ok(found) = found else {
                    tvs.helpers.remove(&id);
                    return;
                };
                let helper = Helper {
                    name: name.clone(),
                    tvs: found,
                    way: way.clone(),
                };
                tvs.helpers.insert(id.clone(), helper);
            }
            tokio::time::sleep(PAUSE).await;
        }
    }

    /// Ask a paired device for help with the TVs near it.
    pub async fn tv_helper(&self, device: &str) -> Result<TvHelper> {
        let device = self.device(device).await?.id;
        // A relay is too slow for pictures, and not meant for them.
        let context = self.context().with_direct_only(true);
        let caller = self.caller(context).await?;
        // On a task of its own: calling needs more stack than a page's command.
        let calling = tokio::spawn(async move { caller.tv_helper(&device).await });
        Ok(calling.await.map_err(anyhow::Error::from)??)
    }

    /// It only has the permission for that, so nobody is asked.
    pub(crate) async fn help_with_tv(&self, request: TvRequest) {
        let find = || async {
            let tvs = if self.0.options.television {
                // Whoever allowed it meant this one, and not all in the house.
                let here = self.this_device().await;
                let name = here.map(|it| it.name).unwrap_or_default();
                punch_tv::find_own(LOOK, &name).await
            } else {
                tvs_here(&self.0.home).await
            };
            let near = |it: Tv| Near {
                id: it.id,
                name: it.name,
                model: it.model,
                address: it.address,
            };
            tvs.into_iter().map(near).collect()
        };
        if let Err(error) = request.help(&self.context(), find).await {
            tracing::debug!("helping with a TV ended: {error:#}");
        }
    }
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

pub fn problem(error: anyhow::Error) -> Error {
    tracing::warn!("the TV: {error:#}");
    Error::new(Code::NotReachable, error.to_string())
}

// ─── THE SCREEN OF THIS PHONE ────────────────────────────────────────────────

/// What a TV shows at most.
pub const WIDTH: u32 = 1920;
pub const HEIGHT: u32 = 1080;
const FRAMES: u32 = 30;
/// For a whole picture that somebody asked for.
const COMING: Duration = Duration::from_secs(1);

/// What only the system can do. All of it may block, and runs on a thread that is
/// made for that.
pub trait Filming: Send + Sync {
    /// Asks the person once more, in the words of the system, and then begins. An
    /// error means that nothing is shown. Tells whether there is sound. Call
    /// [`Film::end`] when the person or the system has ended it.
    fn start(&self, film: Film) -> anyhow::Result<bool>;

    /// Pictures must not be larger than that from now on. Before, they have at
    /// most [`WIDTH`] x [`HEIGHT`].
    fn fit(&self, width: u32, height: u32) -> anyhow::Result<()>;

    fn wish(&self, wish: &Wish) -> anyhow::Result<()>;

    /// Also while `start` still waits for the person. It may have ended already.
    fn stop(&self);
}

/// One picture as H.264 with start codes, or some sound as Opus with 48 kHz.
pub struct Taken {
    /// It needs none before it, and begins with what a decoder needs to know.
    pub is_whole: bool,
    /// In microseconds. Pictures and sound have the same clock.
    pub time: i64,
    pub data: Vec<u8>,
}

/// Where the system puts what it takes.
#[derive(Clone)]
pub struct Film {
    pub pictures: mpsc::Sender<Taken>,
    pub sounds: mpsc::Sender<Taken>,
    over: watch::Sender<bool>,
}

struct Filmed {
    pictures: mpsc::Receiver<Taken>,
    sounds: mpsc::Receiver<Taken>,
    over: watch::Receiver<bool>,
}

impl Film {
    fn new() -> (Self, Filmed) {
        // A picture that waits is late. The encoder leaves others out meanwhile.
        let (pictures, seen) = mpsc::channel(2);
        let (sounds, heard) = mpsc::channel(10);
        let (over, is_over) = watch::channel(false);
        let here = Self {
            pictures,
            sounds,
            over,
        };
        let there = Filmed {
            pictures: seen,
            sounds: heard,
            over: is_over,
        };
        (here, there)
    }

    /// The person or the system has ended it.
    pub fn end(&self) {
        self.over.send_replace(true);
    }
}

impl Filmed {
    async fn over(over: &mut watch::Receiver<bool>) {
        let _ = over.wait_for(|it| *it).await;
    }

    /// What was taken before the TV is ready is not worth showing.
    async fn forget_until<T>(&mut self, ready: impl std::future::Future<Output = T>) -> Option<T> {
        tokio::pin!(ready);
        loop {
            tokio::select! {
                it = &mut ready => return Some(it),
                () = Self::over(&mut self.over) => return None,
                Some(_) = self.pictures.recv() => {}
                Some(_) = self.sounds.recv() => {}
            }
        }
    }

    /// Until one of them ends it.
    async fn show(mut self, show: &Show, wishes: &mpsc::Sender<Wish>) -> End {
        let mut ticks = tokio::time::interval(Duration::from_millis(20));
        ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        // When a whole picture was wanted, or came.
        let mut whole: Option<Instant> = None;
        let (mut bits, mut told) = (0, Instant::now());
        loop {
            let now = show.now();
            if let Some(end) = now.end {
                return end;
            }
            if !now.key {
                whole = None;
            } else if whole.is_none_or(|it| it.elapsed() > COMING)
                && wishes.try_send(Wish::Whole).is_ok()
            {
                whole = Some(Instant::now());
            }
            let other = now.bits.abs_diff(bits) > bits / 5;
            if other
                && (bits == 0 || told.elapsed() > COMING * 2)
                && wishes.try_send(Wish::Bits(now.bits)).is_ok()
            {
                (bits, told) = (now.bits, Instant::now());
            }
            tokio::select! {
                () = Self::over(&mut self.over) => return End::Stopped,
                // While one waits, the encoder leaves others out.
                Some(it) = self.pictures.recv(), if !now.wait => {
                    if it.is_whole {
                        whole = Some(Instant::now());
                    }
                    show.add(it.piece(punch_tv::Kind::Picture)).await;
                }
                Some(it) = self.sounds.recv() => if show.chosen.sound {
                    show.add(it.piece(punch_tv::Kind::Sound)).await;
                },
                _ = ticks.tick() => {}
            }
        }
    }
}

impl Taken {
    fn piece(self, kind: punch_tv::Kind) -> Piece {
        Piece {
            kind,
            is_key: self.is_whole,
            time: self.time,
            data: self.data,
        }
    }
}

impl App {
    /// Show the screen of this phone on a TV that [`App::find_tvs`] found, after a
    /// question here and one of the system.
    pub fn show_on_tv(&self, id: &str) -> Result<String> {
        let Some(system) = self.0.options.film.clone() else {
            let message = "this device cannot show its screen that way";
            return Err(Error::new(Code::Other, message));
        };
        let one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
        if self.is_screen_taken() {
            let message = "this screen is shown somewhere already";
            return Err(Error::new(Code::Busy, message));
        }
        let tv = id.to_string();
        let work = |run: Run| run.show_on_tv(tv, system);
        let session = self.begin_with(self.context(), Kind::Tv, None, None, work);
        drop(one);
        Ok(session)
    }
}

impl Run {
    async fn show_on_tv(self, id: String, system: Arc<dyn Filming>) -> anyhow::Result<()> {
        self.state(State::Calling);
        let connecting = async { Ok(self.app.connect_tv(&id).await?) };
        let Link {
            tv,
            name,
            through,
            held,
        } = self.context.cancellable(connecting).await?;
        // The one near this TV stays.
        self.app.leave_tvs();
        // Whoever has this name chose it, as a guest does.
        self.update(|it| it.guest = Some(name.clone()));
        let ask = Ask::Tv {
            name,
            through,
            is_real: tv.is_real,
        };
        let answered = self
            .ask(ask, crate::OWN_QUESTION, std::future::pending())
            .await;
        if !matches!(answered, Answered::Yes(_)) {
            return Err(refusal(&answered));
        }
        self.state(State::Calling);

        let (film, mut filmed) = Film::new();
        let start = {
            let system = Arc::clone(&system);
            move || system.start(film)
        };
        let stop = {
            let system = Arc::clone(&system);
            move || system.stop()
        };
        let cancelled = self.context.cancellation_token();
        let gone = async {
            cancelled.cancelled().await;
            anyhow::anyhow!("it was stopped")
        };
        let (sound, guard) = match Shown::begin(start, stop, gone).await {
            Ok(it) => it,
            Err(error) => {
                tracing::debug!("the screen is not shown: {error:#}");
                return Err(refusal(&Answered::No));
            }
        };
        let offer = Offer {
            codecs: vec![Codec::H264],
            sound,
            width: WIDTH,
            height: HEIGHT,
            frames: FRAMES,
        };
        let started = self.context.cancellable(async {
            let starting = filmed.forget_until(Show::start(tv, &offer));
            starting.await.transpose()
        });
        let show = match started.await {
            Ok(Some(show)) => show,
            over => {
                guard.end().await;
                return over.map(drop).map_err(|it| problem(it).into());
            }
        };
        let chosen = &show.chosen;
        if (chosen.width, chosen.height) != (WIDTH, HEIGHT) {
            let (system, width, height) = (Arc::clone(&system), chosen.width, chosen.height);
            let fitting = tokio::task::spawn_blocking(move || system.fit(width, height));
            filmed
                .forget_until(fitting)
                .await
                .transpose()?
                .transpose()?;
        }
        self.met();
        self.state(State::Running);

        // A wish may wait for the system, and the pictures must not wait for it.
        let (wishes, mut todo) = mpsc::channel(8);
        let granting = tokio::task::spawn_blocking(move || {
            while let Some(wish) = todo.blocking_recv() {
                if let Err(error) = system.wish(&wish) {
                    tracing::debug!("the phone did not take something: {error:#}");
                }
            }
        });
        let end = tokio::select! {
            end = filmed.show(&show, &wishes) => end,
            () = cancelled.cancelled() => End::Stopped,
        };
        drop(show);
        drop(held);
        drop(wishes);
        let _ = granting.await;
        guard.end().await;
        match end {
            End::Lost => {
                let message = "the TV does not answer any more";
                Err(Error::new(Code::Lost, message).into())
            }
            End::There | End::Stopped => Ok(()),
        }
    }
}
