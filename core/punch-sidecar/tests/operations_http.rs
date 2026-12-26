use async_trait::async_trait;
use axum::{
    body::{to_bytes, Body},
    http::{Request, StatusCode},
    response::Response,
};
use futures_util::StreamExt;
use punch_core::{
    ConnectionKind, ConnectionResult, ConsentDecision, ConsentOutcome, ForwardProtocol,
    ForwardResult, SessionEvent, TransferProgress, TransferResult,
};
use punch_sidecar::{
    app,
    operations::{BoxReader, BoxWriter, CoreAdapter, CoreEventSender},
    AppState, LifecycleState,
};
use serde_json::{json, Value};
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Duration,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tower::ServiceExt;

const CODE: &str = "7421-K7M-Q2X";

#[derive(Debug, Default)]
struct MockCore {
    hold_port: Option<u16>,
    resource_bound: Option<Arc<AtomicBool>>,
    resource_dropped: Option<Arc<AtomicBool>>,
}

struct DropSignal(Arc<AtomicBool>);

impl Drop for DropSignal {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}

#[async_trait]
impl CoreAdapter for MockCore {
    async fn generate(
        &self,
        uses: u32,
        events: CoreEventSender,
        cancellation: punch_core::CancellationToken,
    ) -> anyhow::Result<(String, ConnectionResult)> {
        if uses == 98 {
            anyhow::bail!("generation failed")
        }
        if uses == 97 {
            panic!("generation panic")
        }
        let _ = events
            .send(SessionEvent::TokenGenerated {
                code: CODE.into(),
                token_type: "T-No".into(),
            })
            .await;
        cancellation.cancelled().await;
        anyhow::bail!("operation cancelled")
    }

