use crate::logger::redact_sensitive_fields;
use axum::{
    body::Body,
    extract::ws::{Message as WsMessage, WebSocket, WebSocketUpgrade},
    http::{header, HeaderMap, Request, StatusCode, Uri},
    middleware::{self, Next},
    response::{Html, IntoResponse, Response},
    routing::get,
    Json, Router,
};
use rust_embed::RustEmbed;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::broadcast;

// This macro embeds the frontend files directly into your .exe at compile time!
#[derive(RustEmbed)]
#[folder = "../../dashboard/dist/"]
struct Assets;

#[derive(Clone)]
pub struct DashboardState {
    pub tx: broadcast::Sender<String>,
    clients: Arc<std::sync::atomic::AtomicUsize>,
}

impl Default for DashboardState {
    fn default() -> Self {
        Self::new()
    }
}

impl DashboardState {
    pub fn new() -> Self {
        let (tx, _) = broadcast::channel(256);
        DashboardState {
            tx,
            clients: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
        }
    }

    pub fn emit(&self, event_type: &str, data: serde_json::Value) {
        let msg = serde_json::json!({
            "type": event_type,
            "timestamp": chrono::Utc::now().to_rfc3339(),
            "data": redact_sensitive_fields(data),
        });
        let _ = self.tx.send(msg.to_string());
    }
}

static DASHBOARD: std::sync::OnceLock<DashboardState> = std::sync::OnceLock::new();

pub fn get_dashboard() -> &'static DashboardState {
    DASHBOARD.get_or_init(DashboardState::new)
}

pub fn emit(event_type: &str, data: serde_json::Value) {
    get_dashboard().emit(event_type, data);
}

pub async fn serve() -> anyhow::Result<()> {
    let state = Arc::new(get_dashboard().clone());

    let app = Router::new()
        .route("/api/sessions", get(api_sessions))
        .route("/api/tokens", get(api_tokens))
        .route("/api/transfers", get(api_transfers))
        .route("/api/forwards", get(api_forwards))
        .route("/api/shells", get(api_shells))
        .route("/api/active", get(api_active))
        .route(
            "/ws",
            get({
                let state = Arc::clone(&state);
                move |ws, headers| ws_handler(ws, headers, Arc::clone(&state))
            }),
        )
        // The fallback handles serving the index.html, JS, and CSS files
        .fallback(serve_asset)
        .layer(middleware::from_fn(enforce_dashboard_host));

    let addr = SocketAddr::from(([127, 0, 0, 1], 7777));
    tracing::debug!("Dashboard running at http://localhost:7777");

    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, app).await?;
    Ok(())
}

async fn enforce_dashboard_host(request: Request<Body>, next: Next) -> Response {
    if !dashboard_request_allowed(request.headers()) {
        return StatusCode::FORBIDDEN.into_response();
    }
    next.run(request).await
}

fn dashboard_request_allowed(headers: &HeaderMap) -> bool {
    let allowed_host = headers
        .get(header::HOST)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|host| matches!(host, "localhost:7777" | "127.0.0.1:7777" | "[::1]:7777"));
    let allowed_origin = !headers.contains_key(header::ORIGIN) || dashboard_origin_allowed(headers);
    allowed_host && allowed_origin
}

