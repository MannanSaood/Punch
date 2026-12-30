use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::future::Future;
use std::path::PathBuf;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use tokio::sync::{broadcast, mpsc, oneshot, Notify};

/// A caller-owned decision for an operation that requires explicit consent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConsentDecision {
    Accept,
    Reject,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "outcome", content = "result", rename_all = "snake_case")]
pub enum ConsentOutcome<T> {
    Accepted(T),
    Rejected,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConsentRequest {
    pub request_id: String,
    pub operation: String,
    pub summary: String,
}

impl ConsentDecision {
    pub fn is_accepted(self) -> bool {
        matches!(self, Self::Accept)
    }
}

/// Transport selected for a peer session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionKind {
    Direct,
    Relay,
}

/// Why something ended, for programs that show more than the message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FailureKind {
    /// The server cannot be reached.
    Offline,
    /// The two devices have versions of Punch that do not understand each other.
    OtherIsOlder,
    OtherIsNewer,
    /// Only direct connections are allowed, and there is none.
    NoDirectPath,
    /// The connection broke off.
    Lost,
    Declined,
    /// What was entered cannot be a code.
    InvalidCode,
}

/// An error whose kind matters. Find it with [`anyhow::Error::downcast_ref`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    pub kind: FailureKind,
    message: String,
}

impl Failure {
    pub(crate) fn new(kind: FailureKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
        }
    }
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Failure {}

/// Gets what a terminal of this computer shows, so that a person here can watch.
#[derive(Clone)]
pub(crate) struct Watcher(Arc<dyn Fn(String) + Send + Sync>);

impl std::fmt::Debug for Watcher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Watcher")
    }
}

/// Structured completion information for a peer session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConnectionResult {
    pub connection: ConnectionKind,
    pub bytes_sent: u64,
    pub bytes_received: u64,
}

/// Structured completion information for a file transfer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransferResult {
    pub path: PathBuf,
    pub bytes_transferred: u64,
    pub resumed: bool,
    pub checksum_verified: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForwardResult {
    pub local_port: u16,
    pub remote_port: u16,
    pub protocol: crate::ForwardProtocol,
}

/// Progress that is independent of any terminal progress-bar implementation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransferProgress {
    pub transferred: u64,
    pub total: u64,
    pub chunk: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SessionEvent {
    State {
        state: String,
    },
    TokenGenerated {
        code: String,
        token_type: String,
    },
    /// Sent again when a relayed connection becomes direct, or the reverse.
    ConnectionEstablished {
        connection: ConnectionKind,
    },
    /// The session waits a moment for a direct path before it uses a relay.
    SeekingDirectPath,
    TransferProgress(TransferProgress),
    /// One of the files is complete, checked and in its place.
    FileSaved {
        index: u32,
        path: PathBuf,
    },
    /// A forwarded port can be used now, at `local_port` of this device.
    ForwardReady {
        local_port: u16,
        remote_port: u16,
        protocol: crate::ForwardProtocol,
    },
    ForwardStream {
        count: u32,
    },
    /// About once a second while a port is used: how many connections are open,
    /// and how much went through both ways since the last time.
    ForwardTraffic {
        streams: u32,
        bytes: u64,
    },
    /// A paired device got a terminal of this computer.
    TerminalOpened {
        id: String,
        device: String,
        /// How long it can last.
        minutes: u32,
    },
    TerminalClosed {
        id: String,
        end: crate::devices::terminal::End,
    },
    PeerMessage {
        direction: String,
        text: String,
    },
    ConsentRequired {
        request_id: String,
        operation: String,
        summary: String,
    },
    ConsentResolved {
        decision: ConsentDecision,
    },
    Retrying {
        operation: String,
        attempt: u32,
    },
    Completed {
        operation: String,
    },
    Warning {
        message: String,
    },
}

/// Cooperative cancellation primitive used by all non-interactive operations.
#[derive(Clone, Debug, Default)]
pub struct CancellationToken {
    inner: Arc<CancellationState>,
}

#[derive(Debug, Default)]
struct CancellationState {
    cancelled: AtomicBool,
    notify: Notify,
}

