use crate::{
    error::ApiError,
    events::{Event, EventHub, EventKind},
    operations::{
        BoxReader, BoxWriter, CoreAdapter, CoreEventSender, PunchCoreAdapter, TokenOptions,
    },
    session::{LifecycleState, OperationType, Progress, SessionSnapshot, SessionStore, TokenKind},
};
use axum::{
    body::{Body, BodyDataStream},
    extract::{
        rejection::{JsonRejection, QueryRejection},
        DefaultBodyLimit, Path, Query, State, WebSocketUpgrade,
    },
    http::{header, HeaderMap, HeaderValue, Method, Request, StatusCode, Uri},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use futures_util::TryStreamExt;
use punch_core::{ConsentDecision, ForwardProtocol, SessionEvent};
use rand::{rngs::OsRng, RngCore};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::{
    collections::HashMap,
    io,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc,
    },
    time::Duration,
};
use tokio::{
    sync::{mpsc, Mutex, Notify},
    task::AbortHandle,
};
use tokio_util::io::{ReaderStream, StreamReader};
use tower_http::cors::{AllowOrigin, CorsLayer};

const MAX_REQUEST_BODY_BYTES: usize = 64 * 1024;
const OPERATION_CANCEL_GRACE: Duration = Duration::from_secs(2);
const DELETE_GRACE: Duration = Duration::from_secs(3);
const SHUTDOWN_GRACE: Duration = Duration::from_secs(5);
const WEBSOCKET_SEND_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_WEBSOCKET_CLIENTS: usize = 32;

#[derive(Clone)]
pub struct AppState {
    pub store: SessionStore,
    pub events: EventHub,
    pub server: Arc<str>,
    core: Arc<dyn CoreAdapter>,
    pending: Arc<Mutex<HashMap<String, PendingOperation>>>,
    tasks: Arc<TaskRegistry>,
    shutting_down: Arc<AtomicBool>,
    shutdown: punch_core::CancellationToken,
    lifecycle_gate: Arc<Mutex<()>>,
    websocket_clients: Arc<AtomicUsize>,
    api_token: Arc<str>,
}

#[derive(Debug, Default)]
struct TaskRegistry {
    tasks: Mutex<HashMap<String, AbortHandle>>,
    changed: Notify,
}

impl std::fmt::Debug for AppState {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("AppState")
            .field("server", &self.server)
            .finish_non_exhaustive()
    }
}

impl AppState {
    pub fn new(server: impl Into<String>) -> Self {
        let server = server.into();
        Self::with_core(server.clone(), Arc::new(PunchCoreAdapter::new(server)))
    }

    pub fn new_with_token(server: impl Into<String>, api_token: impl Into<String>) -> Self {
        let server = server.into();
        Self::with_core_and_token(
            server.clone(),
            Arc::new(PunchCoreAdapter::new(server)),
            api_token,
        )
    }

    pub fn with_core(server: impl Into<String>, core: Arc<dyn CoreAdapter>) -> Self {
        let mut secret = [0u8; 32];
        OsRng.fill_bytes(&mut secret);
        let api_token = secret
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();
        Self::with_core_and_token(server, core, api_token)
    }

    pub fn with_core_and_token(
        server: impl Into<String>,
        core: Arc<dyn CoreAdapter>,
        api_token: impl Into<String>,
    ) -> Self {
        Self {
            store: SessionStore::default(),
            events: EventHub::default(),
            server: Arc::from(server.into()),
            core,
            pending: Arc::new(Mutex::new(HashMap::new())),
            tasks: Arc::new(TaskRegistry::default()),
            shutting_down: Arc::new(AtomicBool::new(false)),
            shutdown: punch_core::CancellationToken::new(),
            lifecycle_gate: Arc::new(Mutex::new(())),
            websocket_clients: Arc::new(AtomicUsize::new(0)),
            api_token: Arc::from(api_token.into()),
        }
    }

    /// Per-process capability required by native HTTP clients that do not send Origin.
    pub fn api_token(&self) -> &str {
        &self.api_token
    }

    pub async fn create_session(
        &self,
        request: CreateSessionRequest,
    ) -> Result<SessionSnapshot, ApiError> {
        let _gate = self.lifecycle_gate.lock().await;
        self.create_session_locked(request).await
    }

    async fn create_session_locked(
        &self,
        request: CreateSessionRequest,
    ) -> Result<SessionSnapshot, ApiError> {
        if self.shutting_down.load(Ordering::Acquire) {
            return Err(ApiError::ShuttingDown);
        }
        if self.tasks.tasks.lock().await.contains_key(&request.name) {
            return Err(ApiError::OperationConflict(format!(
                "session {:?} is still being cleaned up",
                request.name
            )));
        }
        if let Some(code) = request.code.as_deref() {
            validate_code(code)?;
        }
        let snapshot = self
            .store
            .create(
                request.name,
                request.code,
                request.token_type,
                request.operation,
                request.metadata,
            )
            .await?;
        self.events
            .publish(Event::session(EventKind::SessionCreated, &snapshot));
        Ok(snapshot)
    }

