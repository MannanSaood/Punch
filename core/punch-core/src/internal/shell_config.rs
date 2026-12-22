//! Shell session configuration for Device B (the host).
//! Stored at ~/.punch/shell_config.json
//! Sensible defaults protect users who never configure it.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ShellConfig {
    /// Commands that are always blocked — never reach the PTY
    pub blocked_commands: Vec<String>,

    /// Paths that trigger auto-block when accessed
    pub blocked_paths: Vec<String>,

    /// Patterns that trigger a real-time alert on Device B
    /// Device B sees alert and can allow/block/always-block
    pub suspicious_patterns: Vec<String>,

    /// If true, shell stays alive when Device A disconnects
    /// Device A can reconnect and resume the session
    pub persist_on_disconnect: bool,

    /// Max session duration in minutes (0 = unlimited)
    pub max_session_minutes: u64,

    /// Shell to use (defaults to system shell)
    /// Deprecated: retained only to deserialize older configuration files.
    pub shell: Option<String>,

    /// Trusted OS/container sandbox broker. Punch never launches a host shell
    /// directly; the broker must enter confinement before starting its shell.
    pub sandbox_broker: Option<SandboxBroker>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SandboxBroker {
    pub program: String,
    #[serde(default)]
    pub args: Vec<String>,
    pub display_name: String,
}

impl Default for ShellConfig {
    fn default() -> Self {
        ShellConfig {
            blocked_commands: vec![
                "rm -rf /".into(),
                "rm -rf /*".into(),
                "mkfs".into(),
                "dd if=/dev/zero".into(),
                "dd if=/dev/random".into(),
                ":(){:|:&};:".into(), // fork bomb
                "chmod -R 777 /".into(),
                "chown -R".into(),
                "> /dev/sda".into(),
                "format c:".into(), // Windows
            ],
            blocked_paths: vec![
                "/etc/shadow".into(),
                "/etc/sudoers".into(),
                "/boot".into(),
                "/proc/sysrq-trigger".into(),
            ],
            suspicious_patterns: vec![
                "/etc/passwd".into(),
                "~/.ssh".into(),
                ".ssh/id_rsa".into(),
                ".ssh/authorized_keys".into(),
                "sudo".into(),
                "su ".into(),
                "chmod 777".into(),
                "curl | bash".into(),
                "wget | bash".into(),
                "curl | sh".into(),
                "wget | sh".into(),
                "base64 -d".into(),
                "eval".into(),
                "history -c".into(),
                "/etc/crontab".into(),
                "nc -l".into(), // reverse shell
                "ncat -l".into(),
                "bash -i".into(),
            ],
            persist_on_disconnect: false,
            max_session_minutes: 60,
            shell: None,
            sandbox_broker: None,
        }
    }
}

impl ShellConfig {
    pub fn config_path() -> PathBuf {
        let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
        home.join(".punch").join("shell_config.json")
    }

    /// Load config from disk, or create default if not present.
    pub async fn load() -> Self {
        let path = match super::private_fs::state_directory(false) {
            Ok(directory) => directory.join("shell_config.json"),
            Err(_) => return Self::default(),
        };

        if path.exists() {
            match super::private_fs::read(&path, 1024 * 1024).await {
                Ok(content) => match serde_json::from_slice::<ShellConfig>(&content) {
                    Ok(cfg) => return cfg,
                    Err(e) => {
                        tracing::warn!("Shell config parse error: {} — using defaults", e);
                    }
                },
                Err(e) => tracing::warn!("Shell config read error: {} — using defaults", e),
            }
        }

        // First run — write defaults to disk
        let default = ShellConfig::default();
        let _ = default.save().await;
        default
    }

    pub async fn save(&self) -> anyhow::Result<()> {
        let path = super::private_fs::state_directory(false)?.join("shell_config.json");
        super::private_fs::replace(&path, &serde_json::to_vec_pretty(self)?).await
    }

    /// Check if a command string matches any blocked pattern.
    /// Returns the matched pattern if blocked.
    pub fn is_blocked(&self, cmd: &str) -> Option<&str> {
        let cmd_lower = cmd.to_lowercase();
        for pattern in &self.blocked_commands {
            if cmd_lower.contains(&pattern.to_lowercase()) {
                return Some(pattern.as_str());
            }
        }
        self.blocked_paths
            .iter()
            .find(|path| cmd_lower.contains(&path.to_lowercase()))
            .map(|p| p.as_str())
    }

    /// Check if a command matches any suspicious pattern.
    /// Returns all matched patterns.
    pub fn suspicious_matches(&self, cmd: &str) -> Vec<&str> {
        let cmd_lower = cmd.to_lowercase();
        self.suspicious_patterns
            .iter()
            .filter(|p| cmd_lower.contains(&p.to_lowercase()))
            .map(|p| p.as_str())
            .collect()
    }

    pub fn sandbox_broker(&self) -> anyhow::Result<&SandboxBroker> {
        let broker = self.sandbox_broker.as_ref().ok_or_else(|| {
            anyhow::anyhow!("remote shell disabled: no sandbox broker configured")
        })?;
        anyhow::ensure!(
            std::path::Path::new(&broker.program).is_absolute()
                && !broker.display_name.trim().is_empty()
                && broker.args.len() <= 64
                && broker.args.iter().all(|argument| argument.len() <= 4096),
            "invalid sandbox broker configuration"
        );
        Ok(broker)
    }
}

#[cfg(test)]
mod sandbox_tests {
    use super::*;

    #[test]
    fn remote_shell_fails_closed_without_a_sandbox_broker() {
        assert!(ShellConfig::default().sandbox_broker().is_err());
    }

    #[test]
    fn sandbox_broker_requires_an_explicit_absolute_program() {
        let mut config = ShellConfig {
            sandbox_broker: Some(SandboxBroker {
                program: "relative-launcher".into(),
                args: vec![],
                display_name: "test".into(),
            }),
            ..ShellConfig::default()
        };
        assert!(config.sandbox_broker().is_err());
        config.sandbox_broker.as_mut().unwrap().program = std::env::current_exe()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        assert!(config.sandbox_broker().is_ok());
    }
}

/// Audit log entry for a shell session.
#[derive(Debug, Serialize, Deserialize)]
pub struct ShellSessionLog {
    pub session_id: String,
    pub started_at: chrono::DateTime<chrono::Utc>,
    pub ended_at: Option<chrono::DateTime<chrono::Utc>>,
    pub peer_node_id: String,
    pub token_type: String,
    pub commands: Vec<CommandEntry>,
    pub terminated_by: TerminatedBy,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct CommandEntry {
    pub timestamp: chrono::DateTime<chrono::Utc>,
    pub command: String,
    pub disposition: CommandDisposition,
}

#[derive(Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum CommandDisposition {
    Allowed,
    Blocked,
    SuspiciousAllowed,
    SuspiciousBlocked,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TerminatedBy {
    ConsentRejected,
    HostKilled,
    PeerDisconnected,
    SessionTimeout,
    PeerClosed,
}

pub fn shell_log_path() -> PathBuf {
    let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
    home.join(".punch").join("logs").join("shell_sessions.json")
}

pub async fn write_shell_log(mut entry: ShellSessionLog) -> anyhow::Result<()> {
    for command in &mut entry.commands {
        command.command = "<redacted>".into();
    }
    crate::logger::append_json(shell_log_path(), entry).await
}
