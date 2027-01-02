//! Using a terminal of another computer, and what both sides say meanwhile.

use super::reach::{while_allowed, Called, Caller, Request, UNEXPECTED};
use super::screen::Filter;
use super::unlock::UnlockKey;
use crate::OperationContext;
use iroh::endpoint::VarInt;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::sync::mpsc;

/// For the other side to say why it ended something.
const LAST_REASON: Duration = Duration::from_secs(2);
const MAX_INPUT: usize = 16 * 1024;
const MAX_OUTPUT: usize = 64 * 1024;

/// Why a terminal is over.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum End {
    /// The shell ended by itself.
    Exited,
    /// The controlling side left, or lost its connection.
    Left,
    /// Nothing was typed for too long.
    Idle,
    TimeUp,
    /// Somebody at the computer stopped it.
    Stopped,
    /// The device was removed, or may no longer do this.
    Revoked,
    Failed,
}

impl End {
    const ALL: [Self; 7] = [
        Self::Exited,
        Self::Left,
        Self::Idle,
        Self::TimeUp,
        Self::Stopped,
        Self::Revoked,
        Self::Failed,
    ];

    fn number(self) -> u8 {
        Self::ALL.iter().position(|it| *it == self).unwrap_or(0) as u8
    }

    pub(super) fn code(self) -> VarInt {
        VarInt::from_u32(100 + u32::from(self.number()))
    }

    fn from_code(code: u64) -> Option<Self> {
        Self::ALL
            .get(usize::try_from(code.checked_sub(100)?).ok()?)
            .copied()
    }

    /// If the other side ended it, the reason that it gave. Its streams can end a
    /// moment before that arrives.
    pub(super) async fn settle(
        result: anyhow::Result<Self>,
        connection: &iroh::endpoint::Connection,
        context: &OperationContext,
    ) -> anyhow::Result<Self> {
        if result.is_err() && !context.cancellation_token().is_cancelled() {
            let _ = tokio::time::timeout(LAST_REASON, connection.closed()).await;
        }
        result.or_else(|error| Self::told_by(connection).ok_or(error))
    }

    fn told_by(connection: &iroh::endpoint::Connection) -> Option<Self> {
        use iroh::endpoint::ConnectionError::ApplicationClosed;
        match connection.close_reason()? {
            ApplicationClosed(close) => Self::from_code(close.error_code.into_inner()),
            _ => None,
        }
    }
}

impl std::fmt::Display for End {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Exited => "the shell ended",
            Self::Left => "the other device left",
            Self::Idle => "nothing was typed for too long",
            Self::TimeUp => "the time was up",
            Self::Stopped => "it was stopped on the computer",
            Self::Revoked => "the device may no longer do this",
            Self::Failed => "something went wrong",
        })
    }
}

/// What the controlling side sends: one byte for the kind, then the content.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum FromCaller {
    Input(Vec<u8>),
    Resize { columns: u16, rows: u16 },
    Leave,
}

impl FromCaller {
    pub async fn read<R: AsyncRead + Unpin>(from: &mut R) -> anyhow::Result<Self> {
        Ok(match from.read_u8().await? {
            0 => Self::Input(read_block(from, MAX_INPUT).await?),
            1 => Self::Resize {
                columns: from.read_u16().await?,
                rows: from.read_u16().await?,
            },
            2 => Self::Leave,
            _ => anyhow::bail!(UNEXPECTED),
        })
    }

    async fn write<W: AsyncWrite + Unpin>(&self, to: &mut W) -> anyhow::Result<()> {
        match self {
            Self::Input(bytes) => {
                for block in bytes.chunks(MAX_INPUT) {
                    to.write_u8(0).await?;
                    write_block(to, block).await?;
                }
            }
            Self::Resize { columns, rows } => {
                to.write_u8(1).await?;
                to.write_u16(*columns).await?;
                to.write_u16(*rows).await?;
            }
            Self::Leave => to.write_u8(2).await?,
        }
        Ok(())
    }
}

/// What the computer sends.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum FromHost {
    Output(Vec<u8>),
    Ended(End),
}

impl FromHost {
    async fn read<R: AsyncRead + Unpin>(from: &mut R) -> anyhow::Result<Self> {
        Ok(match from.read_u8().await? {
            0 => Self::Output(read_block(from, MAX_OUTPUT).await?),
            1 => {
                let number = usize::from(from.read_u8().await?);
                let end = End::ALL.get(number).copied();
                Self::Ended(end.ok_or_else(|| anyhow::anyhow!(UNEXPECTED))?)
            }
            _ => anyhow::bail!(UNEXPECTED),
        })
    }

    #[cfg_attr(any(target_os = "android", target_os = "ios"), allow(dead_code))]
    pub async fn write<W: AsyncWrite + Unpin>(&self, to: &mut W) -> anyhow::Result<()> {
        match self {
            Self::Output(bytes) => {
                for block in bytes.chunks(MAX_OUTPUT) {
                    to.write_u8(0).await?;
                    write_block(to, block).await?;
                }
            }
            Self::Ended(end) => {
                to.write_u8(1).await?;
                to.write_u8(end.number()).await?;
            }
        }
        Ok(())
    }
}

async fn read_block<R: AsyncRead + Unpin>(from: &mut R, limit: usize) -> anyhow::Result<Vec<u8>> {
    let length = from.read_u32().await? as usize;
    anyhow::ensure!(length <= limit, UNEXPECTED);
    let mut block = vec![0; length];
    from.read_exact(&mut block).await?;
    Ok(block)
}