    pub async fn transition_session(
        &self,
        name: &str,
        next: LifecycleState,
        error: Option<String>,
    ) -> Result<SessionSnapshot, ApiError> {
        let snapshot = self.store.transition(name, next, error).await?;
        let kind = match next {
            LifecycleState::Connected => EventKind::SessionConnected,
            LifecycleState::Closed => EventKind::SessionClosed,
            LifecycleState::Failed => EventKind::SessionFailed,
            LifecycleState::Cancelled => EventKind::SessionCancelled,
            _ => EventKind::SessionStateChanged,
        };
        self.events.publish(Event::session(kind, &snapshot));
        Ok(snapshot)
    }

    pub async fn delete_session(&self, name: &str) -> Result<SessionSnapshot, ApiError> {
        let _gate = self.lifecycle_gate.lock().await;
        self.pending.lock().await.remove(name);
        let (snapshot, was_live) = self.store.delete(name).await?;
        self.events.publish(Event::session(
            if was_live {
                EventKind::SessionCancelled
            } else {
                EventKind::SessionClosed
            },
            &snapshot,
        ));
        self.wait_for_task(name, DELETE_GRACE).await;
        Ok(snapshot)
    }

    async fn wait_for_task(&self, name: &str, grace: Duration) {
        let wait = async {
            loop {
                let changed = self.tasks.changed.notified();
                if !self.tasks.tasks.lock().await.contains_key(name) {
                    return;
                }
                changed.await;
            }
        };
        if tokio::time::timeout(grace, wait).await.is_err() {
            if let Some(task) = self.tasks.tasks.lock().await.get(name).cloned() {
                task.abort();
            }
            let _ = tokio::time::timeout(Duration::from_millis(100), async {
                loop {
                    let changed = self.tasks.changed.notified();
                    if !self.tasks.tasks.lock().await.contains_key(name) {
                        break;
                    }
                    changed.await;
                }
            })
            .await;
        }
    }

    /// Cancel all operations, allow bounded cooperative cleanup, then abort stragglers.
    pub async fn shutdown(&self) {
        {
            let _gate = self.lifecycle_gate.lock().await;
            if self.shutting_down.swap(true, Ordering::AcqRel) {
                return;
            }
            self.shutdown.cancel();
            self.pending.lock().await.clear();
            for snapshot in self.store.cancel_all().await {
                self.events
                    .publish(Event::session(EventKind::SessionCancelled, &snapshot));
            }
        }
        let wait = async {
            loop {
                let changed = self.tasks.changed.notified();
                if self.tasks.tasks.lock().await.is_empty() {
                    return;
                }
                changed.await;
            }
        };
        if tokio::time::timeout(SHUTDOWN_GRACE, wait).await.is_err() {
            let tasks: Vec<_> = self.tasks.tasks.lock().await.values().cloned().collect();
            for task in tasks {
                task.abort();
            }
            tokio::task::yield_now().await;
        }
    }

