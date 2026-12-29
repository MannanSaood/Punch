//! Messages on the streams of paired devices: a length and then JSON.

use iroh::endpoint::{RecvStream, SendStream};
use serde::{de::DeserializeOwned, Serialize};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// Enough for a list of files with long names.
pub(crate) const MAX_MESSAGE: usize = 64 * 1024;

pub(crate) async fn send<T: Serialize>(to: &mut SendStream, message: &T) -> anyhow::Result<()> {
    let bytes = serde_json::to_vec(message)?;
    anyhow::ensure!(bytes.len() <= MAX_MESSAGE, "the message is too long");
    to.write_u32(bytes.len() as u32).await?;
    to.write_all(&bytes).await?;
    Ok(())
}

pub(crate) async fn recv<T: DeserializeOwned>(from: &mut RecvStream) -> anyhow::Result<T> {
    let length = from.read_u32().await? as usize;
    anyhow::ensure!(
        length <= MAX_MESSAGE,
        "the other device sent a message that is too long"
    );
    let mut bytes = vec![0; length];
    from.read_exact(&mut bytes).await?;
    parse(&bytes)
}

pub(crate) fn parse<T: DeserializeOwned>(bytes: &[u8]) -> anyhow::Result<T> {
    // What was wrong is not repeated: the text comes from the other device.
    serde_json::from_slice(bytes).map_err(|error| {
        tracing::debug!(%error, "invalid message");
        anyhow::anyhow!("the other device sent something this version of Punch does not know")
    })
}
