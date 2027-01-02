//! One code for several people at the same time. Either each of them sends files
//! to this device, or all of them get the same ones from it.
//!
//! The code only brings them here. Everybody has a connection of their own, sees
//! nothing of the others, and waits until the person here lets them in. Names are
//! typed by people themselves and prove nothing, so both ends also show words.

use super::devices::pair::{compare, Role};
use super::devices::{checked_name, wire};
use super::direct::{Control, Link};
use super::path::{Start, Watches};
use super::peer::{
    accept_any, exchange, knock, let_in, wait_for_direct, Handshakes, Hello, Hosting, Joined,
    Patience, Polite, Purpose, CLOSE_DECLINED, CLOSE_DONE, CLOSE_FAILED, CONTROL_TIMEOUT,
};
use super::rendezvous::Host;
use super::transfer::{
    check_offer, fetch_files, offer, serve_files, Delivery, FileOffer, OnConflict, Prepared,
    TransferMeta, Wanted,
};
use crate::code::PairingCode;
use crate::{Failure, FailureKind, OperationContext, SessionEvent};
use anyhow::Context;
use iroh::endpoint::{Connection, ConnectionError, RecvStream, SendStream};
use iroh::EndpointId;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use tokio::sync::{mpsc, Notify, OwnedSemaphorePermit, Semaphore};
use tokio::task::JoinSet;

/// How long a code should work. Who is there by then is not disturbed.
pub const CODE_LIFETIME: Duration = Duration::from_secs(10 * 60);
/// At the same time.
pub const MOST_PEOPLE: usize = 16;
/// From knowing where this device is to being connected.
const ON_THE_WAY: Duration = Duration::from_secs(30);
/// To type a name and choose files.
const TIME_TO_CHOOSE: Duration = Duration::from_secs(10 * 60);
/// For the messages that need no person.
const EXCHANGE_TIMEOUT: Duration = Duration::from_secs(20);
/// For a guest to take what it was told through the server.
const FAREWELL: Duration = Duration::from_secs(5);
const LABEL: &str = "punch group words 1";

/// Which way the files go.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Way {
    /// From everybody to the device with the code.
    Collect,
    /// From the device with the code to everybody.
    HandOut,
}

/// What somebody with the code is told before they say who they are. Nothing
/// about the files: they were not let in yet.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct About {
    way: Way,
    /// What the device with the code calls itself.
    name: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    name: String,
    /// Empty unless they are collected.
    files: Vec<FileOffer>,
}

/// Who is not let in gets [`CLOSE_DECLINED`] instead.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Admission {
    /// Empty unless they are handed out.
    files: Vec<FileOffer>,
}

fn same_name(name: String) -> anyhow::Result<String> {
    let strange = "the other device sent an invalid name";
    anyhow::ensure!(
        checked_name(&name).is_ok_and(|checked| checked == name),
        strange
    );
    Ok(name)
}

/// Used by the fuzzers: nothing that another device sends may cause a panic.
#[cfg(any(test, feature = "fuzzing"))]
pub(crate) fn fuzz(data: &[u8]) {
    if let Ok(request) = wire::parse::<Request>(data) {
        let _ = same_name(request.name);
        let _ = check_offer(request.files);
    }
    let _ = wire::parse::<Admission>(data);
}

// ─── Guessing ports ───

/// Guessing a port sends thousands of packets to an address that the guest
/// names. So it waits for a yes, and happens for one guest after the other.
struct Guessing {
    turn: Semaphore,
    /// How often it may still happen for somebody who was not let in yet.
    early: AtomicU32,
}

/// Only for direct connections alone, where nothing can be asked before.
const EARLY_GUESSES: u32 = 3;
/// Iroh nearly always needs less, and then there is nothing to guess.
const WITHOUT_GUESSING: Duration = Duration::from_secs(2);
const GUESSING: Duration = Duration::from_secs(15);

impl Guessing {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            turn: Semaphore::new(1),
            early: AtomicU32::new(EARLY_GUESSES),
        })
    }

    fn allow(self: &Arc<Self>, link: &Arc<Link>, early: bool) {
        let (guessing, link) = (Arc::clone(self), Arc::clone(link));
        tokio::spawn(async move {
            if early {
                let less = |left: u32| left.checked_sub(1);
                if link.direct(WITHOUT_GUESSING).await
                    || (guessing.early)
                        .fetch_update(Ordering::Relaxed, Ordering::Relaxed, less)
                        .is_err()
                {
                    return;
                }
            }
            let Ok(_turn) = guessing.turn.acquire().await else {
                return;
            };
            link.decide_guessing(true);
            link.direct(GUESSING).await;
        });
    }
}

