use async_trait::async_trait;
use punch_core::{
    CancellationToken, ConnectionResult, ConsentDecision, ConsentOutcome, ForwardProtocol,
    ForwardResult, PunchClient, TransferResult,
};
use std::{path::PathBuf, pin::Pin};
use tokio::io::{AsyncRead, AsyncWrite, BufReader};
use tokio::sync::mpsc;

pub type BoxReader = Pin<Box<dyn AsyncRead + Send>>;
pub type BoxWriter = Pin<Box<dyn AsyncWrite + Send>>;
pub type CoreEventSender = mpsc::Sender<punch_core::SessionEvent>;

#[async_trait]
/// Backend contract for sidecar operations.
///
/// Implementations must observe the supplied cancellation token and finish any
/// asynchronous audit/active-state cleanup before returning. Transport and file
/// resources must remain owned by the returned future so dropping that future
/// after the cancellation deadline releases them synchronously through RAII.
pub trait CoreAdapter: Send + Sync + 'static {
    /// Make a code, announce it as an event and chat with the devices using it.
    async fn generate(
        &self,
        uses: u32,
        events: CoreEventSender,
        cancellation: CancellationToken,
    ) -> anyhow::Result<(String, ConnectionResult)>;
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
        uses: u32,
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
        uses: u32,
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
    async fn generate(
        &self,
        uses: u32,
        events: CoreEventSender,
        cancellation: CancellationToken,
    ) -> anyhow::Result<(String, ConnectionResult)> {
        // The end of the input means leaving, so keep it open.
        let (_open, silence) = tokio::io::duplex(1);
        self.client_with_events(events, cancellation)
            .host_chat(uses, false, BufReader::new(silence), tokio::io::sink())
            .await
    }

    async fn connect(
        &self,
        code: String,
        log: bool,
        events: CoreEventSender,
        cancellation: CancellationToken,
    ) -> anyhow::Result<ConnectionResult> {
        let (_open, silence) = tokio::io::duplex(1);
        self.client_with_events(events, cancellation)
            .connect(&code, log, BufReader::new(silence), tokio::io::sink())
            .await
    }

    async fn send_file(
        &self,
        path: PathBuf,
        uses: u32,
        events: CoreEventSender,
        cancellation: CancellationToken,
    ) -> anyhow::Result<(String, TransferResult)> {
        self.client_with_events(events, cancellation)
            .send_file(path, uses)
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
        uses: u32,
        events: CoreEventSender,
        cancellation: CancellationToken,
    ) -> anyhow::Result<(String, ForwardResult)> {
        self.client_with_events(events, cancellation)
            .forward_expose(port, protocol, uses)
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
        events: CoreEventSender,
        cancellation: CancellationToken,
    ) -> anyhow::Result<(String, u64)> {
        self.client_with_events(events, cancellation)
            .pipe_send(reader)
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
