use super::private_fs;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::OnceLock;

static LOG_WRITE_LOCK: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();
const MAX_LOG_ENTRIES: usize = 1000;
const MAX_LOG_BYTES: u64 = 16 * 1024 * 1024;

#[derive(Debug, Serialize, Deserialize, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionType {
    Direct,
    Relay,
}

/// A single session log entry.
/// Stored locally on the device only — never sent anywhere.
#[derive(Debug, Serialize, Deserialize)]
pub struct SessionLog {
    pub session_id: String,
    pub token_code: String,
    pub connection_type: ConnectionType,
    pub started_at: chrono::DateTime<chrono::Utc>,
    pub ended_at: chrono::DateTime<chrono::Utc>,
    pub bytes_sent: u64,
    pub bytes_received: u64,
}

impl SessionLog {
    #[allow(dead_code)]
    pub fn duration_seconds(&self) -> i64 {
        (self.ended_at - self.started_at).num_seconds()
    }
}

/// Returns the path to the local log file.
pub fn log_path() -> PathBuf {
    let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
    home.join(".punch").join("logs").join("sessions.json")
}

/// Appends a session log entry to the local log file.
/// The log file is a JSON array of session entries.
pub async fn write_log(mut entry: SessionLog) -> anyhow::Result<()> {
    // Session codes are short-lived bearer secrets. Keep the field for log format
    // compatibility, but never persist the credential itself.
    entry.token_code = "<redacted>".to_string();
    append_json(log_path(), entry).await
}

/// Append to a JSON-array log using one serialized, flushed replacement write.
pub(crate) async fn append_json<T>(path: PathBuf, entry: T) -> anyhow::Result<()>
where
    T: Serialize + DeserializeOwned,
{
    let _guard = LOG_WRITE_LOCK
        .get_or_init(|| tokio::sync::Mutex::new(()))
        .lock()
        .await;
    if let Some(parent) = path.parent() {
        if let Some(root) = parent
            .parent()
            .filter(|root| root.file_name().is_some_and(|name| name == ".punch"))
        {
            private_fs::ensure_directory(root)?;
        }
        private_fs::ensure_directory(parent)?;
    }
    let _file_lock = private_fs::lock(&path.with_extension("lock")).await?;
    let mut logs: Vec<T> = match private_fs::read(&path, MAX_LOG_BYTES).await {
        Ok(bytes) => serde_json::from_slice(&bytes)?,
        Err(error)
            if error
                .downcast_ref::<std::io::Error>()
                .is_some_and(|error| error.kind() == std::io::ErrorKind::NotFound) =>
        {
            vec![]
        }
        Err(error) => return Err(error),
    };
    if logs.len() >= MAX_LOG_ENTRIES {
        logs.drain(..=logs.len() - MAX_LOG_ENTRIES);
    }
    logs.push(entry);
    let json = serde_json::to_vec_pretty(&redact_sensitive_fields(serde_json::to_value(&logs)?))?;
    anyhow::ensure!(
        json.len() as u64 <= MAX_LOG_BYTES,
        "log entry exceeds retention limit"
    );
    private_fs::replace(&path, &json).await
}

pub(crate) fn redact_sensitive_fields(mut value: serde_json::Value) -> serde_json::Value {
    match &mut value {
        serde_json::Value::Object(object) => {
            for (key, value) in object {
                if matches!(
                    key.as_str(),
                    "command" | "code" | "token_code" | "text" | "payload"
                ) {
                    *value = serde_json::Value::String("<redacted>".into());
                } else {
                    *value = redact_sensitive_fields(std::mem::take(value));
                }
            }
        }
        serde_json::Value::Array(array) => {
            for value in array {
                *value = redact_sensitive_fields(std::mem::take(value));
            }
        }
        _ => {}
    }
    value
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, Serialize, Deserialize)]
    struct Record(u32);

    #[tokio::test]
    async fn append_also_redacts_legacy_secret_fields() {
        let path =
            std::env::temp_dir().join(format!("punch-legacy-log-{}.json", uuid::Uuid::new_v4()));
        tokio::fs::write(
            &path,
            br#"[{"command":"old-command-secret","token_code":"4829"}]"#,
        )
        .await
        .unwrap();
        append_json(
            path.clone(),
            serde_json::json!({"command":"new-command-secret","token_code":"5931"}),
        )
        .await
        .unwrap();
        let stored = tokio::fs::read_to_string(&path).await.unwrap();
        for secret in ["old-command-secret", "new-command-secret", "4829", "5931"] {
            assert!(!stored.contains(secret));
        }
        tokio::fs::remove_file(path).await.unwrap();
    }

    #[tokio::test]
    async fn log_retention_is_bounded() {
        let path = std::env::temp_dir().join(format!("punch-log-{}.json", uuid::Uuid::new_v4()));
        let initial: Vec<_> = (0..MAX_LOG_ENTRIES as u32).map(Record).collect();
        tokio::fs::write(&path, serde_json::to_vec(&initial).unwrap())
            .await
            .unwrap();
        append_json(path.clone(), Record(MAX_LOG_ENTRIES as u32))
            .await
            .unwrap();
        let records: Vec<Record> =
            serde_json::from_slice(&tokio::fs::read(&path).await.unwrap()).unwrap();
        assert_eq!(records.len(), MAX_LOG_ENTRIES);
        assert_eq!(records.first().unwrap().0, 1);
        assert_eq!(records.last().unwrap().0, MAX_LOG_ENTRIES as u32);
        tokio::fs::remove_file(path).await.unwrap();
    }
}