// ─── The device with the code ───────────────────────────────────────────────

/// Somebody who knows the code and is on the way here.
struct Expected {
    place: OwnedSemaphorePermit,
    direct_only: bool,
    /// Opens the router for them. Ends when this is dropped.
    _knocking: JoinSet<()>,
}

/// Those who were told where this device is.
#[derive(Default)]
struct Guests {
    expected: Mutex<HashMap<EndpointId, Expected>>,
    changed: Notify,
}

impl Guests {
    fn add(&self, id: EndpointId, guest: Expected) {
        self.lock().insert(id, guest);
    }

    fn knows(&self, id: &EndpointId) -> bool {
        self.lock().contains_key(id)
    }

    fn take(&self, id: &EndpointId) -> Option<Expected> {
        let found = self.lock().remove(id);
        self.changed.notify_one();
        found
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<EndpointId, Expected>> {
        self.expected.lock().unwrap_or_else(PoisonError::into_inner)
    }

    async fn nobody(&self) {
        while !self.lock().is_empty() {
            self.changed.notified().await;
        }
    }
}

/// The code, and everybody who comes with it. Dropping this ends the code, but
/// not the connections of those who are there.
pub struct GroupHost {
    code: PairingCode,
    arrivals: mpsc::Receiver<anyhow::Result<Arrival>>,
    _gathering: JoinSet<()>,
}

impl GroupHost {
    /// `name` is what the others see of this device. Nobody new gets in after
    /// `lifetime`.
    pub async fn open(
        server: &str,
        way: Way,
        name: &str,
        lifetime: Duration,
        context: &OperationContext,
    ) -> anyhow::Result<Self> {
        let about = About {
            way,
            name: checked_name(name)?,
        };
        let (hosting, host) = Hosting::open(server, Purpose::Group, context)
            .await?
            .for_many()?;
        let code = host.code().clone();
        let (arrived, arrivals) = mpsc::channel(MOST_PEOPLE);
        let mut gathering = JoinSet::new();
        let direct_only = context.is_direct_only();
        gathering.spawn(async move {
            let (endpoint, port) = hosting;
            let guests = Arc::new(Guests::default());
            let guessing = Guessing::new();
            let inviting = invite(host, &endpoint, about, direct_only, &guests);
            let inviting = tokio::time::timeout(lifetime, inviting);
            let accepting = async {
                let mut handshakes = Handshakes::new();
                loop {
                    let knows = |id: &EndpointId| guests.knows(id);
                    let connection = accept_any(&endpoint, &mut handshakes, knows).await?;
                    // Somebody else could not have this key, and it counts once.
                    let Some(guest) = guests.take(&connection.remote_id()) else {
                        continue;
                    };
                    let arrival = Arrival {
                        connection,
                        endpoint: Arc::clone(&endpoint),
                        direct_only: guest.direct_only,
                        way,
                        guessing: Arc::clone(&guessing),
                        place: guest.place,
                        _port: Arc::clone(&port),
                    };
                    if arrived.send(Ok(arrival)).await.is_err() {
                        return anyhow::Ok(());
                    }
                }
            };
            tokio::pin!(accepting);
            let ended = tokio::select! {
                ended = inviting => {
                    // Those who were told where to go may still arrive.
                    tokio::select! {
                        () = guests.nobody() => {}
                        () = tokio::time::sleep(ON_THE_WAY) => {}
                        _ = &mut accepting => {}
                    }
                    ended.unwrap_or(Ok(()))
                }
                broken = &mut accepting => broken,
            };
            if let Err(error) = ended {
                let _ = arrived.send(Err(error)).await;
            }
        });
        Ok(Self {
            code,
            arrivals,
            _gathering: gathering,
        })
    }

    pub fn code(&self) -> &PairingCode {
        &self.code
    }

