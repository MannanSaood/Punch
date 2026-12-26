use axum::{
    body::{to_bytes, Body},
    http::{header, Request, StatusCode},
};
use futures_util::StreamExt;
use punch_sidecar::{app, AppState, CreateSessionRequest, OperationType, TokenKind};
use serde_json::{json, Value};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tower::ServiceExt;

const TEST_TOKEN: &str = "test-sidecar-capability-token";

fn request(method: &str, uri: &str, body: impl Into<Body>) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(uri)
        .header(header::ORIGIN, "http://localhost:7777")
        .header(header::AUTHORIZATION, format!("Bearer {TEST_TOKEN}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(body.into())
        .unwrap()
}

async fn json_body(response: axum::response::Response) -> Value {
    serde_json::from_slice(&to_bytes(response.into_body(), 1024 * 1024).await.unwrap()).unwrap()
}

#[tokio::test]
async fn health_session_listing_lookup_invalid_state_and_delete_contract() {
    let state = AppState::new_with_token("ws://127.0.0.1:9", TEST_TOKEN);
    let router = app(state);

    let response = router
        .clone()
        .oneshot(request("GET", "/health", Body::empty()))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        json_body(response).await,
        json!({"status":"ok","service":"punch-sidecar"})
    );

    let create = json!({
        "name":"contract",
        "code":"7421-K7M-Q2X",
        "token_type":"T-No",
        "operation":"connect",
        "metadata":{"source":"test"}
    });
    let response = router
        .clone()
        .oneshot(request("POST", "/sessions", create.to_string()))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CREATED);

    let duplicate = router
        .clone()
        .oneshot(request("POST", "/sessions", create.to_string()))
        .await
        .unwrap();
    assert_eq!(duplicate.status(), StatusCode::CONFLICT);
    assert_eq!(
        json_body(duplicate).await["error"]["code"],
        "duplicate_session"
    );

    let list = router
        .clone()
        .oneshot(request("GET", "/sessions", Body::empty()))
        .await
        .unwrap();
    assert_eq!(json_body(list).await.as_array().unwrap().len(), 1);

    let get = router
        .clone()
        .oneshot(request("GET", "/session/contract", Body::empty()))
        .await
        .unwrap();
    assert_eq!(json_body(get).await["metadata"]["source"], "test");

    let invalid_state = router
        .clone()
        .oneshot(request(
            "POST",
            "/session/contract/consent",
            json!({"decision":"accept"}).to_string(),
        ))
        .await
        .unwrap();
    assert_eq!(invalid_state.status(), StatusCode::CONFLICT);

    let missing = router
        .clone()
        .oneshot(request("GET", "/session/missing", Body::empty()))
        .await
        .unwrap();
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);

    let deleted = router
        .oneshot(request("DELETE", "/session/contract", Body::empty()))
        .await
        .unwrap();
    assert_eq!(deleted.status(), StatusCode::OK);
    assert_eq!(json_body(deleted).await["state"], "cancelled");
}

#[tokio::test]
async fn every_json_operation_rejects_malformed_json() {
    let router = app(AppState::new_with_token("ws://127.0.0.1:9", TEST_TOKEN));
    for uri in [
        "/sessions",
        "/session/generate/generate",
        "/session/connect/connect",
        "/session/send/send",
        "/session/receive/receive",
        "/session/forward/forward",
        "/session/forward-connect/forward-connect",
        "/session/pipe-recv/pipe-recv",
        "/session/consent/consent",
    ] {
        let response = router
            .clone()
            .oneshot(request("POST", uri, "{"))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{uri}");
        assert_eq!(
            json_body(response).await["error"]["code"],
            "invalid_request",
            "{uri}"
        );
    }
}

