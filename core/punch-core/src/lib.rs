//! punch-core — connect two devices with a short code.
//!
//! The library never owns terminal I/O. Callers provide streams, consent and
//! cancellation, and subscribe to structured [`SessionEvent`] values.
//!
//! One device makes a code, and a person tells it to the other device. The code
//! exists only while the operation that made it is running, so it arrives as an
//! event rather than as a return value:
//!
//! ```rust,no_run
//! use punch_core::{ConsentDecision, PunchClient, SessionEvent};
//!
//! # async fn example() -> anyhow::Result<()> {
//! // On the first device:
//! let sender = PunchClient::new("wss://your-server.com");
//! let mut events = sender.subscribe();
//! tokio::spawn(async move {
//!     while let Ok(event) = events.recv().await {
//!         if let SessionEvent::TokenGenerated { code, .. } = event {
//!             println!("On the other device, enter: {code}");
//!         }
//!     }
//! });
//! sender.send_file("video.mp4", 1).await?;
//!
//! // On the second device:
//! let receiver = PunchClient::new("wss://your-server.com");
//! receiver
//!     .receive_file("7421-K7M-Q2X", "./downloads", ConsentDecision::Accept)
//!     .await?;
//! # Ok(())
//! # }
//! ```
//!
//! To look at what is offered before deciding, use [`transfer::FileReceiver`]
//! or [`forward::ForwardGuest`].
// Phones never give a terminal, so everything for that is unused there.
#![cfg_attr(
    any(target_os = "android", target_os = "ios"),
    allow(dead_code, unused_mut)
)]

mod api;
mod internal;

// Some unit tests share helpers with the tests outside of this crate.
#[cfg(test)]
extern crate self as punch_core;

pub use api::{
    CancellationToken, ConnectionKind, ConnectionResult, ConsentDecision, ConsentOutcome,
    ConsentRequest, ConsentResponder, Failure, FailureKind, ForwardResult, OperationContext,
    OperationHandle, PunchClient, SessionEvent, TransferProgress, TransferResult,
    DIRECT_ONLY_VARIABLE,
};

pub use internal::logger::{append_log, clear_history, read_log, HISTORY};
pub(crate) use internal::{active_state, logger};
pub use internal::{
    chat, code, dashboard_server, devices, doctor, forward, opened, pairing, path, peer, pipe,
    private_fs, rendezvous, safety, transfer,
};

pub use forward::{ForwardOffer, ForwardProtocol};
pub use transfer::TransferMeta;

use tokio::io::{AsyncBufRead, AsyncRead, AsyncWrite};

/// How codes are labelled: T-No works once, Q-No a limited number of times.
pub fn code_type(reusable: bool) -> &'static str {
    if reusable {
        "Q-No"
    } else {
        "T-No"
    }
}

impl PunchClient {
    /// Hand the code to the caller, who shows it to the person sharing it.
    fn announce(&self, code: &code::PairingCode, uses: u32) -> String {
        let code = code.reveal().to_string();
        self.context().emit(SessionEvent::TokenGenerated {
            code: code.clone(),
            token_type: code_type(uses > 1).to_string(),
        });
        code
    }

    /// Make a code and chat with `uses` guests, one after another.
    pub async fn host_chat<R, W>(
        &self,
        uses: u32,
        log: bool,
        reader: R,
        writer: W,
    ) -> anyhow::Result<(String, ConnectionResult)>
    where
        R: AsyncBufRead + Unpin,
        W: AsyncWrite + Unpin,
    {
        let host = chat::ChatHost::open(self.server(), self.context()).await?;
        let code = self.announce(host.code(), uses);
        Ok((code, host.run(uses, log, reader, writer).await?))
    }

    /// Chat with the device that made the code. The end of `reader` means that
    /// this side leaves.
    pub async fn connect<R, W>(
        &self,
        code: &str,
        log: bool,
        reader: R,
        writer: W,
    ) -> anyhow::Result<ConnectionResult>
    where
        R: AsyncBufRead + Unpin,
        W: AsyncWrite + Unpin,
    {
        chat::join(self.server(), code, log, reader, writer, self.context()).await
    }