    /// The next one who came. Nothing once the time of the code is over.
    pub async fn next(&mut self) -> anyhow::Result<Option<Arrival>> {
        self.arrivals.recv().await.transpose()
    }
}

/// Tell everybody who proves to know the code where this device is, one after
/// the other. That takes a moment each, and no person has to do anything.
async fn invite(
    mut host: Host,
    endpoint: &Arc<Polite>,
    about: About,
    direct_only: bool,
    guests: &Arc<Guests>,
) -> anyhow::Result<()> {
    host.hurry();
    let about = serde_json::to_value(about)?;
    let places = Arc::new(Semaphore::new(MOST_PEOPLE));
    loop {
        let place = tokio::select! {
            place = Arc::clone(&places).acquire_owned() => place?,
            error = host.idle() => return Err(error),
        };
        let mut paired = host.accept().await?;
        let telling = exchange(
            &mut paired,
            endpoint,
            Purpose::Group,
            about.clone(),
            direct_only,
        );
        let Some(Hello {
            address,
            direct_only: theirs,
            ..
        }) = telling.await?
        else {
            continue;
        };
        let id = address.id;
        let mut knocking = JoinSet::new();
        let (knocked, waiting) = (Arc::clone(endpoint), Arc::clone(guests));
        knocking.spawn(async move {
            let _ = tokio::time::timeout(ON_THE_WAY, async {
                knock(&knocked, address).await;
                std::future::pending::<()>().await;
            })
            .await;
            // Gives the place to somebody else. This is the last thing that runs
            // here, because it also ends this task.
            waiting.take(&id);
        });
        let guest = Expected {
            place,
            direct_only: direct_only || theirs,
            _knocking: knocking,
        };
        guests.add(id, guest);
        // The next one would push this one out before it has read everything.
        let _ = tokio::time::timeout(FAREWELL, host.until_left()).await;
    }
}

/// Somebody with the code is connected, and has not said anything yet.
pub struct Arrival {
    connection: Connection,
    endpoint: Arc<Polite>,
    direct_only: bool,
    way: Way,
    guessing: Arc<Guessing>,
    place: OwnedSemaphorePermit,
    _port: Arc<JoinSet<()>>,
}

impl std::fmt::Debug for Arrival {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Arrival")
    }
}

impl Arrival {
    /// Wait until they have said who they are and what they want. What happens
    /// with their connection is told to `context`.
    pub async fn meet(self, context: OperationContext) -> anyhow::Result<Person> {
        let connection = self.connection.clone();
        let met = context.cancellable(self.listen(context.clone())).await;
        if met.is_err() {
            connection.close(CLOSE_FAILED.into(), b"stopped");
        }
        met
    }

    async fn listen(self, context: OperationContext) -> anyhow::Result<Person> {
        let connection = self.connection;
        let control = tokio::time::timeout(CONTROL_TIMEOUT, Control::accept(&connection));
        let control = control
            .await
            .context("the other device did not answer in time")??;
        let start = Start {
            purpose: Purpose::Group,
            hosting: true,
            connect_time: None,
            control: Some(control),
            direct_only: self.direct_only,
            device: String::new(),
        };
        let mut watches = Watches::default();
        let link = watches.add(&connection, &self.endpoint, &context, start);
        if self.direct_only {
            self.guessing.allow(&link, true);
        }
        wait_for_direct(
            &connection,
            &link,
            self.direct_only,
            Patience::None,
            &context,
        )
        .await?;
        let meeting = async {
            let (mut send, mut recv) = connection.open_bi().await?;
            let words = compare(&connection, Role::Host, LABEL, &mut send, &mut recv).await?;
            anyhow::Ok((send, recv, words))
        };
        let (send, mut recv, words) = tokio::time::timeout(EXCHANGE_TIMEOUT, meeting)
            .await
            .context("the other device did not answer in time")??;
        let request = wire::recv::<Request>(&mut recv);
        let request = tokio::time::timeout(TIME_TO_CHOOSE, request)
            .await
            .context("the other person did not choose anything in time")?
            .map_err(|error| match connection.close_reason() {
                Some(_) => Failure::new(FailureKind::Lost, "the other person left").into(),
                None => error,
            })?;
        let files = match self.way {
            Way::Collect => check_offer(request.files)?,
            Way::HandOut => vec![],
        };
        Ok(Person {
            name: same_name(request.name)?,
            files,
            words,
            way: self.way,
            direct_only: self.direct_only,
            guessing: self.guessing,
            connection,
            send,
            watches,
            link,
            context,
            _place: self.place,
            _endpoint: self.endpoint,
            _port: self._port,
        })
    }
}

