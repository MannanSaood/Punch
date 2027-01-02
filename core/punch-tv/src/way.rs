//! How everything gets to the TV: straight to it, or through another device in
//! its network, which passes it on and cannot read it.

use crate::stream;
use std::net::SocketAddr;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::UdpSocket;
use tokio::sync::{mpsc, oneshot};

pub trait Both: AsyncRead + AsyncWrite + Send + Unpin {}
impl<T: AsyncRead + AsyncWrite + Send + Unpin> Both for T {}

/// A TV in another network.
pub struct Far {
    /// Ends at the port for TLS of the TV.
    pub stream: Box<dyn Both>,
    pub packets: FarPackets,
}

/// Packets to and from one port of that TV. They may get lost.
pub struct FarPackets {
    /// Hears which one, once the TV said it.
    pub port: oneshot::Sender<u16>,
    /// None is longer than 1100 bytes.
    pub send: mpsc::Sender<Vec<u8>>,
    pub receive: mpsc::Receiver<Vec<u8>>,
}

/// Before the TV said its port.
pub(crate) enum Way {
    Near(SocketAddr),
    Far(FarPackets),
}

impl Way {
    pub fn about(&self) -> stream::Way {
        match self {
            Self::Near(_) => stream::NEAR,
            Self::Far(_) => stream::FAR,
        }
    }

    pub async fn open(self, port: u16) -> anyhow::Result<Packets> {
        match self {
            Self::Near(tv) => {
                let any: std::net::IpAddr = match tv {
                    SocketAddr::V4(_) => [0; 4].into(),
                    SocketAddr::V6(_) => [0; 16].into(),
                };
                let socket = UdpSocket::bind((any, 0)).await?;
                // From here on, packets of others do not get in.
                socket.connect((tv.ip(), port)).await?;
                Ok(Packets::Near(socket))
            }
            Self::Far(FarPackets {
                port: tell,
                send,
                receive,
            }) => {
                let told = tell.send(port);
                anyhow::ensure!(told.is_ok(), "the device there is gone");
                Ok(Packets::Far(send, receive))
            }
        }
    }
}

pub(crate) enum Packets {
    Near(UdpSocket),
    Far(mpsc::Sender<Vec<u8>>, mpsc::Receiver<Vec<u8>>),
}

impl Packets {
    /// Whether the way takes more now. If not, it is better to wait with what
    /// comes next, because something newer may be more urgent then.
    pub fn has_room(&self) -> bool {
        match self {
            Self::Near(_) => true,
            Self::Far(send, _) => send.capacity() > 0,
        }
    }

    pub async fn send(&self, packet: Vec<u8>) {
        match self {
            Self::Near(socket) => drop(socket.send(&packet).await),
            Self::Far(send, _) => drop(send.try_send(packet)),
        }
    }

    /// Nothing is lost if somebody stops waiting. Without an answer, the way may
    /// still be there.
    pub async fn receive(&mut self, buffer: &mut Vec<u8>) -> bool {
        match self {
            Self::Near(socket) => {
                buffer.resize(2048, 0);
                // An error is about an earlier packet.
                let got = socket.recv(buffer).await;
                buffer.truncate(*got.as_ref().unwrap_or(&0));
                got.is_ok()
            }
            Self::Far(_, receive) => match receive.recv().await {
                Some(packet) => {
                    *buffer = packet;
                    true
                }
                // The stream to the TV ends as well, and that counts.
                None => std::future::pending().await,
            },
        }
    }
}