    async fn connect(
        &self,
        code: String,
        _log: bool,
        events: CoreEventSender,
        cancellation: punch_core::CancellationToken,
    ) -> anyhow::Result<ConnectionResult> {
        if let Some(port) = self.hold_port {
            let _listener =
                tokio::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, port)).await?;
            let _drop_signal = self.resource_dropped.clone().map(DropSignal);
            if let Some(bound) = &self.resource_bound {
                bound.store(true, Ordering::Release);
            }
            return std::future::pending().await;
        }
        match &code[..4] {
            "9998" => anyhow::bail!("connection timed out"),
            "9997" => panic!("mock panic"),
            "9996" => std::future::pending().await,
            "9995" => {
                cancellation.cancelled().await;
                anyhow::bail!("operation cancelled")
            }
            _ => {}
        }
        let _ = events
            .send(SessionEvent::ConnectionEstablished {
                connection: ConnectionKind::Direct,
            })
            .await;
        Ok(ConnectionResult {
            connection: ConnectionKind::Direct,
            bytes_sent: 0,
            bytes_received: 0,
        })
    }

    async fn send_file(
        &self,
        path: PathBuf,
        _uses: u32,
        events: CoreEventSender,
        cancellation: punch_core::CancellationToken,
    ) -> anyhow::Result<(String, TransferResult)> {
        if path.to_string_lossy().contains("slow-transfer") {
            cancellation.cancelled().await;
            anyhow::bail!("operation cancelled")
        }
        let total = std::fs::metadata(&path)?.len();
        let _ = events
            .send(SessionEvent::TokenGenerated {
                code: CODE.into(),
                token_type: "T-No".into(),
            })
            .await;
        let _ = events
            .send(SessionEvent::TransferProgress(TransferProgress {
                transferred: total,
                total,
                chunk: Some(0),
            }))
            .await;
        Ok((
            CODE.into(),
            TransferResult {
                path,
                bytes_transferred: total,
                resumed: false,
                checksum_verified: true,
            },
        ))
    }

    async fn receive_file(
        &self,
        _code: String,
        destination: PathBuf,
        decision: ConsentDecision,
        events: CoreEventSender,
        _cancellation: punch_core::CancellationToken,
    ) -> anyhow::Result<ConsentOutcome<TransferResult>> {
        if !decision.is_accepted() {
            return Ok(ConsentOutcome::Rejected);
        }
        let _ = events
            .send(SessionEvent::TransferProgress(TransferProgress {
                transferred: 45,
                total: 100,
                chunk: Some(0),
            }))
            .await;
        Ok(ConsentOutcome::Accepted(TransferResult {
            path: destination.join("received.bin"),
            bytes_transferred: 100,
            resumed: true,
            checksum_verified: true,
        }))
    }

    async fn forward(
        &self,
        port: u16,
        protocol: ForwardProtocol,
        _uses: u32,
        events: CoreEventSender,
        _cancellation: punch_core::CancellationToken,
    ) -> anyhow::Result<(String, ForwardResult)> {
        if port == u16::MAX {
            anyhow::bail!("port already in use")
        }
        let _ = events.send(SessionEvent::ForwardStream { count: 3 }).await;
        Ok((
            CODE.into(),
            ForwardResult {
                local_port: port,
                remote_port: port,
                protocol,
            },
        ))
    }

    async fn forward_connect(
        &self,
        _code: String,
        local_port: Option<u16>,
        decision: ConsentDecision,
        events: CoreEventSender,
        _cancellation: punch_core::CancellationToken,
    ) -> anyhow::Result<ConsentOutcome<ForwardResult>> {
        if !decision.is_accepted() {
            return Ok(ConsentOutcome::Rejected);
        }
        let _ = events
            .send(SessionEvent::ForwardReady {
                local_port: local_port.unwrap_or(50123),
                remote_port: 8096,
                protocol: ForwardProtocol::Tcp,
            })
            .await;
        Ok(ConsentOutcome::Accepted(ForwardResult {
            local_port: local_port.unwrap_or(8096),
            remote_port: 8096,
            protocol: ForwardProtocol::Tcp,
        }))
    }
    async fn pipe_send(
        &self,
        mut reader: BoxReader,
        _events: CoreEventSender,
        _cancellation: punch_core::CancellationToken,
    ) -> anyhow::Result<(String, u64)> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await?;
        Ok((CODE.into(), bytes.len() as u64))
    }

    async fn pipe_receive(
        &self,
        _code: String,
        mut writer: BoxWriter,
        _events: CoreEventSender,
        _cancellation: punch_core::CancellationToken,
    ) -> anyhow::Result<u64> {
        writer.write_all(b"streamed pipe").await?;
        writer.shutdown().await?;
        Ok(13)
    }
}

fn state() -> AppState {
    AppState::with_core_and_token(
        "ws://mock",
        Arc::new(MockCore::default()),
        "test-sidecar-capability-token",
    )
}

fn json_request(method: &str, uri: &str, body: Value) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(uri)
        .header("origin", "http://localhost:7777")
        .header("authorization", "Bearer test-sidecar-capability-token")
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap()
}

async fn value(response: Response) -> Value {
    serde_json::from_slice(&to_bytes(response.into_body(), 1024 * 1024).await.unwrap()).unwrap()
}