/// Somebody who waits to be let in.
pub struct Person {
    name: String,
    files: Vec<TransferMeta>,
    words: Vec<&'static str>,
    way: Way,
    direct_only: bool,
    guessing: Arc<Guessing>,
    connection: Connection,
    send: SendStream,
    watches: Watches,
    link: Arc<Link>,
    context: OperationContext,
    _place: OwnedSemaphorePermit,
    _endpoint: Arc<Polite>,
    _port: Arc<JoinSet<()>>,
}

impl Person {
    /// What they typed. Anybody can type any name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Their device shows the same ones, unless somebody is in between.
    pub fn words(&self) -> &[&'static str] {
        &self.words
    }

    /// What they want to send, if files are collected.
    pub fn files(&self) -> &[TransferMeta] {
        &self.files
    }

    /// Their key, which is another one each time, for the local safety log.
    pub fn id(&self) -> String {
        self.connection.remote_id().to_string()
    }

    /// Resolves when an answer no longer matters.
    pub async fn gone(&self) {
        self.connection.closed().await;
    }

    pub async fn decline(self) {
        self.connection.close(CLOSE_DECLINED.into(), b"declined");
        self.watches.settle().await;
    }

    /// Let them in and take the chosen files.
    pub async fn take(mut self, folder: &Path, chosen: &[usize]) -> anyhow::Result<Vec<PathBuf>> {
        anyhow::ensure!(self.way == Way::Collect, "nothing is collected");
        let taken = async {
            let wanted = Wanted::new(&self.files, chosen, folder, OnConflict::KeepBoth)?;
            let_in(&self.connection);
            self.guessing.allow(&self.link, false);
            let yes = Admission { files: vec![] };
            let context = &self.context;
            let admitting = wire::send(&mut self.send, &yes);
            context.cancellable(admitting).await?;
            let fetching = fetch_files(&wanted, &self.connection, context);
            fetching.await
        }
        .await;
        self.leave(taken.is_ok()).await;
        taken
    }

    /// Let them in and offer them the files. They choose what they want.
    pub async fn give(mut self, files: &Prepared) -> anyhow::Result<()> {
        anyhow::ensure!(self.way == Way::HandOut, "nothing is handed out");
        let files = &*files.0;
        let given = async {
            self.guessing.allow(&self.link, false);
            let yes = Admission {
                files: offer(&files.metas()),
            };
            let context = &self.context;
            let admitting = async {
                wire::send(&mut self.send, &yes).await?;
                wait_for_direct(
                    &self.connection,
                    &self.link,
                    self.direct_only,
                    files.patience(),
                    context,
                )
                .await
            };
            context.cancellable(admitting).await?;
            served(serve_files(files, &self.connection, context).await?)
        }
        .await;
        self.leave(given.is_ok()).await;
        given
    }

    async fn leave(self, well: bool) {
        let (code, reason): (u32, &[u8]) = match well {
            true => (CLOSE_DONE, b"done"),
            false => (CLOSE_FAILED, b"stopped"),
        };
        self.connection.close(code.into(), reason);
        self.watches.settle().await;
    }
}

fn served(delivery: Delivery) -> anyhow::Result<()> {
    match delivery {
        Delivery::Delivered => Ok(()),
        Delivery::Declined => anyhow::bail!(Failure::new(
            FailureKind::Declined,
            "the other person declined the files"
        )),
        Delivery::Interrupted => anyhow::bail!(Failure::new(
            FailureKind::Lost,
            "the connection was lost; use the code again to start once more"
        )),
    }
}

// ─── Everybody else ─────────────────────────────────────────────────────────

/// Somebody who entered the code, and has not told anything about themselves.
pub struct GroupGuest {
    joined: Joined<About>,
    context: OperationContext,
}

impl GroupGuest {
    pub(crate) fn new(joined: Joined<About>, context: OperationContext) -> anyhow::Result<Self> {
        same_name(joined.details.name.clone())?;
        Ok(Self { joined, context })
    }

    pub fn way(&self) -> Way {
        self.joined.details.way
    }

    /// What the device with the code calls itself.
    pub fn host(&self) -> &str {
        &self.joined.details.name
    }

    /// Connect, so that the words are known. Nobody there is asked anything yet.
    pub async fn meet(self) -> anyhow::Result<Visit> {
        let connection = self.joined.connect(&self.context).await?;
        let meeting = async {
            let (mut send, mut recv) = connection.accept_bi().await?;
            let words = compare(&connection, Role::Guest, LABEL, &mut send, &mut recv).await?;
            anyhow::Ok((send, recv, words))
        };
        let met = self
            .context
            .cancellable(async {
                tokio::time::timeout(EXCHANGE_TIMEOUT, meeting)
                    .await
                    .context("the other device did not answer in time")?
            })
            .await;
        match met {
            Ok((send, recv, words)) => Ok(Visit {
                joined: self.joined,
                context: self.context,
                connection,
                send,
                recv,
                words,
            }),
            Err(error) => {
                connection.close(CLOSE_FAILED.into(), b"stopped");
                self.joined.close().await;
                Err(error)
            }
        }
    }
}

