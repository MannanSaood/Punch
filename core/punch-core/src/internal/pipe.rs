//! punch pipe — stream one device's input to another device's output.

use super::peer::{Hosting, Joined, Patience, Purpose, CLOSE_DONE, CLOSE_FAILED};
use crate::code::PairingCode;
use crate::{OperationContext, SessionEvent};
use anyhow::Context;
use iroh::endpoint::Connection;
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

const BUFFER: usize = 64 * 1024;
const GOODBYE_TIMEOUT: Duration = Duration::from_secs(5);

/// The sending side, once its code is ready to share.
pub struct PipeSender {
    hosting: Hosting,
    context: OperationContext,
}

impl PipeSender {
    /// A pipe can be read only once, so its code works for one receiver.
    pub async fn open(server: &str, context: OperationContext) -> anyhow::Result<Self> {
        Ok(Self {
            hosting: Hosting::open(server, Purpose::Pipe, &context).await?,
            context,
        })
    }

    pub fn code(&self) -> &PairingCode {
        self.hosting.code()
    }

    /// Returns only once the receiver has confirmed that it wrote every byte.
    pub async fn send<R: AsyncRead + Unpin>(mut self, reader: R) -> anyhow::Result<u64> {
        self.context.emit(SessionEvent::State {
            state: "waiting_for_pipe_receiver".into(),
        });
        let connection = self
            .hosting
            .next(&(), Patience::Some, &self.context)
            .await?;
        self.context.emit(SessionEvent::State {
            state: "pipe_connected".into(),
        });
        let result = send_stream(&connection, reader, &self.context).await;
        close(&connection, &result);
        self.hosting.close().await;
        let copied = result?;
        self.context.emit(SessionEvent::Completed {
            operation: "pipe_send".into(),
        });
        Ok(copied)
    }
}

/// Receive a pipe. An error means that the output is incomplete.
pub async fn receive<W: AsyncWrite + Unpin>(
    server: &str,
    code: &str,
    writer: W,
    context: OperationContext,
) -> anyhow::Result<u64> {
    let joined = Joined::open(server, code, Purpose::Pipe, &context).await?;
    PipeReceiver::new(joined, context).receive(writer).await
}

/// The side that entered the code, before any data arrives.
pub struct PipeReceiver {
    joined: Joined<()>,
    context: OperationContext,
}

impl PipeReceiver {
    pub(crate) fn new(joined: Joined<()>, context: OperationContext) -> Self {
        Self { joined, context }
    }

    pub async fn receive<W: AsyncWrite + Unpin>(self, writer: W) -> anyhow::Result<u64> {
        let connection = self.joined.connect(&self.context).await?;
        let result = receive_stream(&connection, writer, &self.context).await;
        close(&connection, &result);
        self.joined.close().await;
        let copied = result?;
        self.context.emit(SessionEvent::Completed {
            operation: "pipe_receive".into(),
        });
        Ok(copied)
    }
}

fn close<T>(connection: &Connection, result: &anyhow::Result<T>) {
    match result {
        Ok(_) => connection.close(CLOSE_DONE.into(), b"done"),
        Err(_) => connection.close(CLOSE_FAILED.into(), b"pipe failed"),
    }
}

async fn send_stream<R: AsyncRead + Unpin>(
    connection: &Connection,
    mut reader: R,
    context: &OperationContext,
) -> anyhow::Result<u64> {
    let copying = async {
        let (mut send, mut recv) = connection.open_bi().await?;
        let mut buffer = vec![0u8; BUFFER];
        let mut copied = 0u64;
        loop {
            // The input may stay quiet for hours, so also watch the receiver.
            let count = tokio::select! {
                count = reader.read(&mut buffer) => count.context("could not read the input")?,
                reason = connection.closed() => {
                    anyhow::bail!("the receiver disconnected before the end: {reason}")
                }
            };
            if count == 0 {
                break;
            }
            send.write_all(&buffer[..count])
                .await
                .context("the receiver disconnected before the end")?;
            copied += count as u64;
        }
        send.finish()?;
        // Closing now would throw away data that is still on its way.
        let confirmed = recv
            .read_u64()
            .await
            .context("the receiver did not confirm that everything arrived")?;
        anyhow::ensure!(
            confirmed == copied,
            "the receiver got {confirmed} of {copied} bytes"
        );
        Ok(copied)
    };
    context.cancellable(copying).await
}

