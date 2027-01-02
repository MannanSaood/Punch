//! Showing a screen on a TV that is near a paired device, and not near this one.
//! That device looks for TVs in its network, and passes everything on between
//! one of them and the caller.
//!
//! What it passes on is encrypted between the caller and the TV, so it cannot
//! see it. The caller cannot choose any other address there than those of TVs
//! that were found.

use super::reach::{relayed, while_allowed, Asked, Called, Caller, Request, UNEXPECTED};
use super::{wire, DeviceInfo};
use crate::internal::live::{set_live, ANSWERS, PICTURES};
use crate::OperationContext;
use anyhow::Context;
use bytes::Bytes;
use iroh::endpoint::{Connection, RecvStream, SendStream};
use serde::{Deserialize, Serialize};
use std::future::Future;
use std::net::{IpAddr, SocketAddr};
use std::time::Duration;
use tokio::io::Join;
use tokio::net::{TcpStream, UdpSocket};
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinSet;
use tokio::time::timeout;

/// For the caller to open a stream, which it does at once.
const OPENING: Duration = Duration::from_secs(10);
const CONNECTING: Duration = Duration::from_secs(5);
/// Looking for TVs takes a few seconds.
const ANSWERING: Duration = Duration::from_secs(20);
/// Without a TV, and without looking for one.
const IDLE: Duration = Duration::from_secs(60);
const MOST: usize = 30;
const LONGEST_NAME: usize = 300;
/// Fits into a datagram on any way.
const LONGEST_PACKET: usize = 1100;
/// Bytes that wait to go out. More of them would only arrive too late.
const WAITING: usize = 48 * 1024;

/// A TV in the network of this device.
#[derive(Debug, Clone)]
pub struct Near {
    pub id: String,
    pub name: String,
    pub model: String,
    pub address: SocketAddr,
}

/// The same for a device in another network. All of it can be anything.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FarTv {
    pub id: String,
    pub name: String,
    pub model: String,
}

impl FarTv {
    fn is_possible(&self) -> bool {
        let all = [&self.id, &self.name, &self.model];
        all.iter().all(|it| it.len() <= LONGEST_NAME)
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "say", rename_all = "snake_case", deny_unknown_fields)]
enum FromCaller {
    Find,
    /// Ends the connection with another TV.
    Connect {
        id: String,
    },
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "say", rename_all = "snake_case", deny_unknown_fields)]
enum FromHelper {
    Found {
        tvs: Vec<FarTv>,
    },
    /// The streams for this TV start with that number.
    Connected {
        number: u32,
    },
    NotThere,
}

/// The first message of a stream for a TV. Without a port, the rest is what goes
/// to the TV and comes from it. With one, packets go to this port from now on.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ForTv {
    number: u32,
    port: Option<u16>,
}

// ─── NEAR THE TV ─────────────────────────────────────────────────────────────

/// A paired device wants to show something on a TV near this one.
pub struct TvRequest {
    pub(super) asked: Asked,
}

impl TvRequest {
    pub fn device(&self) -> DeviceInfo {
        DeviceInfo::from(&self.asked.session.device)
    }

    /// This program does not help with that.
    pub async fn turn_away(self) {
        self.asked.turn_away().await;
    }

    /// Helps until the other device leaves or may not do that any more. `find`
    /// looks for TVs, and **must only return addresses in the local network**.
    pub async fn help<F>(
        mut self,
        context: &OperationContext,
        find: impl Fn() -> F,
    ) -> anyhow::Result<()>
    where
        F: Future<Output = Vec<Near>>,
    {
        self.asked.session.only_direct();
        let session = self.asked.let_in().await?;
        let connection = session.connection.clone();
        set_live(&connection, ANSWERS);
        let helping = async {
            tokio::select! {
                _ = connection.closed() => Ok(()),
                () = relayed(&connection) => Err(anyhow::anyhow!("the direct path was lost")),
                done = help(&connection, find) => done,
            }
        };
        let helping = session.context.cancellable(helping);
        let helping = context.cancellable(helping);
        let done = while_allowed(&session.pass(), &connection, helping).await;
        connection.close(0u32.into(), b"ended");
        session.close().await;
        done
    }
}