impl CancellationToken {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        if !self.inner.cancelled.swap(true, Ordering::SeqCst) {
            self.inner.notify.notify_waiters();
        }
    }

    pub fn is_cancelled(&self) -> bool {
        self.inner.cancelled.load(Ordering::SeqCst)
    }

    pub async fn cancelled(&self) {
        loop {
            let notified = self.inner.notify.notified();
            if self.is_cancelled() {
                return;
            }
            notified.await;
        }
    }

    pub fn check(&self) -> anyhow::Result<()> {
        anyhow::ensure!(!self.is_cancelled(), "operation cancelled");
        Ok(())
    }
}

#[derive(Clone, Debug)]
pub struct OperationContext {
    events: broadcast::Sender<SessionEvent>,
    consent_requests: broadcast::Sender<ConsentRequest>,
    pending_consent: Arc<std::sync::Mutex<HashMap<String, oneshot::Sender<ConsentDecision>>>>,
    cancellation: CancellationToken,
    direct_only: bool,
    watcher: Option<Watcher>,
    terminals: Option<mpsc::UnboundedSender<SessionEvent>>,
}

/// `1` makes every operation direct-only, unless its context says otherwise.
pub const DIRECT_ONLY_VARIABLE: &str = "PUNCH_DIRECT_ONLY";

#[derive(Clone, Debug)]
pub struct ConsentResponder {
    pending: Arc<std::sync::Mutex<HashMap<String, oneshot::Sender<ConsentDecision>>>>,
}

impl ConsentResponder {
    pub fn provide(&self, request_id: &str, decision: ConsentDecision) -> bool {
        self.pending
            .lock()
            .ok()
            .and_then(|mut pending| pending.remove(request_id))
            .is_some_and(|sender| sender.send(decision).is_ok())
    }
}

impl Default for OperationContext {
    fn default() -> Self {
        let (events, _) = broadcast::channel(128);
        let (consent_requests, _) = broadcast::channel(32);
        Self {
            events,
            consent_requests,
            pending_consent: Arc::new(std::sync::Mutex::new(HashMap::new())),
            cancellation: CancellationToken::new(),
            direct_only: std::env::var(DIRECT_ONLY_VARIABLE).is_ok_and(|value| value == "1"),
            watcher: None,
            terminals: None,
        }
    }
}

impl OperationContext {
    /// Never send any of the session's data through a relay. A relay may still
    /// help the two devices to find each other. It is enough if one side asks
    /// for this, and the session fails if there is no direct path.
    pub fn with_direct_only(mut self, direct_only: bool) -> Self {
        self.direct_only = direct_only;
        self
    }

    /// Give `show` everything that hosted terminals show. It must not wait.
    pub fn with_watcher(mut self, show: impl Fn(String) + Send + Sync + 'static) -> Self {
        self.watcher = Some(Watcher(Arc::new(show)));
        self
    }

    /// Terminals that open and close, without ever missing one. A paired device
    /// can cause many other events, and [`Self::subscribe`] drops old ones.
    pub fn terminals(&mut self) -> mpsc::UnboundedReceiver<SessionEvent> {
        let (sender, receiver) = mpsc::unbounded_channel();
        self.terminals = Some(sender);
        receiver
    }

    pub(crate) fn watcher(&self) -> Option<Arc<dyn Fn(String) + Send + Sync>> {
        self.watcher.as_ref().map(|it| Arc::clone(&it.0))
    }

    pub fn is_direct_only(&self) -> bool {
        self.direct_only
    }

    pub fn subscribe(&self) -> broadcast::Receiver<SessionEvent> {
        self.events.subscribe()
    }

    pub fn cancellation_token(&self) -> CancellationToken {
        self.cancellation.clone()
    }

    pub fn subscribe_consent(&self) -> broadcast::Receiver<ConsentRequest> {
        self.consent_requests.subscribe()
    }

    pub fn consent_responder(&self) -> ConsentResponder {
        ConsentResponder {
            pending: Arc::clone(&self.pending_consent),
        }
    }

    pub fn emit(&self, event: SessionEvent) {
        let terminal = matches!(
            event,
            SessionEvent::TerminalOpened { .. } | SessionEvent::TerminalClosed { .. }
        );
        if let (true, Some(terminals)) = (terminal, &self.terminals) {
            let _ = terminals.send(event.clone());
        }
        let _ = self.events.send(event);
    }