async fn receive_stream<W: AsyncWrite + Unpin>(
    connection: &Connection,
    mut writer: W,
    context: &OperationContext,
) -> anyhow::Result<u64> {
    let copying = async {
        let (mut send, mut recv) = connection
            .accept_bi()
            .await
            .context("the sender disconnected")?;
        let mut buffer = vec![0u8; BUFFER];
        let mut copied = 0u64;
        // `None` is the sender's explicit end; a lost connection is an error.
        while let Some(count) = recv
            .read(&mut buffer)
            .await
            .context("the sender disconnected before the end; the output is incomplete")?
        {
            writer
                .write_all(&buffer[..count])
                .await
                .context("could not write the output")?;
            copied += count as u64;
        }
        writer.flush().await.context("could not write the output")?;
        // Everything is here, so trouble while confirming is not a failure.
        if send.write_u64(copied).await.is_ok() && send.finish().is_ok() {
            let _ = tokio::time::timeout(GOODBYE_TIMEOUT, connection.closed()).await;
        }
        Ok(copied)
    };
    context.cancellable(copying).await
}

/// In-memory/embedded transport primitive used by bindings and tests.
pub async fn copy_async<R, W>(
    mut reader: R,
    mut writer: W,
    context: OperationContext,
) -> anyhow::Result<u64>
where
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin,
{
    let copied = context
        .cancellable(async { Ok(tokio::io::copy(&mut reader, &mut writer).await?) })
        .await?;
    writer.flush().await?;
    Ok(copied)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::peer::testing::connected;

    #[tokio::test(flavor = "multi_thread")]
    async fn every_byte_arrives_and_is_confirmed() {
        for size in [0usize, 5, 100_000, 4_000_000, 5, 100_000, 4_000_000] {
            let (_host, sending, _guest, receiving) = connected(Purpose::Pipe).await;
            let data: Vec<u8> = (0..size).map(|i| (i % 251) as u8).collect();
            let input = std::io::Cursor::new(data.clone());
            let sender = tokio::spawn(async move {
                let result = send_stream(&sending, input, &OperationContext::default()).await;
                close(&sending, &result);
                result
            });
            let mut output = Vec::new();
            let received =
                receive_stream(&receiving, &mut output, &OperationContext::default()).await;
            assert_eq!(received.unwrap(), size as u64);
            assert_eq!(sender.await.unwrap().unwrap(), size as u64);
            assert!(output == data, "{size} bytes were changed");
        }
    }

    /// An output that breaks after the first write, like a closed shell pipe.
    struct Broken(bool);

    impl AsyncWrite for Broken {
        fn poll_write(
            mut self: std::pin::Pin<&mut Self>,
            _: &mut std::task::Context<'_>,
            data: &[u8],
        ) -> std::task::Poll<std::io::Result<usize>> {
            if std::mem::replace(&mut self.0, true) {
                return std::task::Poll::Ready(Err(std::io::ErrorKind::BrokenPipe.into()));
            }
            std::task::Poll::Ready(Ok(data.len()))
        }
        fn poll_flush(
            self: std::pin::Pin<&mut Self>,
            _: &mut std::task::Context<'_>,
        ) -> std::task::Poll<std::io::Result<()>> {
            std::task::Poll::Ready(Ok(()))
        }
        fn poll_shutdown(
            self: std::pin::Pin<&mut Self>,
            _: &mut std::task::Context<'_>,
        ) -> std::task::Poll<std::io::Result<()>> {
            std::task::Poll::Ready(Ok(()))
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn neither_side_reports_success_when_the_other_fails() {
        // The receiver's output breaks.
        let (_host, sending, _guest, receiving) = connected(Purpose::Pipe).await;
        let sender = tokio::spawn(async move {
            let input = std::io::Cursor::new(vec![1u8; 4_000_000]);
            send_stream(&sending, input, &OperationContext::default()).await
        });
        let result = receive_stream(&receiving, Broken(false), &OperationContext::default()).await;
        close(&receiving, &result);
        assert!(result.is_err());
        assert!(sender.await.unwrap().is_err());

        // The sender is cancelled halfway, with an input that never ends.
        let (_host, sending, _guest, receiving) = connected(Purpose::Pipe).await;
        let context = OperationContext::default();
        let cancellation = context.cancellation_token();
        let sender = tokio::spawn(async move {
            let input = AsyncReadExt::chain(&b"first part"[..], tokio::io::repeat(0).take(10));
            let (hold, quiet) = tokio::io::duplex(8);
            let result = send_stream(&sending, input.chain(quiet), &context).await;
            drop(hold);
            close(&sending, &result);
            result
        });
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(300)).await;
            cancellation.cancel();
        });
        let mut output = Vec::new();
        let received = receive_stream(&receiving, &mut output, &OperationContext::default()).await;
        assert!(received.unwrap_err().to_string().contains("incomplete"));
        assert!(sender.await.unwrap().is_err());

        // The receiver vanishes while the input is quiet.
        let (_host, sending, _guest, receiving) = connected(Purpose::Pipe).await;
        let (_hold, quiet) = tokio::io::duplex(8);
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(200)).await;
            receiving.close(CLOSE_FAILED.into(), b"gone");
        });
        let result = tokio::time::timeout(
            Duration::from_secs(5),
            send_stream(&sending, quiet, &OperationContext::default()),
        )
        .await
        .expect("sender did not notice");
        assert!(result.is_err());
    }
}
