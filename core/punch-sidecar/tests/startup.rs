use punch_sidecar::{BoundSidecar, SidecarConfig};
use std::{io::ErrorKind, time::Duration};

#[tokio::test]
async fn occupied_port_returns_a_clear_error() {
    let occupied = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = occupied.local_addr().unwrap().port();
    let error = BoundSidecar::bind(SidecarConfig {
        port,
        server: "ws://example.invalid".to_string(),
    })
    .await
    .err()
    .expect("binding an occupied port should fail");

    assert!(error
        .to_string()
        .contains(&format!("port {port} is already in use")));
    assert_eq!(
        std::error::Error::source(&error)
            .unwrap()
            .downcast_ref::<std::io::Error>()
            .unwrap()
            .kind(),
        ErrorKind::AddrInUse
    );
}

#[tokio::test]
async fn configured_sidecar_serves_and_shuts_down_gracefully() {
    let sidecar = BoundSidecar::bind(SidecarConfig {
        port: 0,
        server: "ws://example.invalid".to_string(),
    })
    .await
    .unwrap();
    let address = sidecar.local_address();
    let api_token = sidecar.api_token().to_string();
    let (shutdown, shutdown_requested) = tokio::sync::oneshot::channel();
    let server = tokio::spawn(async move {
        sidecar
            .serve(async move {
                let _ = shutdown_requested.await;
            })
            .await
    });

    let response = reqwest_health(address, &api_token).await;
    assert!(response.contains("200 OK"));
    assert!(response.contains(r#""service":"punch-sidecar""#));

    shutdown.send(()).unwrap();
    tokio::time::timeout(Duration::from_secs(3), server)
        .await
        .expect("sidecar did not shut down in time")
        .unwrap()
        .unwrap();
    let rebound = tokio::net::TcpListener::bind(address).await.unwrap();
    drop(rebound);
}

async fn reqwest_health(address: std::net::SocketAddr, api_token: &str) -> String {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let mut stream = tokio::net::TcpStream::connect(address).await.unwrap();
    stream
        .write_all(
            format!(
                "GET /health HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer {api_token}\r\nConnection: close\r\n\r\n"
            )
            .as_bytes(),
        )
        .await
        .unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).await.unwrap();
    response
}