    /// Send a file to `uses` receivers with the same code. An interrupted
    /// transfer does not use the code up.
    pub async fn send_file(
        &self,
        file_path: impl AsRef<std::path::Path>,
        uses: u32,
    ) -> anyhow::Result<(String, TransferResult)> {
        let path = file_path.as_ref();
        anyhow::ensure!(path.exists(), "File not found: {}", path.display());
        let sender = transfer::FileSender::open(self.server(), path, self.context()).await?;
        let code = self.announce(sender.code(), uses);
        let total_size = sender.files()[0].total_size;
        sender.send(uses).await?;
        Ok((
            code,
            TransferResult {
                path: path.to_path_buf(),
                bytes_transferred: total_size,
                resumed: false,
                checksum_verified: true,
            },
        ))
    }

    /// Fetch everything that the other device offers. The result names the
    /// file, or the folder if there were several.
    pub async fn receive_file(
        &self,
        code: &str,
        dest_dir: &str,
        decision: ConsentDecision,
    ) -> anyhow::Result<ConsentOutcome<TransferResult>> {
        let dest = std::path::PathBuf::from(dest_dir);
        if !dest.exists() {
            tokio::fs::create_dir_all(&dest).await?;
        }
        let receiver = transfer::FileReceiver::open(self.server(), code, self.context()).await?;
        let files = receiver.files().to_vec();
        self.context().resolve_consent(decision);
        for meta in &files {
            let consent = safety::TransferConsent::build(
                &meta.filename,
                meta.total_size,
                &meta.file_checksum,
                &receiver.sender_id(),
            );
            let accepted = decision.is_accepted();
            let place = dest.to_str().unwrap_or(".");
            safety::log_acceptance(&consent, meta.total_size, accepted, place).await?;
        }
        if !decision.is_accepted() {
            if let Err(error) = receiver.decline().await {
                tracing::debug!(%error, "could not tell the sender");
            }
            return Ok(ConsentOutcome::Rejected);
        }
        let resumed = receiver.resumes_in(&dest);
        let mut paths = receiver.accept(&dest).await?;
        Ok(ConsentOutcome::Accepted(TransferResult {
            path: match paths.len() {
                1 => paths.remove(0),
                _ => dest,
            },
            bytes_transferred: files.iter().map(|meta| meta.total_size).sum(),
            resumed,
            checksum_verified: true,
        }))
    }

    /// Let `uses` sessions, one after another, use a port of this device.
    pub async fn forward_expose(
        &self,
        port: u16,
        protocol: ForwardProtocol,
        uses: u32,
    ) -> anyhow::Result<(String, ForwardResult)> {
        let host =
            forward::ForwardHost::open(self.server(), port, protocol, uses, self.context()).await?;
        let code = self.announce(host.code(), uses);
        host.run().await?;
        Ok((
            code,
            ForwardResult {
                local_port: port,
                remote_port: port,
                protocol,
            },
        ))
    }

    /// Use the other device's port until either side stops. The local port is
    /// announced by [`SessionEvent::ForwardReady`].
    pub async fn forward_connect(
        &self,
        code: &str,
        local_port: Option<u16>,
        decision: ConsentDecision,
    ) -> anyhow::Result<ConsentOutcome<ForwardResult>> {
        let guest = forward::ForwardGuest::open(self.server(), code, self.context()).await?;
        let offer = *guest.offer();
        if !self.context().resolve_consent(decision) {
            if let Err(error) = guest.decline().await {
                tracing::debug!(%error, "could not tell the other device");
            }
            return Ok(ConsentOutcome::Rejected);
        }
        let bound = guest.bind(local_port).await?;
        let local_port = bound.local_port();
        bound.run().await?;
        Ok(ConsentOutcome::Accepted(ForwardResult {
            local_port,
            remote_port: offer.port,
            protocol: offer.protocol,
        }))
    }

    /// Stream input to one receiver.
    pub async fn pipe_send<R>(&self, reader: R) -> anyhow::Result<(String, u64)>
    where
        R: AsyncRead + Unpin,
    {
        let sender = pipe::PipeSender::open(self.server(), self.context()).await?;
        let code = self.announce(sender.code(), 1);
        let copied = sender.send(reader).await?;
        Ok((code, copied))
    }

    pub async fn pipe_receive<W>(&self, code: &str, writer: W) -> anyhow::Result<u64>
    where
        W: AsyncWrite + Unpin,
    {
        pipe::receive(self.server(), code, writer, self.context()).await
    }
}
