//! Files and pipes from code to delivery, over a real local connection.
//!
//! Like `rendezvous.rs`, this also runs against the real server when
//! PUNCH_TEST_SERVER is set.

mod common;
use common::{honest, log, setup};
use punch_core::pipe;
use punch_core::rendezvous::RendezvousError;
use punch_core::transfer::{FileReceiver, FileSender};
use punch_core::{ConnectionKind, OperationContext, PunchClient, SessionEvent};
use std::path::PathBuf;
use std::time::Duration;
use tokio::sync::broadcast::error::RecvError;

async fn within<T>(future: impl std::future::Future<Output = T>) -> T {
    tokio::time::timeout(Duration::from_secs(45), future)
        .await
        .expect("timed out")
}

struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("punch-paired-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn sub(&self, name: &str) -> PathBuf {
        let path = self.0.join(name);
        std::fs::create_dir_all(&path).unwrap();
        path
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The slot frees up a moment after the previous guest leaves.
async fn open(url: &str, code: &str) -> FileReceiver {
    loop {
        match FileReceiver::open(url, code, OperationContext::default()).await {
            Ok(receiver) => return receiver,
            Err(error) => {
                assert!(
                    matches!(
                        error.downcast_ref(),
                        Some(RendezvousError::Busy | RendezvousError::PeerLeft)
                    ),
                    "{error:#}"
                );
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn one_code_serves_several_receivers_and_survives_an_interruption() {
    setup();
    let (url, _) = honest().await;
    let folder = Folder::new();
    let content: Vec<u8> = (0..3_000_000u32).map(|i| (i % 251) as u8).collect();
    let source = folder.0.join("movie.bin");
    std::fs::write(&source, &content).unwrap();
    within(async {
        let sender = FileSender::open(&url, &source, OperationContext::default())
            .await
            .unwrap();
        let code = sender.code().reveal().to_string();
        let sending = tokio::spawn(sender.send(2));

        // The first receiver stops partway and then runs the command again.
        let first = folder.sub("first");
        let context = OperationContext::default();
        let mut events = context.subscribe();
        let cancellation = context.cancellation_token();
        let partway = async {
            loop {
                match events.recv().await {
                    Ok(SessionEvent::TransferProgress(p)) if p.transferred > 1_000_000 => break,
                    Err(RecvError::Closed) => panic!("no progress was reported"),
                    // Whatever was missed is older than what follows.
                    Ok(_) | Err(RecvError::Lagged(_)) => {}
                }
            }
        };
        let receiver = FileReceiver::open(&url, &code, context).await.unwrap();
        assert_eq!(receiver.files()[0].filename, "movie.bin");
        let mut accepting = Box::pin(receiver.accept(&first));
        // `accept` checks and saves the file itself, so it cannot finish before
        // the progress that came first has been seen here, however fast it is.
        tokio::select! {
            biased;
            _ = partway => cancellation.cancel(),
            result = &mut accepting => panic!("it was not stopped: {result:?}"),
        }
        assert!(accepting.await.is_err());
        let mut left = std::fs::read_dir(&first).unwrap().flatten();
        assert!(left.any(|it| it.file_name().to_string_lossy().ends_with(".punch_partial")));

        for destination in [first, folder.sub("second")] {
            let paths = open(&url, &code).await.accept(&destination).await.unwrap();
            assert!(std::fs::read(&paths[0]).unwrap() == content);
        }
        sending.await.unwrap().unwrap();
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_declined_file_is_reported_to_the_sender() {
    setup();
    let (url, _) = honest().await;
    let folder = Folder::new();
    let source = folder.0.join("note.txt");
    std::fs::write(&source, "hello").unwrap();
    within(async {
        let sender = FileSender::open(&url, &source, OperationContext::default())
            .await
            .unwrap();
        let code = sender.code().reveal().to_string();
        let sending = tokio::spawn(sender.send(1));
        open(&url, &code).await.decline().await.unwrap();
        let error = sending.await.unwrap().unwrap_err();
        assert!(error.to_string().contains("declined"), "{error:#}");
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pipe_arrives_after_the_code_was_tried_with_the_wrong_command() {
    setup();
    let (url, _) = honest().await;
    let content: Vec<u8> = (0..3_000_000u32).map(|i| (i % 253) as u8).collect();
    let input = std::io::Cursor::new(content.clone());
    let (client, _handle) = PunchClient::new(url.clone()).operation();
    let mut events = client.subscribe();
    within(async {
        let sending = tokio::spawn(async move { client.pipe_send(input).await });
        let code = loop {
            if let SessionEvent::TokenGenerated { code, .. } = events.recv().await.unwrap() {
                break code;
            }
        };

        let error = FileReceiver::open(&url, &code, OperationContext::default())
            .await
            .err()
            .expect("a pipe is not a file");
        assert!(
            error.to_string().contains("punch pipe receive"),
            "{error:#}"
        );

        let mut output = Vec::new();
        loop {
            match pipe::receive(&url, &code, &mut output, OperationContext::default()).await {
                Ok(copied) => break assert_eq!(copied, content.len() as u64),
                Err(error) => {
                    assert!(error.is::<RendezvousError>(), "{error:#}");
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
            }
        }
        assert!(output == content);
        assert_eq!(
            sending.await.unwrap().unwrap(),
            (code, content.len() as u64)
        );

        // Both sides say how they were connected, and both write it down.
        let mut announced = false;
        while let Ok(event) = events.try_recv() {
            let connection = ConnectionKind::Direct;
            announced |= event == SessionEvent::ConnectionEstablished { connection };
        }
        assert!(announced);
        let records = log("connections.json");
        let pipes = records.iter().filter(|record| record["purpose"] == "pipe");
        let pipes: Vec<_> = pipes.collect();
        assert_eq!(pipes.len(), 2);
        assert_ne!(pipes[0]["hosting"], pipes[1]["hosting"]);
        for record in pipes {
            assert_eq!(record["last"], "direct");
            assert_ne!(record["reach"], "internet");
            assert_eq!(record["relay_reason"], serde_json::Value::Null);
        }
    })
    .await;
}