#[tokio::test]
async fn invalid_names_inputs_and_cross_site_mutations_are_rejected() {
    let state = AppState::new_with_token("ws://127.0.0.1:9", TEST_TOKEN);
    let token = state.api_token().to_string();
    let router = app(state);

    let unauthenticated = Request::get("/health").body(Body::empty()).unwrap();
    let response = router.clone().oneshot(unauthenticated).await.unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(json_body(response).await["error"]["code"], "unauthorized");

    let spoofed_origin = Request::get("/health")
        .header(header::ORIGIN, "http://localhost:9999")
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        router
            .clone()
            .oneshot(spoofed_origin)
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );

    let preflight = Request::builder()
        .method("OPTIONS")
        .uri("/sessions")
        .header(header::ORIGIN, "http://localhost:7777")
        .header(header::ACCESS_CONTROL_REQUEST_METHOD, "POST")
        .header(
            header::ACCESS_CONTROL_REQUEST_HEADERS,
            "authorization,content-type",
        )
        .body(Body::empty())
        .unwrap();
    let response = router.clone().oneshot(preflight).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers()[header::ACCESS_CONTROL_ALLOW_ORIGIN],
        "http://localhost:7777"
    );

    let native = Request::get("/health")
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        router.clone().oneshot(native).await.unwrap().status(),
        StatusCode::OK
    );
    let invalid_name = router
        .clone()
        .oneshot(request("POST", "/session/-bad/generate", "{}"))
        .await
        .unwrap();
    assert_eq!(invalid_name.status(), StatusCode::BAD_REQUEST);

    let invalid_code = router
        .clone()
        .oneshot(request(
            "POST",
            "/session/bad-code/connect",
            r#"{"code":"12ab"}"#,
        ))
        .await
        .unwrap();
    assert_eq!(invalid_code.status(), StatusCode::BAD_REQUEST);

    for (uri, body) in [
        ("/session/x/receive", r#"{"code":"4829","destination":"d"}"#),
        (
            "/session/x/pipe-recv",
            r#"{"code":"4829","decision":"accept"}"#,
        ),
        (
            "/session/x/send",
            r#"{"path":"Cargo.toml","permanent":true}"#,
        ),
        ("/session/x/pipe-send?permanent=true", ""),
        ("/session/x/pipe-send?uses=2", ""),
    ] {
        let response = router
            .clone()
            .oneshot(request("POST", uri, body))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{uri} {body}");
    }

    let cross_site = Request::post("/session/cross-site/pipe-send")
        .header(header::ORIGIN, "https://evil.example")
        .header(header::AUTHORIZATION, format!("Bearer {TEST_TOKEN}"))
        .header(header::CONTENT_TYPE, "application/octet-stream")
        .body(Body::from("payload"))
        .unwrap();
    let response = router.oneshot(cross_site).await.unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    assert_eq!(
        json_body(response).await["error"]["code"],
        "forbidden_origin"
    );
}

#[tokio::test]
async fn websocket_delivers_events_and_rejects_hostile_origins() {
    let state = AppState::new_with_token("ws://127.0.0.1:9", TEST_TOKEN);
    let listener = tokio::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let address = listener.local_addr().unwrap();
    let (shutdown_tx, shutdown_rx) = tokio::sync::oneshot::channel();
    let server_state = state.clone();
    let server = tokio::spawn(async move {
        punch_sidecar::serve(listener, server_state, async move {
            let _ = shutdown_rx.await;
        })
        .await
        .unwrap();
    });

    let ws_url = format!("ws://{address}/ws");
    let mut hostile = ws_url.clone().into_client_request().unwrap();
    hostile
        .headers_mut()
        .insert(header::ORIGIN, "https://evil.example".parse().unwrap());
    hostile.headers_mut().insert(
        header::SEC_WEBSOCKET_PROTOCOL,
        format!("punch-token.{TEST_TOKEN}").parse().unwrap(),
    );
    let error = tokio_tungstenite::connect_async(hostile).await.unwrap_err();
    match error {
        tokio_tungstenite::tungstenite::Error::Http(response) => {
            assert_eq!(response.status(), StatusCode::FORBIDDEN)
        }
        other => panic!("unexpected WebSocket error: {other}"),
    }

    let mut allowed = ws_url.into_client_request().unwrap();
    allowed
        .headers_mut()
        .insert(header::ORIGIN, "http://localhost:7777".parse().unwrap());
    allowed.headers_mut().insert(
        header::SEC_WEBSOCKET_PROTOCOL,
        format!("punch-token.{TEST_TOKEN}").parse().unwrap(),
    );
    let (mut socket, _) = tokio_tungstenite::connect_async(allowed).await.unwrap();
    let connected: Value =
        serde_json::from_str(socket.next().await.unwrap().unwrap().to_text().unwrap()).unwrap();
    assert_eq!(connected["event"], "connected");

    state
        .create_session(CreateSessionRequest {
            name: "event-test".into(),
            code: None,
            token_type: TokenKind::TNo,
            operation: OperationType::Connect,
            metadata: Default::default(),
        })
        .await
        .unwrap();
    let event: Value =
        serde_json::from_str(socket.next().await.unwrap().unwrap().to_text().unwrap()).unwrap();
    assert_eq!(event["event"], "session_created");
    assert_eq!(event["name"], "event-test");

    shutdown_tx.send(()).unwrap();
    server.await.unwrap();
}