    #[doc(hidden)]
    pub async fn active_task_count(&self) -> usize {
        self.tasks.tasks.lock().await.len()
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct HealthResponse {
    pub status: &'static str,
    pub service: &'static str,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreateSessionRequest {
    pub name: String,
    #[serde(default)]
    pub code: Option<String>,
    pub token_type: TokenKind,
    pub operation: OperationType,
    #[serde(default)]
    pub metadata: Map<String, Value>,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct GenerateRequest {
    #[serde(default)]
    pub uses: Option<u32>,
    #[serde(default)]
    pub permanent: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConnectRequest {
    pub code: String,
    #[serde(default)]
    pub log: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SendRequest {
    pub path: PathBuf,
    #[serde(flatten)]
    pub token: GenerateRequest,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReceiveRequest {
    pub code: String,
    pub destination: PathBuf,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ForwardRequest {
    pub port: u16,
    pub protocol: ForwardProtocol,
    #[serde(flatten)]
    pub token: GenerateRequest,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ForwardConnectRequest {
    pub code: String,
    #[serde(default)]
    pub local_port: Option<u16>,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct PipeSendQuery {
    #[serde(default)]
    pub uses: Option<u32>,
    #[serde(default)]
    pub permanent: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PipeReceiveRequest {
    pub code: String,
    pub decision: ConsentDecision,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConsentRequest {
    pub decision: ConsentDecision,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct OperationResponse {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    pub token_type: TokenKind,
    pub state: LifecycleState,
}

impl From<SessionSnapshot> for OperationResponse {
    fn from(snapshot: SessionSnapshot) -> Self {
        Self {
            name: snapshot.name,
            code: snapshot.code,
            token_type: snapshot.token_type,
            state: snapshot.state,
        }
    }
}

#[derive(Debug, Clone)]
enum PendingOperation {
    Receive(ReceiveRequest),
    Forward(ForwardRequest),
    ForwardConnect(ForwardConnectRequest),
}

pub fn app(state: AppState) -> Router {
    let cors = CorsLayer::new()
        .allow_origin(AllowOrigin::predicate(|origin: &HeaderValue, _| {
            loopback_origin_allowed(origin)
        }))
        .allow_methods([Method::GET, Method::POST, Method::DELETE, Method::OPTIONS])
        .allow_headers([header::CONTENT_TYPE, header::AUTHORIZATION]);
    Router::new()
        .route("/health", get(health))
        .route("/sessions", get(list_sessions).post(create_session))
        .route("/session/:name", get(get_session).delete(delete_session))
        .route("/session/:name/generate", post(generate))
        .route("/session/:name/connect", post(connect))
        .route("/session/:name/send", post(send_file))
        .route("/session/:name/receive", post(receive_file))
        .route("/session/:name/forward", post(forward))
        .route("/session/:name/forward-connect", post(forward_connect))
        .route("/session/:name/pipe-send", post(pipe_send))
        .route("/session/:name/pipe-recv", post(pipe_receive))
        .route("/session/:name/consent", post(consent))
        .route("/session/:name/cancel", post(cancel))
        .route("/ws", get(websocket))
        .fallback(not_found)
        .layer(DefaultBodyLimit::max(MAX_REQUEST_BODY_BYTES))
        .layer(middleware::from_fn_with_state(
            state.clone(),
            enforce_local_authorization,
        ))
        .layer(cors)
        .with_state(state)
}

async fn enforce_local_authorization(
    State(state): State<AppState>,
    request: Request<Body>,
    next: Next,
) -> Response {
    if request
        .headers()
        .get(header::ORIGIN)
        .is_some_and(|origin| !loopback_origin_allowed(origin))
    {
        return ApiError::ForbiddenOrigin.into_response();
    }
    let bearer = request
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "));
    let websocket_capability = request
        .headers()
        .get(header::SEC_WEBSOCKET_PROTOCOL)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| {
            value
                .split(',')
                .map(str::trim)
                .find_map(|protocol| protocol.strip_prefix("punch-token."))
        });
    if bearer
        .or(websocket_capability)
        .is_some_and(|candidate| constant_time_eq(candidate, state.api_token()))
    {
        next.run(request).await
    } else {
        ApiError::Unauthorized.into_response()
    }
}

fn loopback_origin_allowed(origin: &HeaderValue) -> bool {
    origin
        .to_str()
        .ok()
        .and_then(|value| value.parse::<Uri>().ok())
        .is_some_and(|uri| {
            matches!(uri.scheme_str(), Some("http" | "https"))
                && uri.host().is_some_and(|host| {
                    host.eq_ignore_ascii_case("localhost")
                        || host == "127.0.0.1"
                        || host == "[::1]"
                        || host == "::1"
                })
        })
}

fn constant_time_eq(candidate: &str, expected: &str) -> bool {
    let candidate = candidate.as_bytes();
    let expected = expected.as_bytes();
    let mut difference = candidate.len() ^ expected.len();
    for index in 0..candidate.len().max(expected.len()) {
        difference |= usize::from(
            candidate.get(index).copied().unwrap_or(0) ^ expected.get(index).copied().unwrap_or(0),
        );
    }
    difference == 0
}

async fn health() -> Json<HealthResponse> {
    Json(HealthResponse {
        status: "ok",
        service: "punch-sidecar",
    })
}
async fn list_sessions(State(state): State<AppState>) -> Json<Vec<SessionSnapshot>> {
    Json(state.store.list().await)
}

async fn create_session(
    State(state): State<AppState>,
    request: Result<Json<CreateSessionRequest>, JsonRejection>,
) -> Result<impl IntoResponse, ApiError> {
    let Json(request) = json_request(request)?;
    Ok((
        StatusCode::CREATED,
        Json(state.create_session(request).await?),
    ))
}

async fn get_session(
    State(state): State<AppState>,
    Path(name): Path<String>,
) -> Result<Json<SessionSnapshot>, ApiError> {
    Ok(Json(state.store.get(&name).await?))
}
async fn delete_session(
    State(state): State<AppState>,
    Path(name): Path<String>,
) -> Result<Json<SessionSnapshot>, ApiError> {
    Ok(Json(state.delete_session(&name).await?))
}

async fn generate(
    State(state): State<AppState>,
    Path(name): Path<String>,
    request: Result<Json<GenerateRequest>, JsonRejection>,
) -> Result<(StatusCode, Json<OperationResponse>), ApiError> {
    let Json(request) = json_request(request)?;
    let options = token_options(&request)?;
    let gate = state.lifecycle_gate.lock().await;
    create_operation(&state, &name, token_kind(options), OperationType::Generate).await?;
    let cancellation = state
        .store
        .cancellation_token(&name)
        .await
        .ok_or(ApiError::ShuttingDown)?;
    let core = Arc::clone(&state.core);
    let (sender, receiver) = tokio::sync::oneshot::channel();
    let task_cancellation = cancellation.clone();
    let task = tokio::spawn(async move {
        let result = tokio::select! {
            result = core.generate(options) => result,
            _ = task_cancellation.cancelled() => anyhow::bail!("operation cancelled"),
        };
        let _ = sender.send(result);
        Ok::<(), anyhow::Error>(())
    });
    let abort = task.abort_handle();
    state.tasks.tasks.lock().await.insert(name.clone(), abort);
    let registry = state.clone();
    let task_name = name.clone();
    tokio::spawn(async move {
        let _ = task.await;
        task_finished(&registry, &task_name).await;
    });
    drop(gate);
    let result = receiver.await;
    let _gate = state.lifecycle_gate.lock().await;
    if cancellation.is_cancelled() {
        return Err(ApiError::OperationConflict("operation cancelled".into()));
    }
    let generated = match result {
        Ok(Ok(code)) => code,
        Ok(Err(error)) => {
            let message = public_error(&error);
            state
                .transition_session(&name, LifecycleState::Failed, Some(message.clone()))
                .await?;
            return Err(ApiError::CoreOperation(message));
        }
        Err(error) => {
            let _ = error;
            let message = "operation task panicked".to_string();
            state
                .transition_session(&name, LifecycleState::Failed, Some(message.clone()))
                .await?;
            return Err(ApiError::CoreOperation(message));
        }
    };
    state.store.set_code(&name, generated).await?;
    let snapshot = state
        .transition_session(&name, LifecycleState::Waiting, None)
        .await?;
    Ok((StatusCode::OK, Json(snapshot.into())))
}

async fn connect(
    State(state): State<AppState>,
    Path(name): Path<String>,
    request: Result<Json<ConnectRequest>, JsonRejection>,
) -> Result<(StatusCode, Json<OperationResponse>), ApiError> {
    let _gate = state.lifecycle_gate.lock().await;
    let Json(request) = json_request(request)?;
    validate_code(&request.code)?;
    start_waiting(&state, &name, TokenKind::TNo, OperationType::Connect).await?;
    let core = Arc::clone(&state.core);
    schedule(
        &state,
        name.clone(),
        move |events, cancellation| async move {
            core.connect(request.code, request.log, events, cancellation)
                .await
        },
    )
    .await;
    accepted(&state, &name).await
}

async fn send_file(
    State(state): State<AppState>,
    Path(name): Path<String>,
    request: Result<Json<SendRequest>, JsonRejection>,
) -> Result<(StatusCode, Json<OperationResponse>), ApiError> {
    let _gate = state.lifecycle_gate.lock().await;
    let Json(request) = json_request(request)?;
    let options = token_options(&request.token)?;
    if request.path.as_os_str().is_empty()
        || request.path.as_os_str().to_string_lossy().len() > 4096
        || !request.path.is_file()
    {
        return Err(ApiError::InvalidRequest(
            "source file does not exist or is not a regular file".into(),
        ));
    }
    refuse_permanent(options)?;
    start_waiting(&state, &name, token_kind(options), OperationType::SendFile).await?;
    let core = Arc::clone(&state.core);
    schedule(
        &state,
        name.clone(),
        move |events, cancellation| async move {
            core.send_file(request.path, options, events, cancellation)
                .await
        },
    )
    .await;
    accepted(&state, &name).await
}

async fn receive_file(
    State(state): State<AppState>,
    Path(name): Path<String>,
    request: Result<Json<ReceiveRequest>, JsonRejection>,
) -> Result<(StatusCode, Json<OperationResponse>), ApiError> {
    let _gate = state.lifecycle_gate.lock().await;
    let Json(request) = json_request(request)?;
    validate_pairing_code(&request.code)?;
    validate_destination(&request.destination)?;
    consent_gate(
        &state,
        &name,
        TokenKind::TNo,
        OperationType::ReceiveFile,
        PendingOperation::Receive(request),
    )
    .await
}

async fn forward(
    State(state): State<AppState>,
    Path(name): Path<String>,
    request: Result<Json<ForwardRequest>, JsonRejection>,
) -> Result<(StatusCode, Json<OperationResponse>), ApiError> {
    let _gate = state.lifecycle_gate.lock().await;
    let Json(request) = json_request(request)?;
    validate_port(request.port, "port")?;
    let options = token_options(&request.token)?;
    consent_gate(
        &state,
        &name,
        token_kind(options),
        OperationType::Forward,
        PendingOperation::Forward(request),
    )
    .await
}

async fn forward_connect(
    State(state): State<AppState>,
    Path(name): Path<String>,
    request: Result<Json<ForwardConnectRequest>, JsonRejection>,
) -> Result<(StatusCode, Json<OperationResponse>), ApiError> {
    let _gate = state.lifecycle_gate.lock().await;
    let Json(request) = json_request(request)?;
    validate_code(&request.code)?;
    if let Some(port) = request.local_port {
        validate_port(port, "local_port")?;
    }
    consent_gate(
        &state,
        &name,
        TokenKind::TNo,
        OperationType::ForwardConnect,
        PendingOperation::ForwardConnect(request),
    )
    .await
}

async fn pipe_send(
    State(state): State<AppState>,
    Path(name): Path<String>,
    query: Result<Query<PipeSendQuery>, QueryRejection>,
    headers: HeaderMap,
    body: Body,
) -> Result<(StatusCode, Json<OperationResponse>), ApiError> {
    let _gate = state.lifecycle_gate.lock().await;
    let Query(query) =
        query.map_err(|rejection| ApiError::InvalidRequest(rejection.body_text()))?;
    if headers
        .get(header::CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<u64>().ok())
        .is_some_and(|length| length > MAX_REQUEST_BODY_BYTES as u64)
    {
        return Err(ApiError::PayloadTooLarge);
    }
    let options = token_options(&GenerateRequest {
        uses: query.uses,
        permanent: query.permanent,
    })?;
    refuse_permanent(options)?;
    if options.uses.is_some_and(|uses| uses > 1) {
        return Err(ApiError::InvalidRequest(
            "a pipe can have only one receiver".into(),
        ));
    }
    start_waiting(&state, &name, token_kind(options), OperationType::PipeSend).await?;
    let stream: BodyDataStream = body.into_data_stream();
    let stream =
        futures_util::stream::try_unfold((stream, 0usize), |(mut stream, received)| async move {
            let Some(chunk) = stream.try_next().await.map_err(io::Error::other)? else {
                return Ok(None);
            };
            let received = received.saturating_add(chunk.len());
            if received > MAX_REQUEST_BODY_BYTES {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "request body exceeds the 65536 byte limit",
                ));
            }
            Ok(Some((chunk, (stream, received))))
        });
    let reader: BoxReader = Box::pin(StreamReader::new(stream));
    let core = Arc::clone(&state.core);
    schedule(
        &state,
        name.clone(),
        move |events, cancellation| async move {
            core.pipe_send(reader, options, events, cancellation).await
        },
    )
    .await;
    accepted(&state, &name).await
}

async fn pipe_receive(
    State(state): State<AppState>,
    Path(name): Path<String>,
    request: Result<Json<PipeReceiveRequest>, JsonRejection>,
) -> Result<Response, ApiError> {
    let _gate = state.lifecycle_gate.lock().await;
    let Json(request) = json_request(request)?;
    validate_pairing_code(&request.code)?;
    create_operation(&state, &name, TokenKind::TNo, OperationType::PipeReceive).await?;
    state
        .transition_session(&name, LifecycleState::WaitingForConsent, None)
        .await?;
    if !request.decision.is_accepted() {
        let snapshot = state
            .transition_session(&name, LifecycleState::Rejected, None)
            .await?;
        return Ok((
            StatusCode::FORBIDDEN,
            Json(OperationResponse::from(snapshot)),
        )
            .into_response());
    }
    state
        .transition_session(&name, LifecycleState::Accepted, None)
        .await?;
    state
        .transition_session(&name, LifecycleState::Active, None)
        .await?;
    let (writer, reader) = tokio::io::duplex(64 * 1024);
    let writer: BoxWriter = Box::pin(writer);
    let core = Arc::clone(&state.core);
    schedule(
        &state,
        name.clone(),
        move |events, cancellation| async move {
            core.pipe_receive(request.code, writer, events, cancellation)
                .await
        },
    )
    .await;
    Ok((
        [(header::CONTENT_TYPE, "application/octet-stream")],
        Body::from_stream(ReaderStream::new(reader)),
    )
        .into_response())
}

async fn consent(
    State(state): State<AppState>,
    Path(name): Path<String>,
    request: Result<Json<ConsentRequest>, JsonRejection>,
) -> Result<(StatusCode, Json<OperationResponse>), ApiError> {
    let _gate = state.lifecycle_gate.lock().await;
    let Json(request) = json_request(request)?;
    let pending =
        state.pending.lock().await.remove(&name).ok_or_else(|| {
            ApiError::ConsentNotPending("session is not waiting for consent".into())
        })?;
    if !request.decision.is_accepted() {
        let snapshot = state
            .transition_session(&name, LifecycleState::Rejected, None)
            .await?;
        return Ok((StatusCode::OK, Json(snapshot.into())));
    }
    state
        .transition_session(&name, LifecycleState::Accepted, None)
        .await?;
    state
        .transition_session(&name, LifecycleState::Waiting, None)
        .await?;
    let core = Arc::clone(&state.core);
    match pending {
        PendingOperation::Receive(request) => {
            schedule(
                &state,
                name.clone(),
                move |events, cancellation| async move {
                    core.receive_file(
                        request.code,
                        request.destination,
                        ConsentDecision::Accept,
                        events,
                        cancellation,
                    )
                    .await
                },
            )
            .await
        }
        PendingOperation::Forward(request) => {
            let options = token_options(&request.token)?;
            schedule(
                &state,
                name.clone(),
                move |events, cancellation| async move {
                    core.forward(
                        request.port,
                        request.protocol,
                        options,
                        events,
                        cancellation,
                    )
                    .await
                },
            )
            .await;
        }
        PendingOperation::ForwardConnect(request) => {
            schedule(
                &state,
                name.clone(),
                move |events, cancellation| async move {
                    core.forward_connect(
                        request.code,
                        request.local_port,
                        ConsentDecision::Accept,
                        events,
                        cancellation,
                    )
                    .await
                },
            )
            .await
        }
    }
    accepted(&state, &name).await
}

async fn cancel(
    State(state): State<AppState>,
    Path(name): Path<String>,
) -> Result<Json<OperationResponse>, ApiError> {
    let _gate = state.lifecycle_gate.lock().await;
    state.pending.lock().await.remove(&name);
    let snapshot = state.store.cancel(&name).await?;
    state
        .events
        .publish(Event::session(EventKind::SessionCancelled, &snapshot));
    Ok(Json(snapshot.into()))
}

async fn consent_gate(
    state: &AppState,
    name: &str,
    token_kind: TokenKind,
    operation: OperationType,
    pending: PendingOperation,
) -> Result<(StatusCode, Json<OperationResponse>), ApiError> {
    create_operation(state, name, token_kind, operation).await?;
    let snapshot = state
        .transition_session(name, LifecycleState::WaitingForConsent, None)
        .await?;
    state.pending.lock().await.insert(name.to_string(), pending);
    Ok((StatusCode::ACCEPTED, Json(snapshot.into())))
}

async fn start_waiting(
    state: &AppState,
    name: &str,
    token_kind: TokenKind,
    operation: OperationType,
) -> Result<(), ApiError> {
    create_operation(state, name, token_kind, operation).await?;
    state
        .transition_session(name, LifecycleState::Waiting, None)
        .await?;
    Ok(())
}

async fn create_operation(
    state: &AppState,
    name: &str,
    token_kind: TokenKind,
    operation: OperationType,
) -> Result<SessionSnapshot, ApiError> {
    state
        .create_session_locked(CreateSessionRequest {
            name: name.to_string(),
            code: None,
            token_type: token_kind,
            operation,
            metadata: Map::new(),
        })
        .await
}

fn token_options(request: &GenerateRequest) -> Result<TokenOptions, ApiError> {
    if request.permanent && request.uses.is_some() {
        return Err(ApiError::InvalidRequest(
            "uses and permanent cannot be combined".into(),
        ));
    }
    if request.uses == Some(0) {
        return Err(ApiError::InvalidRequest(
            "uses must be greater than zero".into(),
        ));
    }
    Ok(TokenOptions {
        uses: request.uses,
        permanent: request.permanent,
    })
}

fn refuse_permanent(options: TokenOptions) -> Result<(), ApiError> {
    if options.permanent {
        return Err(ApiError::InvalidRequest(
            "permanent codes are not available for files and pipes".into(),
        ));
    }
    Ok(())
}

fn token_kind(options: TokenOptions) -> TokenKind {
    if options.permanent {
        TokenKind::PNo
    } else if options.uses.is_some() {
        TokenKind::QNo
    } else {
        TokenKind::TNo
    }
}

fn validate_code(code: &str) -> Result<(), ApiError> {
    if code.len() == 4 && code.bytes().all(|byte| byte.is_ascii_digit()) {
        Ok(())
    } else {
        Err(ApiError::InvalidRequest(
            "code must contain exactly four digits".into(),
        ))
    }
}

fn validate_pairing_code(code: &str) -> Result<(), ApiError> {
    punch_core::code::PairingCode::parse(code)
        .map(drop)
        .map_err(|error| ApiError::InvalidRequest(error.to_string()))
}

fn validate_destination(destination: &std::path::Path) -> Result<(), ApiError> {
    if destination.as_os_str().is_empty()
        || destination.is_file()
        || destination.as_os_str().to_string_lossy().len() > 4096
    {
        Err(ApiError::InvalidRequest(
            "destination must be a directory path".into(),
        ))
    } else {
        Ok(())
    }
}

fn validate_port(port: u16, field: &str) -> Result<(), ApiError> {
    if port == 0 {
        Err(ApiError::InvalidRequest(format!(
            "{field} must be between 1 and 65535"
        )))
    } else {
        Ok(())
    }
}

fn json_request<T>(request: Result<Json<T>, JsonRejection>) -> Result<Json<T>, ApiError> {
    request.map_err(|rejection| {
        if rejection.status() == StatusCode::PAYLOAD_TOO_LARGE {
            ApiError::PayloadTooLarge
        } else {
            ApiError::InvalidRequest(rejection.body_text())
        }
    })
}

fn public_error(error: &anyhow::Error) -> String {
    use punch_core::rendezvous::RendezvousError;
    match error.downcast_ref() {
        // Free text from the server stays private; the others are fixed texts.
        Some(RendezvousError::Server(_)) | None => {}
        Some(known) => return known.to_string(),
    }
    let message = error.to_string();
    if message.to_ascii_lowercase().contains("cancelled") {
        "operation cancelled".into()
    } else {
        crate::events::sanitize_error(&message)
    }
}

async fn accepted(
    state: &AppState,
    name: &str,
) -> Result<(StatusCode, Json<OperationResponse>), ApiError> {
    Ok((
        StatusCode::ACCEPTED,
        Json(state.store.get(name).await?.into()),
    ))
}

struct AbortOnDrop(AbortHandle);
impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

async fn schedule<F, Fut, T>(state: &AppState, name: String, operation: F)
where
    F: FnOnce(CoreEventSender, punch_core::CancellationToken) -> Fut + Send + 'static,
    Fut: std::future::Future<Output = anyhow::Result<T>> + Send + 'static,
    T: Send + 'static,
{
    let task_state = state.clone();
    let (event_sender, mut event_receiver) = mpsc::channel(256);
    let cancellation = state.store.cancellation_token(&name).await;
    let (start_sender, start_receiver) = tokio::sync::oneshot::channel();
    let task_name = name.clone();
    let task = tokio::spawn(async move {
        let _ = start_receiver.await;
        let Some(cancellation) = cancellation else {
            return;
        };
        let event_state = task_state.clone();
        let event_name = task_name.clone();
        let event_task = tokio::spawn(async move {
            while let Some(event) = event_receiver.recv().await {
                apply_core_event(&event_state, &event_name, event).await;
            }
        });
        let _events_guard = AbortOnDrop(event_task.abort_handle());
        let mut inner = tokio::spawn(operation(event_sender, cancellation.clone()));
        let _operation_guard = AbortOnDrop(inner.abort_handle());
        let result = tokio::select! {
            biased;
            joined = &mut inner => Some(joined),
            _ = cancellation.cancelled() => {
                match tokio::time::timeout(OPERATION_CANCEL_GRACE, &mut inner).await {
                    Ok(joined) => Some(joined),
                    Err(_) => {
                        inner.abort();
                        let _ = inner.await;
                        None
                    }
                }
            }
        };
        cancellation.cancel();
        let _ = event_task.await;
        match result {
            Some(Ok(Ok(_))) => finish_success(&task_state, &task_name).await,
            Some(Ok(Err(error))) => {
                finish_failure(&task_state, &task_name, public_error(&error)).await
            }
            Some(Err(error)) if error.is_panic() => {
                finish_failure(
                    &task_state,
                    &task_name,
                    "operation task panicked".to_string(),
                )
                .await
            }
            Some(Err(_)) | None => {}
        }
    });
    let abort_handle = task.abort_handle();
    state
        .tasks
        .tasks
        .lock()
        .await
        .insert(name.clone(), abort_handle);
    let _ = start_sender.send(());
    let registry_state = state.clone();
    tokio::spawn(async move {
        let _ = task.await;
        task_finished(&registry_state, &name).await;
    });
}

async fn task_finished(state: &AppState, name: &str) {
    state.tasks.tasks.lock().await.remove(name);
    state.tasks.changed.notify_waiters();
}

async fn apply_core_event(state: &AppState, name: &str, event: SessionEvent) {
    match event {
        SessionEvent::TokenGenerated { code, .. } => {
            let _ = state.store.set_code(name, code).await;
        }
        SessionEvent::ConnectionEstablished { .. } => {
            let _ = state
                .transition_session(name, LifecycleState::Connected, None)
                .await;
        }
        SessionEvent::TransferProgress(progress) => {
            if state
                .store
                .set_progress(
                    name,
                    Progress {
                        completed: progress.transferred,
                        total: Some(progress.total),
                        unit: Some("bytes".into()),
                    },
                )
                .await
                .is_err()
            {
                return;
            }
            let percent = progress_percent(progress.transferred, progress.total);
            state.events.publish(Event::new(EventKind::TransferProgress, Some(name.to_string()), json!({"percent":percent,"bytes_completed":progress.transferred,"bytes_total":progress.total})));
        }
        SessionEvent::ForwardStream { count } => {
            if state
                .store
                .get(name)
                .await
                .is_ok_and(|s| !s.state.is_terminal())
            {
                state.events.publish(Event::new(
                    EventKind::ForwardStream,
                    Some(name.to_string()),
                    json!({"count": count}),
                ));
            }
        }
        SessionEvent::State { state: core_state } => {
            if state
                .store
                .get(name)
                .await
                .is_ok_and(|s| !s.state.is_terminal())
            {
                state.events.publish(Event::new(
                    EventKind::SessionStateChanged,
                    Some(name.to_string()),
                    json!({"state":core_state}),
                ));
            }
        }
        SessionEvent::ConsentRequired { .. }
        | SessionEvent::ConsentResolved { .. }
        | SessionEvent::Completed { .. }
        | SessionEvent::Retrying { .. }
        | SessionEvent::Warning { .. }
        | SessionEvent::PeerMessage { .. } => {}
    }
}

fn progress_percent(completed: u64, total: u64) -> u64 {
    if total == 0 {
        100
    } else {
        (((completed as u128) * 100) / (total as u128)).min(100) as u64
    }
}

async fn finish_success(state: &AppState, name: &str) {
    let Ok(snapshot) = state.store.get(name).await else {
        return;
    };
    if snapshot.state.is_terminal() {
        return;
    }
    if matches!(
        snapshot.state,
        LifecycleState::Waiting | LifecycleState::Connected
    ) {
        let _ = state
            .transition_session(name, LifecycleState::Active, None)
            .await;
    }
    let _ = state
        .transition_session(name, LifecycleState::Closed, None)
        .await;
}

async fn finish_failure(state: &AppState, name: &str, error: String) {
    let Ok(snapshot) = state.store.get(name).await else {
        return;
    };
    if snapshot.state.is_terminal() {
        return;
    }
    let _ = state
        .transition_session(name, LifecycleState::Failed, Some(error))
        .await;
}

async fn websocket(ws: WebSocketUpgrade, State(state): State<AppState>) -> Response {
    if state
        .websocket_clients
        .fetch_update(Ordering::AcqRel, Ordering::Acquire, |current| {
            (current < MAX_WEBSOCKET_CLIENTS).then_some(current + 1)
        })
        .is_err()
    {
        return ApiError::ResourceLimit.into_response();
    }
    let failed_clients = Arc::clone(&state.websocket_clients);
    let protocol = format!("punch-token.{}", state.api_token());
    ws.protocols([protocol])
        .on_failed_upgrade(move |_| {
            failed_clients.fetch_sub(1, Ordering::AcqRel);
        })
        .on_upgrade(move |socket| websocket_client(socket, state))
}

async fn websocket_client(mut socket: axum::extract::ws::WebSocket, state: AppState) {
    use axum::extract::ws::Message;
    use tokio::sync::broadcast::error::RecvError;
    struct ClientGuard(Arc<AtomicUsize>);
    impl Drop for ClientGuard {
        fn drop(&mut self) {
            self.0.fetch_sub(1, Ordering::AcqRel);
        }
    }
    let _guard = ClientGuard(Arc::clone(&state.websocket_clients));
    let mut events = state.events.subscribe();
    let Ok(payload) = serde_json::to_string(&Event::connected(state.store.list().await)) else {
        return;
    };
    if send_ws(&mut socket, Message::Text(payload)).await.is_err() {
        return;
    }
    loop {
        tokio::select! {
            _ = state.shutdown.cancelled() => {
                let _ = send_ws(&mut socket, Message::Close(None)).await;
                break;
            }
            message = socket.recv() => match message {
                Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                Some(Ok(Message::Ping(payload))) => {
                    if send_ws(&mut socket, Message::Pong(payload)).await.is_err() { break; }
                }
                _ => {}
            },
            event = events.recv() => match event {
                Ok(event) => {
                    let Ok(payload) = serde_json::to_string(&event) else { continue };
                    if send_ws(&mut socket, Message::Text(payload)).await.is_err() { break; }
                }
                Err(RecvError::Lagged(dropped)) => {
                    let event = Event::new(
                        EventKind::ResyncRequired,
                        None,
                        json!({
                            "dropped_events": dropped,
                            "sessions": state.store.list().await.into_iter().map(|snapshot| json!({
                                "name": snapshot.name,
                                "state": snapshot.state,
                                "operation": snapshot.operation,
                                "token_type": snapshot.token_type,
                            })).collect::<Vec<_>>()
                        }),
                    );
                    let Ok(payload) = serde_json::to_string(&event) else { continue };
                    if send_ws(&mut socket, Message::Text(payload)).await.is_err() { break; }
                }
                Err(RecvError::Closed) => break,
            }
        }
    }
}

async fn send_ws(
    socket: &mut axum::extract::ws::WebSocket,
    message: axum::extract::ws::Message,
) -> Result<(), ()> {
    tokio::time::timeout(WEBSOCKET_SEND_TIMEOUT, socket.send(message))
        .await
        .map_err(|_| ())?
        .map_err(|_| ())
}

async fn not_found(_request: Request<Body>) -> ApiError {
    ApiError::RouteNotFound
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn deletion_waits_for_registration_then_cancels_the_owned_operation() {
        let state = AppState::new_with_token("ws://127.0.0.1:9", "synthetic-test-token");
        let gate = state.lifecycle_gate.lock().await;
        start_waiting(&state, "race", TokenKind::TNo, OperationType::Connect)
            .await
            .unwrap();
        let deleting = {
            let state = state.clone();
            tokio::spawn(async move { state.delete_session("race").await })
        };
        tokio::task::yield_now().await;
        assert!(!deleting.is_finished());
        schedule(&state, "race".into(), |_, cancellation| async move {
            cancellation.cancelled().await;
            Ok(())
        })
        .await;
        drop(gate);
        deleting.await.unwrap().unwrap();
        assert_eq!(state.active_task_count().await, 0);
        assert!(state.store.get("race").await.is_err());
        let snapshot = state
            .create_session(CreateSessionRequest {
                name: "race".into(),
                code: None,
                token_type: TokenKind::TNo,
                operation: OperationType::Connect,
                metadata: Map::new(),
            })
            .await
            .unwrap();
        assert_eq!(snapshot.state, LifecycleState::Created);
    }

    #[test]
    fn progress_calculation_is_bounded_and_overflow_safe() {
        assert_eq!(progress_percent(0, 0), 100);
        assert_eq!(progress_percent(5, 10), 50);
        assert_eq!(progress_percent(11, 10), 100);
        assert_eq!(progress_percent(u64::MAX, u64::MAX), 100);
    }

    #[test]
    fn token_options_validate_combinations_and_kind() {
        assert!(token_options(&GenerateRequest {
            uses: Some(0),
            permanent: false
        })
        .is_err());
        assert!(token_options(&GenerateRequest {
            uses: Some(1),
            permanent: true
        })
        .is_err());
        assert_eq!(
            token_kind(
                token_options(&GenerateRequest {
                    uses: Some(2),
                    permanent: false
                })
                .unwrap()
            ),
            TokenKind::QNo
        );
        assert_eq!(
            token_kind(
                token_options(&GenerateRequest {
                    uses: None,
                    permanent: true
                })
                .unwrap()
            ),
            TokenKind::PNo
        );
    }
}