    pub fn resolve_consent(&self, decision: ConsentDecision) -> bool {
        self.emit(SessionEvent::ConsentResolved { decision });
        decision.is_accepted()
    }

    pub async fn request_consent(
        &self,
        operation: impl Into<String>,
        summary: impl Into<String>,
    ) -> anyhow::Result<ConsentDecision> {
        let request = ConsentRequest {
            request_id: uuid::Uuid::new_v4().to_string(),
            operation: operation.into(),
            summary: summary.into(),
        };
        let (sender, receiver) = oneshot::channel();
        self.pending_consent
            .lock()
            .map_err(|_| anyhow::anyhow!("consent state poisoned"))?
            .insert(request.request_id.clone(), sender);
        self.emit(SessionEvent::ConsentRequired {
            request_id: request.request_id.clone(),
            operation: request.operation.clone(),
            summary: request.summary.clone(),
        });
        if self.consent_requests.send(request.clone()).is_err() {
            self.pending_consent
                .lock()
                .map_err(|_| anyhow::anyhow!("consent state poisoned"))?
                .remove(&request.request_id);
            anyhow::bail!("no consent handler is subscribed");
        }

        let cancellation = self.cancellation_token();
        let decision = tokio::select! {
            _ = cancellation.cancelled() => {
                self.pending_consent
                    .lock()
                    .map_err(|_| anyhow::anyhow!("consent state poisoned"))?
                    .remove(&request.request_id);
                anyhow::bail!("operation cancelled");
            }
            result = receiver => result.map_err(|_| anyhow::anyhow!("consent handler dropped"))?,
        };
        self.resolve_consent(decision);
        Ok(decision)
    }

    pub fn provide_consent(&self, request_id: &str, decision: ConsentDecision) -> bool {
        self.consent_responder().provide(request_id, decision)
    }

    pub async fn cancellable<T, F>(&self, future: F) -> anyhow::Result<T>
    where
        F: Future<Output = anyhow::Result<T>>,
    {
        let cancellation = self.cancellation_token();
        tokio::select! {
            _ = cancellation.cancelled() => anyhow::bail!("operation cancelled"),
            result = future => result,
        }
    }
}

/// Explicit, cloneable configuration for non-interactive consumers.
#[derive(Clone, Debug)]
pub struct PunchClient {
    server: Arc<str>,
    context: OperationContext,
}

#[derive(Clone, Debug)]
pub struct OperationHandle {
    context: OperationContext,
}

impl OperationHandle {
    pub fn subscribe(&self) -> broadcast::Receiver<SessionEvent> {
        self.context.subscribe()
    }

    pub fn subscribe_consent(&self) -> broadcast::Receiver<ConsentRequest> {
        self.context.subscribe_consent()
    }

    pub fn cancellation_token(&self) -> CancellationToken {
        self.context.cancellation_token()
    }

    pub fn cancel(&self) {
        self.context.cancellation_token().cancel();
    }

    pub fn provide_consent(&self, request_id: &str, decision: ConsentDecision) -> bool {
        self.context.provide_consent(request_id, decision)
    }
}

impl PunchClient {
    pub fn new(server: impl Into<String>) -> Self {
        Self {
            server: Arc::from(server.into()),
            context: OperationContext::default(),
        }
    }

    /// See [`OperationContext::with_direct_only`].
    pub fn with_direct_only(mut self, direct_only: bool) -> Self {
        self.context = self.context.with_direct_only(direct_only);
        self
    }

    pub fn server(&self) -> &str {
        &self.server
    }

    pub fn subscribe(&self) -> broadcast::Receiver<SessionEvent> {
        self.context.subscribe()
    }

    pub fn cancellation_token(&self) -> CancellationToken {
        self.context.cancellation_token()
    }

    pub fn context(&self) -> OperationContext {
        self.context.clone()
    }

    /// Create an independently cancellable client scope and its operation handle.
    pub fn operation(&self) -> (Self, OperationHandle) {
        let context = OperationContext::default().with_direct_only(self.context.is_direct_only());
        (
            Self {
                server: Arc::clone(&self.server),
                context: context.clone(),
            },
            OperationHandle { context },
        )
    }
}
