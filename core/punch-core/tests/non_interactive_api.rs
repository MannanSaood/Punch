use punch_core::{
    pipe, CancellationToken, ConnectionKind, ConnectionResult, ConsentDecision, ConsentOutcome,
    OperationContext, SessionEvent, TransferProgress, TransferResult,
};
use std::path::PathBuf;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

#[tokio::test]
async fn events_are_delivered_to_subscribers() {
    let context = OperationContext::default();
    let mut events = context.subscribe();
    let event = SessionEvent::TransferProgress(TransferProgress {
        transferred: 5,
        total: 10,
        chunk: Some(0),
    });

    context.emit(event.clone());

    assert_eq!(events.recv().await.unwrap(), event);
}

#[tokio::test]
async fn consent_acceptance_and_rejection_are_explicit() {
    let context = OperationContext::default();
    let mut events = context.subscribe();
    assert!(ConsentDecision::Accept.is_accepted());
    assert!(!ConsentDecision::Reject.is_accepted());
    assert!(context.resolve_consent(ConsentDecision::Accept));
    assert_eq!(
        events.recv().await.unwrap(),
        SessionEvent::ConsentResolved {
            decision: ConsentDecision::Accept
        }
    );
    assert!(!context.resolve_consent(ConsentDecision::Reject));
    assert_eq!(
        events.recv().await.unwrap(),
        SessionEvent::ConsentResolved {
            decision: ConsentDecision::Reject
        }
    );
    assert_eq!(
        ConsentOutcome::<TransferResult>::Rejected,
        ConsentOutcome::Rejected
    );
}

#[tokio::test]
async fn asynchronous_consent_requests_receive_caller_decisions() {
    let context = OperationContext::default();
    let mut requests = context.subscribe_consent();
    let operation = {
        let context = context.clone();
        tokio::spawn(async move {
            context
                .request_consent("shell_command", "Allow command?")
                .await
        })
    };

    let request = requests.recv().await.unwrap();
    assert_eq!(request.operation, "shell_command");
    assert!(context.provide_consent(&request.request_id, ConsentDecision::Reject));
    assert_eq!(operation.await.unwrap().unwrap(), ConsentDecision::Reject);
}

#[tokio::test]
async fn cancellation_interrupts_an_in_memory_pipe() {
    let context = OperationContext::default();
    let cancellation = context.cancellation_token();
    let (_input_writer, input_reader) = tokio::io::duplex(64);
    let (output_writer, _output_reader) = tokio::io::duplex(64);

    let copy = tokio::spawn(pipe::copy_async(input_reader, output_writer, context));
    cancellation.cancel();

    let error = tokio::time::timeout(std::time::Duration::from_secs(1), copy)
        .await
        .unwrap()
        .unwrap()
        .unwrap_err();
    assert!(error.to_string().contains("cancelled"));
}

#[tokio::test]
async fn cancellation_interrupts_setup_awaits() {
    let context = OperationContext::default();
    let cancellation = context.cancellation_token();
    let pending = tokio::spawn({
        let context = context.clone();
        async move {
            context
                .cancellable(async {
                    std::future::pending::<()>().await;
                    #[allow(unreachable_code)]
                    Ok(())
                })
                .await
        }
    });
    cancellation.cancel();
    let error = pending.await.unwrap().unwrap_err();
    assert!(error.to_string().contains("cancelled"));
}

#[test]
fn operation_handles_have_isolated_cancellation() {
    let client = punch_core::PunchClient::new("ws://localhost:8080");
    let (_first, first_handle) = client.operation();
    let (_second, second_handle) = client.operation();
    first_handle.cancel();
    assert!(first_handle.cancellation_token().is_cancelled());
    assert!(!second_handle.cancellation_token().is_cancelled());
}

#[tokio::test]
async fn pipe_operations_support_in_memory_async_streams() {
    let (mut input_writer, input_reader) = tokio::io::duplex(64);
    input_writer.write_all(b"punch pipe").await.unwrap();
    input_writer.shutdown().await.unwrap();

    let (output_writer, mut output_reader) = tokio::io::duplex(64);
    let copy = tokio::spawn(pipe::copy_async(
        input_reader,
        output_writer,
        OperationContext::default(),
    ));

    let mut output = Vec::new();
    output_reader.read_to_end(&mut output).await.unwrap();
    assert_eq!(copy.await.unwrap().unwrap(), 10);
    assert_eq!(output, b"punch pipe");
}

#[test]
fn structured_results_serialize() {
    let connection = ConnectionResult {
        connection: ConnectionKind::Direct,
        bytes_sent: 12,
        bytes_received: 34,
    };
    assert_eq!(
        serde_json::to_value(connection).unwrap(),
        serde_json::json!({
            "connection": "direct",
            "bytes_sent": 12,
            "bytes_received": 34
        })
    );

    let transfer = ConsentOutcome::Accepted(TransferResult {
        path: PathBuf::from("received.bin"),
        bytes_transferred: 99,
        resumed: true,
        checksum_verified: true,
    });
    let value = serde_json::to_value(transfer).unwrap();
    assert_eq!(value["outcome"], "accepted");
    assert_eq!(value["result"]["bytes_transferred"], 99);
    assert_eq!(value["result"]["resumed"], true);
}

#[test]
fn cancellation_token_is_cloneable_and_observable() {
    let token = CancellationToken::new();
    let clone = token.clone();
    clone.cancel();
    assert!(token.is_cancelled());
    assert!(token.check().is_err());
}