// Automatically serve embedded files (HTML, JS, CSS)
async fn serve_asset(uri: Uri) -> impl IntoResponse {
    let path = uri.path().trim_start_matches('/');
    let path = if path.is_empty() { "index.html" } else { path };

    match Assets::get(path) {
        // If the file exists (like an .html, .js, or .css file), serve it with the right mime type
        Some(content) => {
            let mime = mime_guess::from_path(path).first_or_octet_stream();
            (
                StatusCode::OK,
                [(header::CONTENT_TYPE, mime.as_ref())],
                content.data.into_owned(),
            )
                .into_response()
        }
        // If the file isn't found (useful for SPA client-side routing), fallback to index.html
        None => {
            match Assets::get("index.html") {
                Some(content) => (
                    StatusCode::OK,
                    [(header::CONTENT_TYPE, "text/html")],
                    content.data.into_owned(),
                )
                    .into_response(),
                None => {
                    // Fallback just in case something went terribly wrong
                    Html(r#"<!DOCTYPE html>
<html style="background:#080808;color:#f0ece4;font-family:'Courier New',monospace;display:flex;align-items:center;justify-content:center;height:100vh;margin:0">
<body style="text-align:center">
  <div>
    <div style="font-family:serif;font-size:48px;font-weight:900;letter-spacing:0.3em;margin-bottom:24px">PUNCH</div>
    <div style="font-size:12px;letter-spacing:0.2em;opacity:0.5;margin-bottom:32px;text-transform:uppercase">Dashboard completely missing</div>
  </div>
</body></html>"#.to_string()).into_response()
                }
            }
        }
    }
}

async fn api_sessions() -> Json<serde_json::Value> {
    let Json(mut sessions) = read_log("sessions.json").await;
    if let Some(entries) = sessions.as_array_mut() {
        for entry in entries {
            if let Some(entry) = entry.as_object_mut() {
                if entry.contains_key("token_code") {
                    entry.insert(
                        "token_code".into(),
                        serde_json::Value::String("••••".into()),
                    );
                }
            }
        }
    }
    Json(sessions)
}
async fn api_tokens() -> Json<serde_json::Value> {
    let tokens: Vec<_> = crate::token_store::list_tokens()
        .await
        .into_iter()
        .map(|token| {
            serde_json::json!({
                "code": "••••",
                "token_type": token.token_type,
                "created_at": token.created_at,
                "last_used": token.last_used,
            })
        })
        .collect();
    Json(serde_json::json!(tokens))
}
async fn api_transfers() -> Json<serde_json::Value> {
    read_log("transfers.json").await
}
async fn api_forwards() -> Json<serde_json::Value> {
    read_log("forward.json").await
}
async fn api_shells() -> Json<serde_json::Value> {
    read_log("shell_sessions.json").await
}
async fn api_active() -> Json<serde_json::Value> {
    read_log("active.json").await
}

async fn ws_handler(
    ws: WebSocketUpgrade,
    headers: HeaderMap,
    state: Arc<DashboardState>,
) -> Response {
    if !dashboard_origin_allowed(&headers) {
        return StatusCode::FORBIDDEN.into_response();
    }
    use std::sync::atomic::Ordering;
    if state
        .clients
        .fetch_update(Ordering::AcqRel, Ordering::Acquire, |count| {
            (count < 32).then_some(count + 1)
        })
        .is_err()
    {
        return StatusCode::TOO_MANY_REQUESTS.into_response();
    }
    let failed = state.clients.clone();
    ws.max_message_size(64 * 1024)
        .max_frame_size(64 * 1024)
        .on_failed_upgrade(move |_| {
            failed.fetch_sub(1, Ordering::AcqRel);
        })
        .on_upgrade(move |socket| handle_ws(socket, state))
}

fn dashboard_origin_allowed(headers: &HeaderMap) -> bool {
    let Some(origin) = headers
        .get(header::ORIGIN)
        .and_then(|value| value.to_str().ok())
    else {
        return false;
    };
    matches!(
        origin,
        "http://localhost:7777" | "http://127.0.0.1:7777" | "http://[::1]:7777"
    )
}

async fn handle_ws(mut socket: WebSocket, state: Arc<DashboardState>) {
    struct ClientGuard(Arc<std::sync::atomic::AtomicUsize>);
    impl Drop for ClientGuard {
        fn drop(&mut self) {
            self.0.fetch_sub(1, std::sync::atomic::Ordering::AcqRel);
        }
    }
    let _guard = ClientGuard(state.clients.clone());
    let mut rx = state.tx.subscribe();

    let welcome = serde_json::json!({
        "type": "connected",
        "timestamp": chrono::Utc::now().to_rfc3339(),
        "data": { "message": "Punch dashboard connected" }
    });
    if dashboard_send(&mut socket, WsMessage::Text(welcome.to_string()))
        .await
        .is_err()
    {
        return;
    }

    loop {
        tokio::select! {
            Ok(msg) = rx.recv() => {
                if dashboard_send(&mut socket, WsMessage::Text(msg)).await.is_err() { break; }
            }
            msg = socket.recv() => {
                match msg {
                    Some(Ok(WsMessage::Close(_))) | None | Some(Err(_)) => break,
                    Some(Ok(WsMessage::Ping(p))) => {
                        if dashboard_send(&mut socket, WsMessage::Pong(p)).await.is_err() { break; }
                    }
                    _ => {}
                }
            }
        }
    }
}

async fn dashboard_send(socket: &mut WebSocket, message: WsMessage) -> Result<(), ()> {
    tokio::time::timeout(std::time::Duration::from_secs(5), socket.send(message))
        .await
        .map_err(|_| ())?
        .map_err(|_| ())
}

fn log_dir() -> anyhow::Result<PathBuf> {
    crate::internal::private_fs::state_directory(true)
}

async fn read_log(filename: &str) -> Json<serde_json::Value> {
    let Ok(directory) = log_dir() else {
        return Json(serde_json::json!([]));
    };
    let path = directory.join(filename);
    if !path.exists() {
        return Json(serde_json::json!([]));
    }
    match super::private_fs::read(&path, 16 * 1024 * 1024).await {
        Ok(c) => Json(redact_sensitive_fields(
            serde_json::from_slice(&c).unwrap_or(serde_json::json!([])),
        )),
        Err(_) => Json(serde_json::json!([])),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dashboard_rejects_dns_rebinding_and_hostile_http_origins() {
        let mut headers = HeaderMap::new();
        headers.insert(header::HOST, "attacker.example:7777".parse().unwrap());
        assert!(!dashboard_request_allowed(&headers));
        headers.insert(header::HOST, "127.0.0.1:7777".parse().unwrap());
        assert!(dashboard_request_allowed(&headers));
        headers.insert(header::ORIGIN, "https://attacker.example".parse().unwrap());
        assert!(!dashboard_request_allowed(&headers));
    }

    #[test]
    fn websocket_origin_is_restricted_to_the_dashboard() {
        for origin in ["http://localhost:7777", "http://127.0.0.1:7777"] {
            let mut headers = HeaderMap::new();
            headers.insert(header::ORIGIN, origin.parse().unwrap());
            assert!(dashboard_origin_allowed(&headers));
        }
        for origin in ["https://evil.example", "http://localhost:9999", "null"] {
            let mut headers = HeaderMap::new();
            headers.insert(header::ORIGIN, origin.parse().unwrap());
            assert!(!dashboard_origin_allowed(&headers));
        }
        assert!(!dashboard_origin_allowed(&HeaderMap::new()));
    }
    #[test]
    fn dashboard_redacts_legacy_logs_and_live_event_contents() {
        let data = serde_json::json!({"commands":[{"command":"secret command","disposition":"allowed"}],"token_code":"4829"});
        let redacted = redact_sensitive_fields(data.clone());
        assert_eq!(redacted["commands"][0]["command"], "<redacted>");
        assert_eq!(redacted["commands"][0]["disposition"], "allowed");
        let state = DashboardState::new();
        let mut receiver = state.tx.subscribe();
        state.emit("shell_command", data);
        let event = receiver.try_recv().unwrap();
        assert!(!event.contains("secret command"));
        assert!(!event.contains("4829"));
    }
}
