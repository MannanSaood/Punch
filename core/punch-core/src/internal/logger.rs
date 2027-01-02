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
    /// The name of the paired device. Empty if a code was used.
    #[serde(default)]
    pub device: String,
}

impl SessionLog {
    #[allow(dead_code)]
    pub fn duration_seconds(&self) -> i64 {
        (self.ended_at - self.started_at).num_seconds()
    }
}

/// Appends a session log entry to the local log file.
/// The log file is a JSON array of session entries.
pub async fn write_log(mut entry: SessionLog) -> anyhow::Result<()> {
    // Session codes are short-lived bearer secrets. Keep the field for log format
    // compatibility, but never persist the credential itself.
    entry.token_code = "<redacted>".to_string();
    append_log("sessions.json", entry).await
}

/// Every log there is. What they are for is in the documentation of the types
/// that they contain.
const LOGS: [&str; 6] = [
    "sessions.json",
    "transfers.json",
    "forward.json",
    "connections.json",
    "terminal.json",
    HISTORY,
];

/// What the history of the apps shows. The `punch` command does not write it.
pub const HISTORY: &str = "history.json";

/// Forget what this device did: every log, also of the `punch` command.
pub async fn clear_history() -> anyhow::Result<()> {
    let folder = private_fs::state_directory(true)?;
    let _guard = LOG_WRITE_LOCK
        .get_or_init(|| tokio::sync::Mutex::new(()))
        .lock()
        .await;
    for name in LOGS {
        let path = folder.join(name);
        if path.exists() {
            let _file_lock = private_fs::lock(&path.with_extension("lock")).await?;
            private_fs::replace(&path, b"[]").await?;
        }
    }
    Ok(())
}

/// Append to one of the logs in the private state folder. The oldest entry of
/// the `device` with the most of them goes when it is full.
pub async fn append_log<T>(name: &str, entry: T) -> anyhow::Result<()>
where
    T: Serialize + DeserializeOwned,
{
    append_json(private_fs::state_directory(true)?.join(name), entry).await
}

/// All entries of one of the logs, oldest first. A log that was never written
/// is empty.
pub async fn read_log<T: DeserializeOwned>(name: &str) -> anyhow::Result<Vec<T>> {
    read_json(&private_fs::state_directory(true)?.join(name)).await
}

async fn read_json<T: DeserializeOwned>(path: &std::path::Path) -> anyhow::Result<Vec<T>> {
    match private_fs::read(path, MAX_LOG_BYTES).await {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
        Err(error)
            if error
                .downcast_ref::<std::io::Error>()
                .is_some_and(|error| error.kind() == std::io::ErrorKind::NotFound) =>
        {
            Ok(vec![])
        }
        Err(error) => Err(error),
    }
}

/// Forget the oldest entry of the device that has the most of them. Otherwise a
/// device could push out what the log says about it, or about others.
fn make_room(logs: &mut Vec<serde_json::Value>) {
    let device = |entry: &serde_json::Value| entry["device"].as_str().unwrap_or("").to_string();
    let mut counts = std::collections::HashMap::new();
    for entry in logs.iter() {
        *counts.entry(device(entry)).or_insert(0usize) += 1;
    }
    let most = counts.into_iter().max_by_key(|(_, count)| *count);
    let oldest = most.and_then(|(most, _)| logs.iter().position(|it| device(it) == most));
    logs.remove(oldest.unwrap_or(0));
}

/// Append to a JSON-array log using one serialized, flushed replacement write.
async fn append_json<T>(path: PathBuf, entry: T) -> anyhow::Result<()>
where
    T: Serialize + DeserializeOwned,
{
    let _guard = LOG_WRITE_LOCK
        .get_or_init(|| tokio::sync::Mutex::new(()))
        .lock()
        .await;
    let _file_lock = private_fs::lock(&path.with_extension("lock")).await?;
    let logs: Vec<serde_json::Value> = read_json(&path).await?;
    let mut logs: Vec<_> = logs.into_iter().map(redact_sensitive_fields).collect();
    while logs.len() >= MAX_LOG_ENTRIES {
        make_room(&mut logs);
    }
    let mut entry = redact_sensitive_fields(serde_json::to_value(entry)?);
    let json = loop {
        logs.push(entry);
        let json = serde_json::to_vec_pretty(&logs)?;
        entry = logs.pop().unwrap_or_default();
        if json.len() as u64 <= MAX_LOG_BYTES || logs.is_empty() {
            break json;
        }
        // Long names can fill it long before there are so many entries.
        for _ in 0..logs.len().div_ceil(10) {
            make_room(&mut logs);
        }
    };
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

    /// The log's folder must belong to this user, which `/tmp` itself does not.
    fn private_folder() -> PathBuf {
        let folder = std::env::temp_dir().join(format!("punch-log-{}", uuid::Uuid::new_v4()));
        private_fs::ensure_directory(&folder).unwrap();
        folder
    }

    #[test]
    fn a_device_only_pushes_out_its_own_entries() {
        let entry =
            |device: &str, number: usize| serde_json::json!({"device": device, "number": number});
        let mut logs = vec![entry("phone", 0), entry("phone", 1)];
        logs.extend((0..10).map(|number| entry("noisy", number)));
        for _ in 0..8 {
            make_room(&mut logs);
        }
        let phones = logs.iter().filter(|it| it["device"] == "phone").count();
        assert_eq!((phones, logs.len()), (2, 4));
        assert_eq!(logs[2]["number"], 8);
        make_room(&mut vec![serde_json::json!({"no": "device"})]);
    }

    #[tokio::test]
    async fn append_also_redacts_legacy_secret_fields() {
        let folder = private_folder();
        let path = folder.join("log.json");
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
        tokio::fs::remove_dir_all(folder).await.unwrap();
    }

    #[tokio::test]
    async fn long_entries_make_room_too() {
        let folder = private_folder();
        let path = folder.join("log.json");
        let long = "x".repeat(40_000);
        let entry = |number| serde_json::json!({"device": "", "name": long, "number": number});
        let initial: Vec<_> = (0..419).map(entry).collect();
        let initial = serde_json::to_vec(&initial).unwrap();
        assert!(initial.len() as u64 <= MAX_LOG_BYTES);
        tokio::fs::write(&path, initial).await.unwrap();
        append_json(path.clone(), entry(1000)).await.unwrap();
        let records: Vec<serde_json::Value> = read_json(&path).await.unwrap();
        assert_eq!(records.last().unwrap()["number"], 1000);
        assert!((300..419).contains(&records.len()));
        tokio::fs::remove_dir_all(folder).await.unwrap();
    }

    #[tokio::test]
    async fn log_retention_is_bounded() {
        let folder = private_folder();
        let path = folder.join("log.json");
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
        tokio::fs::remove_dir_all(folder).await.unwrap();
    }
}
