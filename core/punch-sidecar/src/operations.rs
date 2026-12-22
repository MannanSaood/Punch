use async_trait::async_trait;
use punch_core::{
    CancellationToken, ConnectionResult, ConsentDecision, ConsentOutcome, ForwardProtocol,
    ForwardResult, PunchClient, TransferResult,
};
use std::{path::PathBuf, pin::Pin};
use tokio::io::{AsyncBufRead, AsyncRead, AsyncWrite, BufReader};
use tokio::sync::mpsc;

pub type BoxReader = Pin<Box<dyn AsyncRead + Send>>;
pub type BoxWriter = Pin<Box<dyn AsyncWrite + Send>>;
pub type CoreEventSender = mpsc::Sender<punch_core::SessionEvent>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TokenOptions {
    pub uses: Option<u32>,
    pub permanent: bool,
}

#[async_trait]
/// Backend contract for sidecar operations.
///
/// Implementations must observe the supplied cancellation token and finish any
/// asynchronous audit/active-state cleanup before returning. Transport and file
/// resources must remain owned by the returned future so dropping that future
/// after the cancellation deadline releases them synchronously through RAII.
pub trait CoreAdapter: Send + Sync + 'static {
    async fn generate(&self, options: TokenOptions) -> anyhow::Result<String>;
    async fn connect(
        &self,
        code: String,
        log: bool,
        events: CoreEventSender,
        cancellation: CancellationToken,
    ) -> anyhow::Result<ConnectionResult>;
    async fn send_file(
        &self,
        path: PathBuf,
        options: TokenOptions,
        events: CoreEventSender,
        cancellation: CancellationToken,
    ) -> anyhow::Result<(String, TransferResult)>;
    async fn receive_file(
        &self,
        code: String,
        destination: PathBuf,
        decision: ConsentDecision,
        events: CoreEventSender,
        cancellation: CancellationToken,
    ) -> anyhow::Result<ConsentOutcome<TransferResult>>;
    async fn forward(
        &self,
        port: u16,
        protocol: ForwardProtocol,
        options: TokenOptions,
        events: CoreEventSender,
        cancellation: CancellationToken,
    ) -> anyhow::Result<(String, ForwardResult)>;
    async fn forward_connect(
        &self,
        code: String,
        local_port: Option<u16>,
        decision: ConsentDecision,
        events: CoreEventSender,
        cancellation: CancellationToken,
    ) -> anyhow::Result<ConsentOutcome<ForwardResult>>;
    async fn pipe_send(
        &self,
        reader: BoxReader,
        options: TokenOptions,
        events: CoreEventSender,
        cancellation: CancellationToken,
    ) -> anyhow::Result<(String, u64)>;
    async fn pipe_receive(
        &self,
        code: String,
        writer: BoxWriter,
        events: CoreEventSender,
        cancellation: CancellationToken,
    ) -> anyhow::Result<u64>;
}

#[derive(Debug, Clone)]
pub struct PunchCoreAdapter {
    server: String,
}

impl PunchCoreAdapter {
    pub fn new(server: impl Into<String>) -> Self {
        Self {
            server: server.into(),
        }
    }

    fn client(&self) -> PunchClient {
        PunchClient::new(self.server.clone())
    }

    fn client_with_events(
        &self,
        sender: CoreEventSender,
        cancellation: CancellationToken,
    ) -> PunchClient {
        let (client, handle) = self.client().operation();
        let mut events = client.subscribe();
        tokio::spawn(async move {
            while let Ok(event) = events.recv().await {
                if sender.send(event).await.is_err() {
                    break;
                }
            }
        });
        tokio::spawn(async move {
            cancellation.cancelled().await;
            handle.cancel();
        });
        client
    }
}

#[async_trait]
impl CoreAdapter for PunchCoreAdapter {
    async fn generate(&self, options: TokenOptions) -> anyhow::Result<String> {
        match (options.uses, options.permanent) {
            (Some(uses), false) => punch_core::generate_uses(uses).await,
            (None, true) => punch_core::generate_permanent().await,
            (None, false) => punch_core::generate().await,
            (Some(_), true) => anyhow::bail!("uses and permanent are incompatible"),
        }
    }

    async fn connect(
        &self,
        code: String,
        log: bool,
        events: CoreEventSender,
        cancellation: CancellationToken,
    ) -> anyhow::Result<ConnectionResult> {
        let reader: Pin<Box<dyn AsyncBufRead + Send>> =
            Box::pin(BufReader::new(tokio::io::empty()));
        self.client_with_events(events, cancellation)
            .connect(&code, log, reader, tokio::io::sink())
            .await
    }

    async fn send_file(
        &self,
        path: PathBuf,
        options: TokenOptions,
        events: CoreEventSender,
        cancellation: CancellationToken,
    ) -> anyhow::Result<(String, TransferResult)> {
        self.client_with_events(events, cancellation)
            .send_file_with_options(path, options.uses, options.permanent)
            .await
    }

    async fn receive_file(
        &self,
        code: String,
        destination: PathBuf,
        decision: ConsentDecision,
        events: CoreEventSender,
        cancellation: CancellationToken,
    ) -> anyhow::Result<ConsentOutcome<TransferResult>> {
        self.client_with_events(events, cancellation)
            .receive_file(&code, &destination.to_string_lossy(), decision)
            .await
    }

    async fn forward(
        &self,
        port: u16,
        protocol: ForwardProtocol,
        options: TokenOptions,
        events: CoreEventSender,
        cancellation: CancellationToken,
    ) -> anyhow::Result<(String, ForwardResult)> {
        self.client_with_events(events, cancellation)
            .forward_expose(port, protocol, options.uses, options.permanent)
            .await
    }

    async fn forward_connect(
        &self,
        code: String,
        local_port: Option<u16>,
        decision: ConsentDecision,
        events: CoreEventSender,
        cancellation: CancellationToken,
    ) -> anyhow::Result<ConsentOutcome<ForwardResult>> {
        self.client_with_events(events, cancellation)
            .forward_connect(&code, local_port, decision)
            .await
    }

    async fn pipe_send(
        &self,
        reader: BoxReader,
        options: TokenOptions,
        events: CoreEventSender,
        cancellation: CancellationToken,
    ) -> anyhow::Result<(String, u64)> {
        self.client_with_events(events, cancellation)
            .pipe_send_with_options(reader, options.uses, options.permanent)
            .await
    }

    async fn pipe_receive(
        &self,
        code: String,
        writer: BoxWriter,
        events: CoreEventSender,
        cancellation: CancellationToken,
    ) -> anyhow::Result<u64> {
        self.client_with_events(events, cancellation)
            .pipe_receive(&code, writer)
            .await
    }
}