/// Connected to the device with the code.
pub struct Visit {
    joined: Joined<About>,
    context: OperationContext,
    connection: Connection,
    send: SendStream,
    recv: RecvStream,
    words: Vec<&'static str>,
}

impl Visit {
    /// The person there sees the same ones, unless somebody is in between.
    pub fn words(&self) -> &[&'static str] {
        &self.words
    }

    /// Resolves if they stop waiting.
    pub async fn gone(&self) {
        self.connection.closed().await;
    }

    /// Ask to be let in with these files, and send those that are wanted.
    pub async fn send(mut self, name: &str, files: &Prepared) -> anyhow::Result<()> {
        let files = &*files.0;
        let sent = async {
            anyhow::ensure!(self.joined.details.way == Way::Collect, "nothing is wanted");
            self.ask(name, offer(&files.metas())).await?;
            self.joined
                .prefer_direct(&self.connection, files.patience(), &self.context)
                .await?;
            served(serve_files(files, &self.connection, &self.context).await?)
        }
        .await;
        self.leave(sent.is_ok()).await;
        sent
    }

    /// Ask to be let in, and wait for what the others get too.
    pub async fn receive(mut self, name: &str) -> anyhow::Result<Gift> {
        let asked = async {
            anyhow::ensure!(
                self.joined.details.way == Way::HandOut,
                "nothing is handed out"
            );
            check_offer(self.ask(name, vec![]).await?)
        }
        .await;
        match asked {
            Ok(files) => Ok(Gift { visit: self, files }),
            Err(error) => {
                self.leave(false).await;
                Err(error)
            }
        }
    }

    async fn ask(&mut self, name: &str, files: Vec<FileOffer>) -> anyhow::Result<Vec<FileOffer>> {
        let request = Request {
            name: checked_name(name)?,
            files,
        };
        let asking = async {
            wire::send(&mut self.send, &request).await?;
            wire::recv::<Admission>(&mut self.recv).await
        };
        let answer = self.context.cancellable(asking).await;
        let admission = answer.map_err(|error| match self.connection.close_reason() {
            Some(ConnectionError::ApplicationClosed(close))
                if close.error_code == CLOSE_DECLINED.into() =>
            {
                Failure::new(FailureKind::Declined, "the other person did not let you in").into()
            }
            Some(_) => Failure::new(FailureKind::Lost, "the other device did not wait").into(),
            None => error,
        })?;
        self.joined.allow_guessing();
        self.context.emit(SessionEvent::State {
            state: "accepted".into(),
        });
        Ok(admission.files)
    }

    pub async fn leave(self, well: bool) {
        let (code, reason): (u32, &[u8]) = match well {
            true => (CLOSE_DONE, b"done"),
            false => (CLOSE_FAILED, b"stopped"),
        };
        self.connection.close(code.into(), reason);
        self.joined.close().await;
    }
}

/// Files that are handed out. Look at them, then accept or decline.
pub struct Gift {
    visit: Visit,
    files: Vec<TransferMeta>,
}

impl Gift {
    pub fn files(&self) -> &[TransferMeta] {
        &self.files
    }

    /// The key of the sender, for the local safety log.
    pub fn sender_id(&self) -> String {
        self.visit.joined.peer_id()
    }

    /// Resolves when an answer no longer matters.
    pub async fn gone(&self) {
        self.visit.gone().await;
    }

    pub async fn accept(self, folder: &Path, chosen: &[usize]) -> anyhow::Result<Vec<PathBuf>> {
        let visit = self.visit;
        let fetched = async {
            let wanted = Wanted::new(&self.files, chosen, folder, OnConflict::KeepBoth)?;
            fetch_files(&wanted, &visit.connection, &visit.context).await
        }
        .await;
        visit.leave(fetched.is_ok()).await;
        fetched
    }

    pub async fn decline(self) {
        let connection = self.visit.connection;
        connection.close(CLOSE_DECLINED.into(), b"declined");
        self.visit.joined.close().await;
    }
}