async fn wait_state(state: &AppState, name: &str, wanted: LifecycleState) {
    tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            if state.store.get(name).await.unwrap().state == wanted {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn generate_returns_a_live_code_and_rejects_invalid_options() {
    for (name, body, kind) in [
        ("temporary", json!({"uses":null}), "T-No"),
        ("limited", json!({"uses":3}), "Q-No"),
    ] {
        let state = state();
        let response = app(state.clone())
            .oneshot(json_request(
                "POST",
                &format!("/session/{name}/generate"),
                body,
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let body = value(response).await;
        assert_eq!(
            body,
            json!({"name":name,"code":CODE,"token_type":kind,"state":"waiting"})
        );
        // The code works only while something is waiting for the other device.
        assert_eq!(state.active_task_count().await, 1);
        state.shutdown().await;
        assert_eq!(state.active_task_count().await, 0);
    }
    for body in [json!({"permanent":true}), json!({"uses":0})] {
        let response = app(state())
            .oneshot(json_request("POST", "/session/bad/generate", body))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    }
}

#[tokio::test]
async fn schedules_connect_send_and_both_pipe_transports() {
    let state = state();
    let router = app(state.clone());
    let response = router
        .clone()
        .oneshot(json_request(
            "POST",
            "/session/connect/connect",
            json!({"code":"4829-K7M-Q2X","log":false}),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::ACCEPTED);
    wait_state(&state, "connect", LifecycleState::Closed).await;

    let path = std::env::temp_dir().join("punch-sidecar-http-test.bin");
    std::fs::write(&path, b"file data").unwrap();
    let response = router
        .clone()
        .oneshot(json_request(
            "POST",
            "/session/upload/send",
            json!({"path":path,"uses":2}),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::ACCEPTED);
    wait_state(&state, "upload", LifecycleState::Closed).await;
    assert_eq!(
        state
            .store
            .get("upload")
            .await
            .unwrap()
            .progress
            .unwrap()
            .completed,
        9
    );
    std::fs::remove_file(path).unwrap();

    let response = router
        .clone()
        .oneshot(
            Request::post("/session/input/pipe-send?uses=1")
                .header("origin", "http://localhost:7777")
                .header("authorization", "Bearer test-sidecar-capability-token")
                .header("content-type", "application/octet-stream")
                .body(Body::from("stream input"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::ACCEPTED);
    wait_state(&state, "input", LifecycleState::Closed).await;

    let response = router
        .oneshot(json_request(
            "POST",
            "/session/output/pipe-recv",
            json!({"code":"7421-K7M-Q2X","decision":"accept"}),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        &to_bytes(response.into_body(), 1024).await.unwrap()[..],
        b"streamed pipe"
    );
    wait_state(&state, "output", LifecycleState::Closed).await;
}

#[tokio::test]
async fn consent_acceptance_rejection_and_forward_port_failure_are_explicit() {
    let state = state();
    let router = app(state.clone());
    let response = router
        .clone()
        .oneshot(json_request(
            "POST",
            "/session/download/receive",
            json!({"code":"7421-K7M-Q2X","destination":"downloads"}),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::ACCEPTED);
    assert_eq!(value(response).await["state"], "waiting_for_consent");
    let response = router
        .clone()
        .oneshot(json_request(
            "POST",
            "/session/download/consent",
            json!({"decision":"accept"}),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::ACCEPTED);
    wait_state(&state, "download", LifecycleState::Closed).await;

    router
        .clone()
        .oneshot(json_request(
            "POST",
            "/session/rejected/forward-connect",
            json!({"code":"4829-K7M-Q2X","local_port":8096}),
        ))
        .await
        .unwrap();
    let response = router
        .clone()
        .oneshot(json_request(
            "POST",
            "/session/rejected/consent",
            json!({"decision":"reject"}),
        ))
        .await
        .unwrap();
    assert_eq!(value(response).await["state"], "rejected");

    router
        .clone()
        .oneshot(json_request(
            "POST",
            "/session/conflict/forward",
            json!({"port":65535,"protocol":"tcp","uses":null}),
        ))
        .await
        .unwrap();
    router
        .oneshot(json_request(
            "POST",
            "/session/conflict/consent",
            json!({"decision":"accept"}),
        ))
        .await
        .unwrap();
    wait_state(&state, "conflict", LifecycleState::Failed).await;
    assert!(state
        .store
        .get("conflict")
        .await
        .unwrap()
        .last_error
        .unwrap()
        .contains("already in use"));
}

#[tokio::test]
async fn failures_panics_duplicates_missing_files_and_cancellation_are_contained() {
    let state = state();
    let router = app(state.clone());
    router
        .clone()
        .oneshot(json_request(
            "POST",
            "/session/failure/connect",
            json!({"code":"9998-K7M-Q2X"}),
        ))
        .await
        .unwrap();
    wait_state(&state, "failure", LifecycleState::Failed).await;
    router
        .clone()
        .oneshot(json_request(
            "POST",
            "/session/panic/connect",
            json!({"code":"9997-K7M-Q2X"}),
        ))
        .await
        .unwrap();
    wait_state(&state, "panic", LifecycleState::Failed).await;
    assert!(state
        .store
        .get("panic")
        .await
        .unwrap()
        .last_error
        .unwrap()
        .contains("panicked"));

    let first = router
        .clone()
        .oneshot(json_request(
            "POST",
            "/session/live/connect",
            json!({"code":"9996-K7M-Q2X"}),
        ))
        .await
        .unwrap();
    assert_eq!(first.status(), StatusCode::ACCEPTED);
    let duplicate = router
        .clone()
        .oneshot(json_request(
            "POST",
            "/session/live/connect",
            json!({"code":"4829-K7M-Q2X"}),
        ))
        .await
        .unwrap();
    assert_eq!(duplicate.status(), StatusCode::CONFLICT);
    let cancelled = router
        .clone()
        .oneshot(json_request("POST", "/session/live/cancel", json!({})))
        .await
        .unwrap();
    assert_eq!(value(cancelled).await["state"], "cancelled");
    assert!(state.store.cancellation_token("live").await.is_none());

    let missing = router
        .oneshot(json_request(
            "POST",
            "/session/missing/send",
            json!({"path":"definitely-missing.file","uses":null}),
        ))
        .await
        .unwrap();
    assert_eq!(missing.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn progress_and_forward_stream_events_are_sanitized_structures() {
    let state = state();
    let mut events = state.events.subscribe();
    let router = app(state.clone());
    let path = std::env::temp_dir().join("punch-sidecar-event-test.bin");
    std::fs::write(&path, b"12345").unwrap();
    router
        .clone()
        .oneshot(json_request(
            "POST",
            "/session/events/send",
            json!({"path":path}),
        ))
        .await
        .unwrap();
    let progress = tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            let event = events.recv().await.unwrap();
            if event.event == punch_sidecar::EventKind::TransferProgress {
                break event;
            }
        }
    })
    .await
    .unwrap();
    assert_eq!(
        progress.data,
        json!({"percent":100,"bytes_completed":5,"bytes_total":5})
    );
    assert!(!progress
        .data
        .to_string()
        .contains("punch-sidecar-event-test"));
    std::fs::remove_file(path).unwrap();

    router
        .clone()
        .oneshot(json_request(
            "POST",
            "/session/web/forward",
            json!({"port":8096,"protocol":"tcp"}),
        ))
        .await
        .unwrap();
    router
        .oneshot(json_request(
            "POST",
            "/session/web/consent",
            json!({"decision":"accept"}),
        ))
        .await
        .unwrap();
    let stream = tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            let event = events.recv().await.unwrap();
            if event.event == punch_sidecar::EventKind::ForwardStream {
                break event;
            }
        }
    })
    .await
    .unwrap();
    assert_eq!(stream.data, json!({"count":3}));
}

#[tokio::test]
async fn independent_sessions_complete_and_release_task_handles() {
    let state = state();
    let router = app(state.clone());
    let mut starts = Vec::new();
    for index in 0..32 {
        starts.push(router.clone().oneshot(json_request(
            "POST",
            &format!("/session/independent-{index}/connect"),
            json!({"code":"4829-K7M-Q2X"}),
        )));
    }
    for start in starts {
        assert_eq!(start.await.unwrap().status(), StatusCode::ACCEPTED);
    }
    for index in 0..32 {
        wait_state(
            &state,
            &format!("independent-{index}"),
            LifecycleState::Closed,
        )
        .await;
    }
    tokio::time::timeout(Duration::from_secs(2), async {
        while state.active_task_count().await != 0 {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn delete_during_connect_and_transfer_cleans_up_before_returning() {
    let state = state();
    let router = app(state.clone());
    router
        .clone()
        .oneshot(json_request(
            "POST",
            "/session/delete-connect/connect",
            json!({"code":"9995-K7M-Q2X"}),
        ))
        .await
        .unwrap();
    let response = router
        .clone()
        .oneshot(
            Request::delete("/session/delete-connect")
                .header("origin", "http://localhost:7777")
                .header("authorization", "Bearer test-sidecar-capability-token")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(state.active_task_count().await, 0);

    let path = std::env::temp_dir().join("punch-sidecar-slow-transfer.bin");
    std::fs::write(&path, b"payload").unwrap();
    router
        .clone()
        .oneshot(json_request(
            "POST",
            "/session/delete-transfer/send",
            json!({"path":path}),
        ))
        .await
        .unwrap();
    let response = router
        .oneshot(
            Request::delete("/session/delete-transfer")
                .header("origin", "http://localhost:7777")
                .header("authorization", "Bearer test-sidecar-capability-token")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(state.active_task_count().await, 0);
    std::fs::remove_file(path).unwrap();
}

#[tokio::test]
async fn deletion_racing_with_completion_is_contained() {
    let state = state();
    let router = app(state.clone());
    for index in 0..100 {
        let name = format!("race-{index}");
        let start = router
            .clone()
            .oneshot(json_request(
                "POST",
                &format!("/session/{name}/connect"),
                json!({"code":"4829-K7M-Q2X"}),
            ))
            .await
            .unwrap();
        assert_eq!(start.status(), StatusCode::ACCEPTED);
        let delete = router
            .clone()
            .oneshot(
                Request::delete(format!("/session/{name}"))
                    .header("origin", "http://localhost:7777")
                    .header("authorization", "Bearer test-sidecar-capability-token")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(delete.status(), StatusCode::OK);
    }
    assert!(state.store.list().await.is_empty());
    assert_eq!(state.active_task_count().await, 0);
}

#[tokio::test(start_paused = true)]
async fn shutdown_aborts_an_operation_after_the_cancellation_timeout() {
    let state = state();
    app(state.clone())
        .oneshot(json_request(
            "POST",
            "/session/stubborn/connect",
            json!({"code":"9996-K7M-Q2X"}),
        ))
        .await
        .unwrap();
    assert_eq!(state.active_task_count().await, 1);
    let shutdown_state = state.clone();
    let shutdown = tokio::spawn(async move { shutdown_state.shutdown().await });
    tokio::task::yield_now().await;
    tokio::time::advance(Duration::from_secs(3)).await;
    tokio::task::yield_now().await;
    tokio::time::advance(Duration::from_secs(3)).await;
    shutdown.await.unwrap();
    tokio::task::yield_now().await;
    assert_eq!(state.active_task_count().await, 0);
    assert_eq!(
        state.store.get("stubborn").await.unwrap().state,
        LifecycleState::Cancelled
    );
}

#[tokio::test(start_paused = true)]
async fn forced_abort_drops_transport_resources_and_releases_the_port() {
    let probe = tokio::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let address = probe.local_addr().unwrap();
    drop(probe);
    let bound = Arc::new(AtomicBool::new(false));
    let dropped = Arc::new(AtomicBool::new(false));
    let state = AppState::with_core_and_token(
        "ws://mock",
        Arc::new(MockCore {
            hold_port: Some(address.port()),
            resource_bound: Some(Arc::clone(&bound)),
            resource_dropped: Some(Arc::clone(&dropped)),
        }),
        "test-sidecar-capability-token",
    );
    app(state.clone())
        .oneshot(json_request(
            "POST",
            "/session/transport/connect",
            json!({"code":"9996-K7M-Q2X"}),
        ))
        .await
        .unwrap();
    while !bound.load(Ordering::Acquire) {
        tokio::task::yield_now().await;
    }
    let shutdown_state = state.clone();
    let shutdown = tokio::spawn(async move { shutdown_state.shutdown().await });
    tokio::task::yield_now().await;
    tokio::time::advance(Duration::from_secs(6)).await;
    shutdown.await.unwrap();
    tokio::task::yield_now().await;

    assert!(dropped.load(Ordering::Acquire));
    assert_eq!(state.active_task_count().await, 0);
    let rebound = tokio::net::TcpListener::bind(address).await.unwrap();
    drop(rebound);
}

#[tokio::test]
async fn graceful_shutdown_with_active_session_releases_listener_and_tasks() {
    let state = state();
    app(state.clone())
        .oneshot(json_request(
            "POST",
            "/session/shutdown-active/connect",
            json!({"code":"9995-K7M-Q2X"}),
        ))
        .await
        .unwrap();
    let listener = tokio::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let address = listener.local_addr().unwrap();
    let (stop, stopped) = tokio::sync::oneshot::channel();
    let server_state = state.clone();
    let server = tokio::spawn(async move {
        punch_sidecar::serve(listener, server_state, async move {
            let _ = stopped.await;
        })
        .await
        .unwrap();
    });
    stop.send(()).unwrap();
    tokio::time::timeout(Duration::from_secs(3), server)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(state.active_task_count().await, 0);
    let rebound = tokio::net::TcpListener::bind(address).await.unwrap();
    drop(rebound);
}

#[tokio::test]
async fn shutdown_closes_a_real_local_signalling_websocket() {
    let listener = tokio::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let address = listener.local_addr().unwrap();
    let (registered, registration) = tokio::sync::oneshot::channel();
    let signalling = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let mut websocket = tokio_tungstenite::accept_async(stream).await.unwrap();
        let message = websocket.next().await.unwrap().unwrap();
        let payload: Value = serde_json::from_str(message.to_text().unwrap()).unwrap();
        assert_eq!(payload["type"], "join");
        assert_eq!(payload["slot"], "4829");
        assert!(!payload.to_string().contains("K7M"));
        let _ = registered.send(());
        while websocket.next().await.is_some() {}
    });

    let state =
        AppState::new_with_token(format!("ws://{address}"), "test-sidecar-capability-token");
    let response = app(state.clone())
        .oneshot(json_request(
            "POST",
            "/session/real-signal/connect",
            json!({"code":"4829-K7M-Q2X"}),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::ACCEPTED);
    tokio::time::timeout(Duration::from_secs(3), registration)
        .await
        .unwrap()
        .unwrap();

    state.shutdown().await;
    tokio::time::timeout(Duration::from_secs(3), signalling)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(state.active_task_count().await, 0);
    let rebound = tokio::net::TcpListener::bind(address).await.unwrap();
    drop(rebound);
}

#[tokio::test]
async fn invalid_ports_and_oversized_json_have_stable_status_codes() {
    let router = app(state());
    let response = router
        .clone()
        .oneshot(json_request(
            "POST",
            "/session/zero-port/forward",
            json!({"port":0,"protocol":"tcp"}),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert_eq!(value(response).await["error"]["code"], "invalid_request");

    let response = router
        .oneshot(
            Request::post("/session/large/connect")
                .header("origin", "http://localhost:7777")
                .header("authorization", "Bearer test-sidecar-capability-token")
                .header("content-type", "application/json")
                .body(Body::from(format!(
                    "{{\"code\":\"{}\"}}",
                    "1".repeat(70_000)
                )))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(value(response).await["error"]["code"], "payload_too_large");

    let response = app(state())
        .oneshot(
            Request::post("/session/large-pipe/pipe-send")
                .header("origin", "http://localhost:7777")
                .header("authorization", "Bearer test-sidecar-capability-token")
                .header("content-type", "application/octet-stream")
                .header("content-length", "70000")
                .body(Body::from(vec![0_u8; 70_000]))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);
}

#[tokio::test]
async fn a_chosen_local_port_is_reported() {
    let state = state();
    let router = app(state.clone());
    for (path, body) in [
        ("forward-connect", json!({"code":CODE})),
        ("consent", json!({"decision":"accept"})),
    ] {
        let uri = format!("/session/auto/{path}");
        let response = router
            .clone()
            .oneshot(json_request("POST", &uri, body))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::ACCEPTED);
    }
    wait_state(&state, "auto", LifecycleState::Closed).await;
    let snapshot = state.store.get("auto").await.unwrap();
    assert_eq!(snapshot.metadata["local_port"], 50123);
}