async fn help<F>(connection: &Connection, find: impl Fn() -> F) -> anyhow::Result<()>
where
    F: Future<Output = Vec<Near>>,
{
    let opened = timeout(OPENING, connection.accept_bi()).await;
    let (mut send, mut recv) = opened.context("the other device did not begin")??;
    let mut found: Vec<Near> = vec![];
    let mut number = 0;
    // Ends with this.
    let mut passing = JoinSet::new();
    loop {
        let said = {
            let hearing = wire::recv::<FromCaller>(&mut recv);
            tokio::pin!(hearing);
            loop {
                tokio::select! {
                    said = &mut hearing => break said?,
                    Some(_) = passing.join_next() => {}
                    () = tokio::time::sleep(IDLE), if passing.is_empty() => return Ok(()),
                }
            }
        };
        let answer = match said {
            FromCaller::Find => {
                let new = find().await;
                // The answer of one can be lost, and the caller still shows it.
                found.retain(|it| new.iter().all(|other| other.id != it.id));
                let tvs = new.iter().take(MOST).map(|it| FarTv {
                    id: it.id.clone(),
                    name: it.name.clone(),
                    model: it.model.clone(),
                });
                let tvs = tvs.filter(FarTv::is_possible).collect();
                found.splice(0..0, new);
                found.truncate(MOST * 2);
                FromHelper::Found { tvs }
            }
            FromCaller::Connect { id } => {
                passing.shutdown().await;
                number += 1;
                match connect(&found, &id).await {
                    Ok(tv) => {
                        let connection = connection.clone();
                        passing.spawn(async move {
                            if let Err(error) = pass_on(&connection, number, tv).await {
                                tracing::debug!("nothing more goes to the TV: {error:#}");
                            }
                        });
                        FromHelper::Connected { number }
                    }
                    Err(error) => {
                        tracing::debug!("the TV near this device: {error:#}");
                        FromHelper::NotThere
                    }
                }
            }
        };
        wire::send(&mut send, &answer).await?;
    }
}

async fn connect(found: &[Near], id: &str) -> anyhow::Result<TcpStream> {
    let tv = found.iter().find(|it| it.id == id);
    let tv = tv.context("nobody found this TV")?;
    let tcp = timeout(CONNECTING, TcpStream::connect(tv.address)).await??;
    tcp.set_nodelay(true)?;
    Ok(tcp)
}

async fn pass_on(connection: &Connection, number: u32, mut tv: TcpStream) -> anyhow::Result<()> {
    let ip = tv.peer_addr()?.ip();
    let (mut stream, port) = timeout(OPENING, opened(connection, number)).await??;
    anyhow::ensure!(port.is_none(), UNEXPECTED);
    let packets = async {
        let (_stream, port) = opened(connection, number).await?;
        pass_packets(connection, ip, port.context(UNEXPECTED)?).await
    };
    tokio::select! {
        done = tokio::io::copy_bidirectional(&mut stream, &mut tv) => done.map(drop)?,
        done = packets => done?,
    }
    Ok(())
}

/// The next stream for this TV. There may still be some for an earlier one.
async fn opened(
    connection: &Connection,
    number: u32,
) -> anyhow::Result<(Join<RecvStream, SendStream>, Option<u16>)> {
    loop {
        let (send, mut recv) = connection.accept_bi().await?;
        let first = timeout(OPENING, wire::recv::<ForTv>(&mut recv)).await??;
        if first.number == number {
            return Ok((tokio::io::join(recv, send), first.port));
        }
    }
}

async fn pass_packets(connection: &Connection, tv: IpAddr, port: u16) -> anyhow::Result<()> {
    anyhow::ensure!(port >= 1024, "a TV does not listen there");
    let any: IpAddr = match tv {
        IpAddr::V4(_) => [0; 4].into(),
        IpAddr::V6(_) => [0; 16].into(),
    };
    let socket = UdpSocket::bind((any, 0)).await?;
    // From here on, packets of others do not get in.
    socket.connect((tv, port)).await?;
    let there = async {
        loop {
            let packet = connection.read_datagram().await?;
            // An error is about an earlier packet.
            let _ = socket.send(&packet).await;
        }
    };
    let back = async {
        let mut packet = [0; 2048];
        loop {
            match socket.recv(&mut packet).await {
                Ok(length) if length <= LONGEST_PACKET => {
                    let packet = Bytes::copy_from_slice(&packet[..length]);
                    connection.send_datagram(packet)?;
                }
                Ok(_) => {}
                // Windows says here that nobody listens there. So do not hurry.
                Err(_) => tokio::time::sleep(Duration::from_millis(20)).await,
            }
        }
    };
    tokio::select! {
        done = there => done,
        done = back => done,
    }
}

// ─── FAR FROM THE TV ─────────────────────────────────────────────────────────

/// A paired device that looks for TVs, and passes on what goes to one of them.
/// Ends when dropped.
pub struct TvHelper {
    called: Option<Called>,
    send: SendStream,
    recv: RecvStream,
}

/// A way to a TV. It ends with the stream.
pub struct Through {
    /// The connection with the TV, as it comes: not encrypted for it yet.
    pub stream: Join<RecvStream, SendStream>,
    /// Once this knows a port of the TV, `send` and `receive` go there. Packets
    /// may get lost, and longer ones than 1100 bytes always do.
    pub port: oneshot::Sender<u16>,
    pub send: mpsc::Sender<Vec<u8>>,
    pub receive: mpsc::Receiver<Vec<u8>>,
}

