use crate::session::SessionSnapshot;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use tokio::sync::broadcast;

const EVENT_CHANNEL_CAPACITY: usize = 256;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EventKind {
    Connected,
    SessionCreated,
    SessionStateChanged,
    SessionClosed,
    SessionFailed,
    SessionCancelled,
    SessionConnected,
    TransferProgress,
    ForwardStream,
    ConsentRequired,
    ConsentResolved,
    ResyncRequired,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Event {
    /// Monotonic process-local sequence assigned by [`EventHub::publish`].
    pub sequence: u64,
    pub event: EventKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub timestamp: DateTime<Utc>,
    #[serde(default)]
    pub data: Value,
}

impl Event {
    pub fn new(event: EventKind, name: Option<String>, data: Value) -> Self {
        Self {
            sequence: 0,
            event,
            name,
            timestamp: Utc::now(),
            data,
        }
    }

    pub fn session(event: EventKind, snapshot: &SessionSnapshot) -> Self {
        let mut data = json!({
            "state": snapshot.state,
            "operation": snapshot.operation,
            "token_type": snapshot.token_type,
        });
        if let Some(error) = snapshot.last_error.as_deref() {
            data["error"] = Value::String(sanitize_error(error));
        }
        Self::new(event, Some(snapshot.name.clone()), data)
    }

    pub fn connected(sessions: Vec<SessionSnapshot>) -> Self {
        let sessions: Vec<_> = sessions
            .into_iter()
            .map(|snapshot| {
                json!({
                    "name": snapshot.name,
                    "state": snapshot.state,
                    "operation": snapshot.operation,
                    "token_type": snapshot.token_type,
                })
            })
            .collect();
        Self::new(EventKind::Connected, None, json!({ "sessions": sessions }))
    }
}

pub(crate) fn sanitize_error(error: &str) -> String {
    if error.to_ascii_lowercase().contains("already in use") {
        "local address already in use".to_string()
    } else {
        "operation failed".to_string()
    }
}

#[derive(Clone, Debug)]
pub struct EventHub {
    inner: Arc<Mutex<EventHubInner>>,
}

#[derive(Debug)]
struct EventHubInner {
    sender: broadcast::Sender<Event>,
    next_sequence: u64,
}

impl Default for EventHub {
    fn default() -> Self {
        let (sender, _) = broadcast::channel(EVENT_CHANNEL_CAPACITY);
        Self {
            inner: Arc::new(Mutex::new(EventHubInner {
                sender,
                next_sequence: 1,
            })),
        }
    }
}

impl EventHub {
    pub fn subscribe(&self) -> broadcast::Receiver<Event> {
        self.inner
            .lock()
            .expect("event hub mutex poisoned")
            .sender
            .subscribe()
    }

    /// Publish without waiting for clients. No subscribers is a normal condition.
    pub fn publish(&self, mut event: Event) {
        let mut inner = self.inner.lock().expect("event hub mutex poisoned");
        event.sequence = inner.next_sequence;
        inner.next_sequence = inner.next_sequence.saturating_add(1);
        let _ = inner.sender.send(event);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backend_errors_cannot_leak_unix_paths_or_terminal_contents() {
        for sensitive in [
            "failed reading /home/user/private.txt",
            "secret command text",
            "code 4829",
            "C:\\private\\data",
        ] {
            assert_eq!(sanitize_error(sensitive), "operation failed");
        }
        assert_eq!(
            sanitize_error("port already in use"),
            "local address already in use"
        );
    }

    #[test]
    fn websocket_event_serialization_is_stable() {
        let event = Event::new(
            EventKind::SessionCreated,
            Some("homeserver".to_string()),
            json!({}),
        );
        let value = serde_json::to_value(event).unwrap();
        assert_eq!(value["event"], "session_created");
        assert_eq!(value["name"], "homeserver");
        assert!(value["timestamp"].as_str().unwrap().ends_with('Z'));
        assert_eq!(value["data"], json!({}));
    }

    #[tokio::test]
    async fn lagging_receiver_is_reported_without_retaining_unbounded_events() {
        let hub = EventHub::default();
        let mut receiver = hub.subscribe();
        for index in 0..(EVENT_CHANNEL_CAPACITY + 10) {
            hub.publish(Event::new(
                EventKind::ForwardStream,
                Some("lag-test".into()),
                json!({"index": index}),
            ));
        }
        assert!(matches!(
            receiver.recv().await,
            Err(broadcast::error::RecvError::Lagged(10))
        ));
    }
}