async fn write_block<W: AsyncWrite + Unpin>(to: &mut W, block: &[u8]) -> anyhow::Result<()> {
    to.write_u32(block.len() as u32).await?;
    to.write_all(block).await?;
    Ok(())
}

/// What a person does in the terminal. Dropping the sender leaves it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TerminalInput {
    Keys(Vec<u8>),
    Resize { columns: u16, rows: u16 },
}

/// An open terminal on another computer.
pub struct RemoteTerminal {
    called: Called,
    context: OperationContext,
}

impl Caller {
    /// Ask for a terminal. Resolves once it is approved. `key` proves that a
    /// person is here, and is needed if this device was paired with one.
    pub async fn terminal(
        &self,
        name: &str,
        columns: u16,
        rows: u16,
        key: Option<Arc<dyn UnlockKey>>,
    ) -> anyhow::Result<RemoteTerminal> {
        let request = Request::Terminal { columns, rows };
        let mut called = self.call(name, request).await?;
        match called.agreed(&self.context, key).await {
            Ok(()) => Ok(RemoteTerminal {
                called,
                context: self.context.clone(),
            }),
            Err(error) => {
                called.close().await;
                Err(error)
            }
        }
    }
}

impl RemoteTerminal {
    /// Show the terminal until it ends. What `output` gets went through the
    /// [`Filter`].
    pub async fn run<W>(
        self,
        mut input: mpsc::Receiver<TerminalInput>,
        mut output: W,
    ) -> anyhow::Result<End>
    where
        W: AsyncWrite + Unpin,
    {
        let Self { called, context } = self;
        let connection = called.connection.clone();
        let showing = async {
            let (mut send, mut recv) = connection.open_bi().await?;
            // The other side only learns about a stream once it carries something.
            send.write_u8(0).await?;
            write_block(&mut send, b"").await?;
            let typing = async {
                while let Some(input) = input.recv().await {
                    let frame = match input {
                        TerminalInput::Keys(keys) => FromCaller::Input(keys),
                        TerminalInput::Resize { columns, rows } => {
                            FromCaller::Resize { columns, rows }
                        }
                    };
                    frame.write(&mut send).await?;
                }
                FromCaller::Leave.write(&mut send).await?;
                anyhow::Ok(())
            };
            let watching = async {
                let mut filter = Filter::default();
                loop {
                    match FromHost::read(&mut recv).await? {
                        FromHost::Output(bytes) => {
                            output.write_all(filter.feed(&bytes).as_bytes()).await?;
                            output.flush().await?;
                        }
                        FromHost::Ended(end) => return anyhow::Ok(end),
                    }
                }
            };
            tokio::pin!(typing, watching);
            tokio::select! {
                end = &mut watching => end,
                typed = &mut typing => {
                    typed?;
                    // The other side ends the programs and then says so.
                    let ending = tokio::time::timeout(super::reach::GOODBYE_TIMEOUT, watching);
                    ending.await.unwrap_or(Ok(End::Left))
                }
            }
        };
        let showing = context.cancellable(showing);
        let result = while_allowed(&called.pass, &connection, showing).await;
        // The last word can be lost, but the reason of the end is not.
        let result = End::settle(result, &connection, &context).await;
        connection.close(End::Left.code(), b"left");
        called.close().await;
        result
    }
}

/// Used by the fuzzers: nothing that another device sends may cause a panic.
#[cfg(any(test, feature = "fuzzing"))]
pub fn fuzz_frames(mut data: &[u8]) {
    let runtime = tokio::runtime::Builder::new_current_thread().build();
    let runtime = runtime.expect("a runtime");
    let mut same = data;
    runtime.block_on(async {
        while FromCaller::read(&mut data).await.is_ok() {}
        while FromHost::read(&mut same).await.is_ok() {}
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn frames_survive_the_trip_and_nonsense_does_not() {
        let mut wire = Vec::new();
        let long = vec![7; MAX_INPUT + 1];
        FromCaller::Input(long.clone())
            .write(&mut wire)
            .await
            .unwrap();
        let resize = FromCaller::Resize {
            columns: 80,
            rows: 24,
        };
        resize.write(&mut wire).await.unwrap();
        FromCaller::Leave.write(&mut wire).await.unwrap();
        let mut from = wire.as_slice();
        let mut input = Vec::new();
        for _ in 0..2 {
            match FromCaller::read(&mut from).await.unwrap() {
                FromCaller::Input(bytes) => input.extend(bytes),
                other => panic!("{other:?}"),
            }
        }
        assert_eq!(input, long);
        assert_eq!(FromCaller::read(&mut from).await.unwrap(), resize);
        assert_eq!(
            FromCaller::read(&mut from).await.unwrap(),
            FromCaller::Leave
        );

        for mut nonsense in [
            &[3u8][..],
            &[0, 255, 255, 255, 255],
            &[0, 0, 0, 0, 9, 1],
            &[1, 0],
        ] {
            assert!(FromCaller::read(&mut nonsense).await.is_err());
        }
        for mut nonsense in [&[2u8][..], &[1, 7], &[0, 0, 2, 0, 0]] {
            assert!(FromHost::read(&mut nonsense).await.is_err());
        }
        for end in End::ALL {
            let mut wire = Vec::new();
            FromHost::Ended(end).write(&mut wire).await.unwrap();
            let read = FromHost::read(&mut wire.as_slice()).await.unwrap();
            assert_eq!(read, FromHost::Ended(end));
            assert_eq!(End::from_code(end.code().into_inner()), Some(end));
        }
        assert_eq!(End::from_code(0), None);
        assert_eq!(End::from_code(5), None);
    }
}