impl Caller {
    /// Ask a paired device for help with the TVs near it. A relay is too slow for
    /// pictures, so the context should only allow direct connections.
    pub async fn tv_helper(&self, name: &str) -> anyhow::Result<TvHelper> {
        let mut called = self.call(name, Request::Tv).await?;
        let opening = async {
            called.agreed(&self.context, None).await?;
            set_live(&called.connection, PICTURES);
            anyhow::Ok(called.connection.open_bi().await?)
        };
        let (send, recv) = match opening.await {
            Ok(opened) => opened,
            Err(error) => {
                called.close().await;
                return Err(error);
            }
        };
        let (pass, connection) = (called.pass.clone(), called.connection.clone());
        let context = self.context.clone();
        // It also ends if somebody here removes that device.
        tokio::spawn(async move {
            let open = async {
                connection.closed().await;
                Ok(())
            };
            let open = context.cancellable(open);
            if while_allowed(&pass, &connection, open).await.is_err() {
                connection.close(0u32.into(), b"ended");
            }
        });
        Ok(TvHelper {
            called: Some(called),
            send,
            recv,
        })
    }
}

impl TvHelper {
    async fn ask(&mut self, what: FromCaller) -> anyhow::Result<FromHelper> {
        let asking = async {
            wire::send(&mut self.send, &what).await?;
            wire::recv(&mut self.recv).await
        };
        let answer = timeout(ANSWERING, asking).await;
        answer.context("the other device did not answer in time")?
    }

    /// The TVs there. Takes some seconds. **After an error, or if somebody did not
    /// wait for the end of this, the helper is of no use any more.**
    pub async fn find(&mut self) -> anyhow::Result<Vec<FarTv>> {
        match self.ask(FromCaller::Find).await? {
            FromHelper::Found { tvs } => {
                let fine = tvs.len() <= MOST && tvs.iter().all(FarTv::is_possible);
                anyhow::ensure!(fine, UNEXPECTED);
                Ok(tvs)
            }
            _ => anyhow::bail!(UNEXPECTED),
        }
    }

    /// The way to one of them, in place of an earlier one.
    pub async fn connect(&mut self, id: &str) -> anyhow::Result<Through> {
        let number = match self.ask(FromCaller::Connect { id: id.into() }).await? {
            FromHelper::Connected { number } => number,
            FromHelper::NotThere => anyhow::bail!("the TV does not answer"),
            FromHelper::Found { .. } => anyhow::bail!(UNEXPECTED),
        };
        let called = self.called.as_ref().context("this was ended")?;
        let connection = called.connection.clone();
        let stream = open(&connection, number, None).await?;
        let (port, told) = oneshot::channel();
        let (send, sent) = mpsc::channel(16);
        let (answers, receive) = mpsc::channel(64);
        tokio::spawn(async move {
            let Ok(port) = told.await else { return };
            let done = packets(&connection, number, port, sent, answers).await;
            tracing::debug!("no more packets go to the TV: {done:?}");
        });
        Ok(Through {
            stream,
            port,
            send,
            receive,
        })
    }

    pub fn is_open(&self) -> bool {
        let called = self.called.as_ref();
        called.is_some_and(|it| it.connection.close_reason().is_none())
    }
}

impl Drop for TvHelper {
    fn drop(&mut self) {
        let Some(called) = self.called.take() else {
            return;
        };
        called.connection.close(0u32.into(), b"ended");
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            runtime.spawn(called.close());
        }
    }
}

async fn open(
    connection: &Connection,
    number: u32,
    port: Option<u16>,
) -> anyhow::Result<Join<RecvStream, SendStream>> {
    let (mut send, recv) = connection.open_bi().await?;
    wire::send(&mut send, &ForTv { number, port }).await?;
    Ok(tokio::io::join(recv, send))
}

/// Until nobody sends or wants any more.
async fn packets(
    connection: &Connection,
    number: u32,
    port: u16,
    mut sent: mpsc::Receiver<Vec<u8>>,
    answers: mpsc::Sender<Vec<u8>>,
) -> anyhow::Result<()> {
    let _stream = open(connection, number, Some(port)).await?;
    let all = connection.datagram_send_buffer_space();
    let there = async {
        while let Some(packet) = sent.recv().await {
            // Whoever sends this has to notice when the way is too slow.
            while all.saturating_sub(connection.datagram_send_buffer_space()) > WAITING {
                if connection.close_reason().is_some() {
                    return Ok(());
                }
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
            if packet.len() <= LONGEST_PACKET {
                connection.send_datagram(packet.into())?;
            }
        }
        anyhow::Ok(())
    };
    let back = async {
        loop {
            let packet = connection.read_datagram().await?;
            if answers.send(packet.to_vec()).await.is_err() {
                return anyhow::Ok(());
            }
        }
    };
    tokio::select! {
        done = there => done,
        done = back => done,
    }
}

/// Used by the fuzzers: nothing that another device sends may cause a panic.
#[cfg(any(test, feature = "fuzzing"))]
pub fn fuzz_tv(data: &[u8]) {
    let _ = wire::parse::<FromCaller>(data);
    let _ = wire::parse::<ForTv>(data);
    if let Ok(FromHelper::Found { tvs }) = wire::parse(data) {
        let _ = tvs.iter().all(FarTv::is_possible);
    }
}
