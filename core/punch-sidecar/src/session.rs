use crate::error::ApiError;
use chrono::{DateTime, Utc};
use punch_core::CancellationToken;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::{collections::HashMap, sync::Arc};
use tokio::sync::RwLock;

pub const MAX_SESSION_NAME_LEN: usize = 64;
pub const MAX_ACTIVE_SESSIONS: usize = 256;
const MAX_RETAINED_TERMINAL_SESSIONS: usize = 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TokenKind {
    #[serde(rename = "T-No")]
    TNo,
    #[serde(rename = "Q-No")]
    QNo,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LifecycleState {
    Created,
    Waiting,
    WaitingForConsent,
    Accepted,
    Connected,
    Active,
    Closed,
    Rejected,
    Failed,
    Cancelled,
}

impl LifecycleState {
    pub fn is_terminal(self) -> bool {
        matches!(
            self,
            Self::Closed | Self::Rejected | Self::Failed | Self::Cancelled
        )
    }

    pub fn can_transition_to(self, next: Self) -> bool {
        matches!(
            (self, next),
            (Self::Created, Self::Waiting)
                | (Self::Created, Self::WaitingForConsent)
                | (Self::Created, Self::Failed)
                | (Self::Created, Self::Cancelled)
                | (Self::WaitingForConsent, Self::Accepted)
                | (Self::WaitingForConsent, Self::Rejected)
                | (Self::WaitingForConsent, Self::Failed)
                | (Self::WaitingForConsent, Self::Cancelled)
                | (Self::Accepted, Self::Waiting)
                | (Self::Accepted, Self::Active)
                | (Self::Accepted, Self::Failed)
                | (Self::Accepted, Self::Cancelled)
                | (Self::Waiting, Self::Connected)
                | (Self::Waiting, Self::Active)
                | (Self::Waiting, Self::Closed)
                | (Self::Waiting, Self::Rejected)
                | (Self::Waiting, Self::Failed)
                | (Self::Waiting, Self::Cancelled)
                | (Self::Connected, Self::Active)
                | (Self::Connected, Self::Rejected)
                | (Self::Connected, Self::Failed)
                | (Self::Connected, Self::Cancelled)
                | (Self::Active, Self::Closed)
                | (Self::Active, Self::Failed)
                | (Self::Active, Self::Cancelled)
        )
    }
}

impl std::fmt::Display for LifecycleState {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let value = match self {
            Self::Created => "created",
            Self::Waiting => "waiting",
            Self::WaitingForConsent => "waiting_for_consent",
            Self::Accepted => "accepted",
            Self::Connected => "connected",
            Self::Active => "active",
            Self::Closed => "closed",
            Self::Rejected => "rejected",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        };
        formatter.write_str(value)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OperationType {
    Connect,
    Generate,
    SendFile,
    ReceiveFile,
    Forward,
    ForwardConnect,
    PipeSend,
    PipeReceive,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Progress {
    pub completed: u64,
    pub total: Option<u64>,
    pub unit: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionSnapshot {
    pub name: String,
    pub code: Option<String>,
    pub token_type: TokenKind,
    pub state: LifecycleState,
    pub operation: OperationType,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub last_error: Option<String>,
    pub progress: Option<Progress>,
    #[serde(default)]
    pub metadata: Map<String, Value>,
}

#[derive(Debug)]
struct Session {
    snapshot: SessionSnapshot,
    cancellation: Option<CancellationToken>,
}

impl Session {
    fn new(
        name: String,
        code: Option<String>,
        token_type: TokenKind,
        operation: OperationType,
        metadata: Map<String, Value>,
    ) -> Self {
        let now = Utc::now();
        Self {
            snapshot: SessionSnapshot {
                name,
                code,
                token_type,
                state: LifecycleState::Created,
                operation,
                created_at: now,
                updated_at: now,
                last_error: None,
                progress: None,
                metadata,
            },
            cancellation: Some(CancellationToken::new()),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct SessionStore {
    sessions: Arc<RwLock<HashMap<String, Session>>>,
}

impl SessionStore {
    pub async fn create(
        &self,
        name: impl Into<String>,
        code: Option<String>,
        token_type: TokenKind,
        operation: OperationType,
        metadata: Map<String, Value>,
    ) -> Result<SessionSnapshot, ApiError> {
        let name = name.into();
        validate_session_name(&name)?;
        let mut sessions = self.sessions.write().await;
        if sessions.contains_key(&name) {
            return Err(ApiError::DuplicateSession(name));
        }
        prune_terminal_sessions(&mut sessions);
        if sessions
            .values()
            .filter(|session| !session.snapshot.state.is_terminal())
            .count()
            >= MAX_ACTIVE_SESSIONS
        {
            return Err(ApiError::ResourceLimit);
        }
        let session = Session::new(name.clone(), code, token_type, operation, metadata);
        let snapshot = session.snapshot.clone();
        sessions.insert(name, session);
        Ok(snapshot)
    }

    pub async fn get(&self, name: &str) -> Result<SessionSnapshot, ApiError> {
        validate_session_name(name)?;
        self.sessions
            .read()
            .await
            .get(name)
            .map(|session| session.snapshot.clone())
            .ok_or_else(|| ApiError::SessionNotFound(name.to_string()))
    }

    pub async fn list(&self) -> Vec<SessionSnapshot> {
        let mut snapshots: Vec<_> = self
            .sessions
            .read()
            .await
            .values()
            .map(|session| session.snapshot.clone())
            .collect();
        snapshots.sort_by(|left, right| left.name.cmp(&right.name));
        snapshots
    }

    pub async fn transition(
        &self,
        name: &str,
        next: LifecycleState,
        error: Option<String>,
    ) -> Result<SessionSnapshot, ApiError> {
        validate_session_name(name)?;
        let mut sessions = self.sessions.write().await;
        let session = sessions
            .get_mut(name)
            .ok_or_else(|| ApiError::SessionNotFound(name.to_string()))?;
        let current = session.snapshot.state;
        if !current.can_transition_to(next) {
            return Err(ApiError::InvalidTransition {
                from: current.to_string(),
                to: next.to_string(),
            });
        }
        session.snapshot.state = next;
        session.snapshot.updated_at = Utc::now();
        session.snapshot.last_error = error;
        if next.is_terminal() {
            session.cancellation = None;
        }
        let snapshot = session.snapshot.clone();
        if next.is_terminal() {
            prune_terminal_sessions(&mut sessions);
        }
        Ok(snapshot)
    }

    pub async fn set_progress(
        &self,
        name: &str,
        progress: Progress,
    ) -> Result<SessionSnapshot, ApiError> {
        validate_session_name(name)?;
        let mut sessions = self.sessions.write().await;
        let session = sessions
            .get_mut(name)
            .ok_or_else(|| ApiError::SessionNotFound(name.to_string()))?;
        if session.snapshot.state.is_terminal() {
            return Err(ApiError::OperationConflict(
                "cannot update progress for a completed session".into(),
            ));
        }
        session.snapshot.progress = Some(progress);
        session.snapshot.updated_at = Utc::now();
        Ok(session.snapshot.clone())
    }

    pub async fn set_code(&self, name: &str, code: String) -> Result<SessionSnapshot, ApiError> {
        validate_session_name(name)?;
        let mut sessions = self.sessions.write().await;
        let session = sessions
            .get_mut(name)
            .ok_or_else(|| ApiError::SessionNotFound(name.to_string()))?;
        if session.snapshot.state.is_terminal() {
            return Err(ApiError::OperationConflict(
                "cannot update the code for a completed session".into(),
            ));
        }
        session.snapshot.code = Some(code);
        session.snapshot.updated_at = Utc::now();
        Ok(session.snapshot.clone())
    }

    /// Record where a forwarded port can be reached on this device.
    pub async fn set_local_port(&self, name: &str, port: u16) -> Result<(), ApiError> {
        let mut sessions = self.sessions.write().await;
        let session = sessions
            .get_mut(name)
            .ok_or_else(|| ApiError::SessionNotFound(name.to_string()))?;
        session
            .snapshot
            .metadata
            .insert("local_port".into(), port.into());
        session.snapshot.updated_at = Utc::now();
        Ok(())
    }

    pub async fn cancellation_token(&self, name: &str) -> Option<CancellationToken> {
        self.sessions
            .read()
            .await
            .get(name)
            .and_then(|session| session.cancellation.clone())
    }

    /// Atomically mark a live session cancelled and signal its operation.
    pub async fn cancel(&self, name: &str) -> Result<SessionSnapshot, ApiError> {
        validate_session_name(name)?;
        let (snapshot, cancellation) = {
            let mut sessions = self.sessions.write().await;
            let session = sessions
                .get_mut(name)
                .ok_or_else(|| ApiError::SessionNotFound(name.to_string()))?;
            if session.snapshot.state.is_terminal() {
                return Err(ApiError::OperationConflict(
                    "session is already complete".into(),
                ));
            }
            session.snapshot.state = LifecycleState::Cancelled;
            session.snapshot.updated_at = Utc::now();
            let result = (session.snapshot.clone(), session.cancellation.take());
            prune_terminal_sessions(&mut sessions);
            result
        };
        if let Some(cancellation) = cancellation {
            cancellation.cancel();
        }
        Ok(snapshot)
    }

    /// Remove a session. Any live operation is cancelled after releasing the store lock.
    pub async fn delete(&self, name: &str) -> Result<(SessionSnapshot, bool), ApiError> {
        validate_session_name(name)?;
        let mut removed = self
            .sessions
            .write()
            .await
            .remove(name)
            .ok_or_else(|| ApiError::SessionNotFound(name.to_string()))?;
        let was_live = !removed.snapshot.state.is_terminal();
        if was_live {
            removed.snapshot.state = LifecycleState::Cancelled;
            removed.snapshot.updated_at = Utc::now();
        }
        if let Some(cancellation) = removed.cancellation {
            cancellation.cancel();
        }
        Ok((removed.snapshot, was_live))
    }

    /// Cooperatively cancel every live session without retaining a store lock across an await.
    pub async fn cancel_all(&self) -> Vec<SessionSnapshot> {
        let (tokens, snapshots): (Vec<_>, Vec<_>) = {
            let mut sessions = self.sessions.write().await;
            let mut tokens = Vec::new();
            let mut snapshots = Vec::new();
            for session in sessions.values_mut() {
                if !session.snapshot.state.is_terminal() {
                    session.snapshot.state = LifecycleState::Cancelled;
                    session.snapshot.updated_at = Utc::now();
                    snapshots.push(session.snapshot.clone());
                    if let Some(token) = session.cancellation.take() {
                        tokens.push(token);
                    }
                }
            }
            prune_terminal_sessions(&mut sessions);
            (tokens, snapshots)
        };
        for token in tokens {
            token.cancel();
        }
        snapshots
    }
}

fn prune_terminal_sessions(sessions: &mut HashMap<String, Session>) {
    let terminal_count = sessions
        .values()
        .filter(|session| session.snapshot.state.is_terminal())
        .count();
    if terminal_count <= MAX_RETAINED_TERMINAL_SESSIONS {
        return;
    }
    let remove_count = terminal_count - MAX_RETAINED_TERMINAL_SESSIONS;
    let mut completed: Vec<_> = sessions
        .iter()
        .filter(|(_, session)| session.snapshot.state.is_terminal())
        .map(|(name, session)| (name.clone(), session.snapshot.updated_at))
        .collect();
    completed.sort_by_key(|(_, updated_at)| *updated_at);
    for (name, _) in completed.into_iter().take(remove_count) {
        sessions.remove(&name);
    }
}

pub fn validate_session_name(name: &str) -> Result<(), ApiError> {
    let valid_length = !name.is_empty() && name.len() <= MAX_SESSION_NAME_LEN;
    let valid_ends = name
        .as_bytes()
        .first()
        .zip(name.as_bytes().last())
        .is_some_and(|(first, last)| first.is_ascii_alphanumeric() && last.is_ascii_alphanumeric());
    let valid_chars = name
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'));
    if valid_length && valid_ends && valid_chars {
        Ok(())
    } else {
        Err(ApiError::InvalidSessionName(name.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn empty_metadata() -> Map<String, Value> {
        Map::new()
    }

    async fn create(store: &SessionStore, name: &str) -> SessionSnapshot {
        store
            .create(
                name,
                None,
                TokenKind::TNo,
                OperationType::Connect,
                empty_metadata(),
            )
            .await
            .unwrap()
    }

    #[test]
    fn validates_names() {
        assert!(validate_session_name("home-server_1.prod").is_ok());
        for name in ["", " space", "a/b", "ends-", &"a".repeat(65)] {
            assert!(validate_session_name(name).is_err(), "{name:?}");
        }
    }

    #[tokio::test]
    async fn creates_lists_looks_up_and_deletes() {
        let store = SessionStore::default();
        create(&store, "zeta").await;
        create(&store, "alpha").await;
        assert_eq!(store.get("zeta").await.unwrap().name, "zeta");
        let names: Vec<_> = store
            .list()
            .await
            .into_iter()
            .map(|item| item.name)
            .collect();
        assert_eq!(names, ["alpha", "zeta"]);
        assert!(store.delete("alpha").await.unwrap().1);
        assert!(matches!(
            store.get("alpha").await,
            Err(ApiError::SessionNotFound(_))
        ));
    }

    #[tokio::test]
    async fn rejects_duplicates() {
        let store = SessionStore::default();
        create(&store, "same").await;
        assert!(matches!(
            store
                .create(
                    "same",
                    None,
                    TokenKind::TNo,
                    OperationType::Connect,
                    empty_metadata()
                )
                .await,
            Err(ApiError::DuplicateSession(_))
        ));
    }

    #[tokio::test]
    async fn simultaneous_creation_has_exactly_one_winner() {
        let store = SessionStore::default();
        let barrier = Arc::new(tokio::sync::Barrier::new(16));
        let mut tasks = Vec::new();
        for _ in 0..16 {
            let store = store.clone();
            let barrier = Arc::clone(&barrier);
            tasks.push(tokio::spawn(async move {
                barrier.wait().await;
                store
                    .create(
                        "same-name",
                        None,
                        TokenKind::TNo,
                        OperationType::Connect,
                        Map::new(),
                    )
                    .await
            }));
        }
        let mut successes = 0;
        for task in tasks {
            if task.await.unwrap().is_ok() {
                successes += 1;
            }
        }
        assert_eq!(successes, 1);
        assert_eq!(store.list().await.len(), 1);
    }

    #[tokio::test]
    async fn repeated_create_delete_cycles_do_not_accumulate() {
        let store = SessionStore::default();
        for _ in 0..500 {
            create(&store, "reused").await;
            store.delete("reused").await.unwrap();
        }
        assert!(store.list().await.is_empty());
    }

    #[tokio::test]
    async fn enforces_state_machine_and_drops_terminal_handles() {
        let store = SessionStore::default();
        create(&store, "flow").await;
        assert!(store
            .transition("flow", LifecycleState::Connected, None)
            .await
            .is_err());
        for state in [
            LifecycleState::Waiting,
            LifecycleState::Connected,
            LifecycleState::Active,
            LifecycleState::Closed,
        ] {
            store.transition("flow", state, None).await.unwrap();
        }
        assert!(store.cancellation_token("flow").await.is_none());
        assert!(store
            .transition("flow", LifecycleState::Active, None)
            .await
            .is_err());
    }

    #[tokio::test]
    async fn deletion_cancels_live_session() {
        let store = SessionStore::default();
        create(&store, "cancel-me").await;
        let token = store.cancellation_token("cancel-me").await.unwrap();
        store.delete("cancel-me").await.unwrap();
        assert!(token.is_cancelled());
    }

    #[tokio::test]
    async fn concurrent_store_access_is_safe() {
        let store = SessionStore::default();
        let mut tasks = Vec::new();
        for index in 0..64 {
            let store = store.clone();
            tasks.push(tokio::spawn(async move {
                store
                    .create(
                        format!("session-{index}"),
                        None,
                        TokenKind::TNo,
                        OperationType::Connect,
                        Map::new(),
                    )
                    .await
            }));
        }
        for task in tasks {
            task.await.unwrap().unwrap();
        }
        assert_eq!(store.list().await.len(), 64);
    }

    #[tokio::test]
    async fn active_session_growth_is_bounded() {
        let store = SessionStore::default();
        for index in 0..MAX_ACTIVE_SESSIONS {
            create(&store, &format!("bounded-{index}")).await;
        }
        assert!(matches!(
            store
                .create(
                    "one-too-many",
                    None,
                    TokenKind::TNo,
                    OperationType::Connect,
                    Map::new(),
                )
                .await,
            Err(ApiError::ResourceLimit)
        ));
    }
}
