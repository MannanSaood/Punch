//! Chats and forwarded ports from code to goodbye, over a real local connection.
//!
//! Like `rendezvous.rs`, this also runs against the real server when
//! PUNCH_TEST_SERVER is set.

mod common;
use common::{honest, log, setup};
use punch_core::chat::{self, ChatHost};
use punch_core::forward::{ForwardGuest, ForwardHost};
use punch_core::rendezvous::RendezvousError;
use punch_core::{ForwardProtocol, OperationContext, SessionEvent};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt, BufReader, DuplexStream};
use tokio::net::{TcpListener, TcpStream, UdpSocket};

async fn within<T>(future: impl std::future::Future<Output = T>) -> T {
    tokio::time::timeout(Duration::from_secs(45), future)
        .await
        .expect("timed out")
}

/// The slot frees up a moment after the previous guest leaves.
fn try_again(error: &anyhow::Error) -> bool {
    matches!(
        error.downcast_ref(),
        Some(RendezvousError::Busy | RendezvousError::PeerLeft)
    )
}

async fn open(url: &str, code: &str) -> (ForwardGuest, OperationContext) {
    loop {
        let context = OperationContext::default();
        match ForwardGuest::open(url, code, context.clone()).await {
            Ok(guest) => return (guest, context),
            Err(error) => assert!(try_again(&error), "{error:#}"),
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

async fn read(screen: &mut DuplexStream, expected: &str) {
    let mut seen = vec![0; expected.len()];
    screen.read_exact(&mut seen).await.unwrap();
    assert_eq!(String::from_utf8_lossy(&seen), expected);
}

#[tokio::test(flavor = "multi_thread")]
async fn one_code_serves_two_chats_and_messages_stay_with_their_guest() {
    setup();
    let (url, seen) = honest().await;
    within(async {
        let host = ChatHost::open(&url, OperationContext::default())
            .await
            .unwrap();
        let code = host.code().reveal().to_string();
        let (mut keyboard, input) = tokio::io::duplex(4096);
        let (output, mut screen) = tokio::io::duplex(4096);
        let hosting = tokio::spawn(host.run(2, true, BufReader::new(input), output));

        for (name, late) in [("ann", "for ann only\n"), ("bob", "")] {
            let (mut guest_keyboard, guest_input) = tokio::io::duplex(4096);
            let (guest_output, mut guest_screen) = tokio::io::duplex(4096);
            let (url, code) = (url.clone(), code.clone());
            let guest = tokio::spawn(async move {
                let mut input = BufReader::new(guest_input);
                let mut output = guest_output;
                loop {
                    let context = OperationContext::default();
                    let result =
                        chat::join(&url, &code, false, &mut input, &mut output, context).await;
                    match result {
                        Err(error) if try_again(&error) => {
                            tokio::time::sleep(Duration::from_millis(100)).await
                        }
                        result => return result,
                    }
                }
            });
            let hello = format!("I am {name}\n");
            guest_keyboard.write_all(hello.as_bytes()).await.unwrap();
            read(&mut screen, &format!("< {hello}")).await;
            let reply = format!("hello {name}\n");
            keyboard.write_all(reply.as_bytes()).await.unwrap();
            // Bob would fail here if he were shown what was meant for Ann.
            read(&mut guest_screen, &format!("< {reply}")).await;
            guest_keyboard.shutdown().await.unwrap();
            let result = guest.await.unwrap().unwrap();
            assert_eq!(result.bytes_received, reply.len() as u64 - 1);
            tokio::time::sleep(Duration::from_millis(200)).await;
            keyboard.write_all(late.as_bytes()).await.unwrap_or(());
        }
        let total = hosting.await.unwrap().unwrap();
        assert_eq!(total.bytes_sent, 18);
        assert_eq!(total.bytes_received, 16);
        if let Some(seen) = seen {
            assert!(!seen.lock().unwrap().join("").contains(&code[5..]));
        }
        let entries = log("sessions.json");
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0]["bytes_received"], 8);
        assert!(!format!("{entries:?}").contains(&code[5..]));
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_forwarded_port_works_twice_and_is_recorded() {
    setup();
    let (url, _) = honest().await;
    // Not every port that is free for TCP can be used for UDP.
    let (service, udp_service, port) = loop {
        let service = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = service.local_addr().unwrap().port();
        if let Ok(udp) = UdpSocket::bind(("127.0.0.1", port)).await {
            break (service, udp, port);
        }
    };
    tokio::spawn(async move {
        loop {
            let (mut tcp, _) = service.accept().await.unwrap();
            let mut request = Vec::new();
            tcp.read_to_end(&mut request).await.unwrap();
            tcp.write_all(&request).await.unwrap();
        }
    });
    tokio::spawn(async move {
        let mut buffer = [0; 1500];
        loop {
            let (count, from) = udp_service.recv_from(&mut buffer).await.unwrap();
            udp_service.send_to(&buffer[..count], from).await.unwrap();
        }
    });

    within(async {
        let context = OperationContext::default();
        let mut heard = context.subscribe();
        tokio::spawn(async move {
            let began = std::time::Instant::now();
            while let Ok(event) = heard.recv().await {
                eprintln!("{:>6} ms HOST {event:?}", began.elapsed().as_millis());
            }
        });
        let host = ForwardHost::open(&url, port, ForwardProtocol::Both, 2, context)
            .await
            .unwrap();
        let code = host.code().reveal().to_string();
        let hosting = tokio::spawn(host.run());

        // The wrong command says which one is right, and costs nothing.
        let error = chat::join(
            &url,
            &code,
            false,
            tokio::io::empty(),
            tokio::io::sink(),
            OperationContext::default(),
        )
        .await
        .unwrap_err();
        assert!(
            error.to_string().contains("punch forward connect"),
            "{error:#}"
        );
        // Neither does saying no, when others may still say yes.
        open(&url, &code).await.0.decline().await.unwrap();

        for _ in 0..2 {
            let (guest, context) = open(&url, &code).await;
            assert_eq!(guest.offer().port, port);
            assert!(guest.offer().reusable);
            let mut events = context.subscribe();
            let bound = guest.bind(None).await.unwrap();
            let local = bound.local_port();
            let running = tokio::spawn(bound.run());
            loop {
                if let SessionEvent::ForwardReady {
                    local_port,
                    remote_port,
                    ..
                } = events.recv().await.unwrap()
                {
                    assert_eq!((local_port, remote_port), (local, port));
                    break;
                }
            }
            let mut tcp = TcpStream::connect(("127.0.0.1", local)).await.unwrap();
            tcp.write_all(&[5; 50_000]).await.unwrap();
            tcp.shutdown().await.unwrap();
            let mut reply = Vec::new();
            tcp.read_to_end(&mut reply).await.unwrap();
            assert!(reply == [5; 50_000]);
            let udp = UdpSocket::bind("127.0.0.1:0").await.unwrap();
            let mut buffer = [0; 16];
            // One packet may get lost on the way, like any over UDP.
            let mut tries = 0;
            let count = loop {
                tries += 1;
                assert!(tries <= 20, "no answer over UDP");
                udp.send_to(b"ping", ("127.0.0.1", local)).await.unwrap();
                let answer = udp.recv_from(&mut buffer);
                if let Ok(answer) = tokio::time::timeout(Duration::from_secs(1), answer).await {
                    break answer.unwrap().0;
                }
            };
            assert_eq!(&buffer[..count], b"ping");

            context.cancellation_token().cancel();
            running.await.unwrap().unwrap();
            eprintln!("guest is over");
        }
        hosting.await.unwrap().unwrap();

        let entries = log("forward.json");
        for role in ["exposer", "connector"] {
            let sessions: Vec<_> = entries.iter().filter(|e| e["role"] == role).collect();
            assert_eq!(sessions.len(), 2, "{entries:?}");
            for session in sessions {
                assert_eq!(session["bytes_forwarded"], 100_008);
                assert_eq!(session["streams_opened"], 1);
            }
        }
        let active = std::fs::read_to_string(setup().join("logs").join("active.json")).unwrap();
        let active: serde_json::Value = serde_json::from_str(&active).unwrap();
        assert_eq!(active["forwards"], serde_json::json!([]));
    })
    .await;
}
