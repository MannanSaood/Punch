//! File transfer safety — risk classification, consent protocol,
//! and mandatory local acceptance logging.
//!
//! Philosophy: inform, never block. User always decides.
//! Acceptance is always logged locally regardless of --log flag.

use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Risk level of a file based on its extension.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum RiskLevel {
    High,   // executables, scripts
    Medium, // archives (may contain executables)
    Low,    // documents, media
}

impl RiskLevel {
    pub fn icon(&self) -> &'static str {
        match self {
            RiskLevel::High => "🔴",
            RiskLevel::Medium => "🟡",
            RiskLevel::Low => "🟢",
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            RiskLevel::High => "HIGH RISK",
            RiskLevel::Medium => "MEDIUM RISK",
            RiskLevel::Low => "LOW RISK",
        }
    }

    pub fn description(&self) -> &'static str {
        match self {
            RiskLevel::High => "Executable or script — can run code on your system",
            RiskLevel::Medium => "Archive — may contain executable files inside",
            RiskLevel::Low => "Document or media — generally safe",
        }
    }
}

const HIGH_RISK_EXTENSIONS: &[&str] = &[
    "exe", "bat", "cmd", "com", "msi", "dll", "so", "dylib", "sh", "bash", "zsh", "fish", "ps1",
    "psm1", "psd1", "app", "dmg", "pkg", "deb", "rpm", "vbs", "vbe", "js", "jse", "wsf", "wsh",
    "scr", "pif", "reg", "inf",
];

const MEDIUM_RISK_EXTENSIONS: &[&str] = &[
    "zip", "tar", "gz", "tgz", "bz2", "xz", "7z", "rar", "jar", "war", "ear", "apk", "ipa",
];

/// Classify the risk level of a file by its extension.
pub fn classify(filename: &str) -> RiskLevel {
    let ext = Path::new(filename)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();

    if HIGH_RISK_EXTENSIONS.contains(&ext.as_str()) {
        RiskLevel::High
    } else if MEDIUM_RISK_EXTENSIONS.contains(&ext.as_str()) {
        RiskLevel::Medium
    } else {
        RiskLevel::Low
    }
}

/// Generate a short session fingerprint for verbal verification.
/// Both sides see the same fingerprint — derived from file checksum.
pub fn session_fingerprint(checksum: &str) -> String {
    // Take first 12 chars of checksum, group into 3x4 for readability
    let chars: Vec<char> = checksum.chars().take(12).collect();
    if chars.len() < 12 {
        return "invalid-checksum".to_string();
    }
    format!(
        "{}-{}-{}",
        chars[0..4].iter().collect::<String>(),
        chars[4..8].iter().collect::<String>(),
        chars[8..12].iter().collect::<String>()
    )
}

/// Information shown to the receiver before they accept.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TransferConsent {
    pub filename: String,
    pub size_mb: f64,
    pub extension: String,
    pub risk: RiskLevel,
    pub checksum: String,
    pub fingerprint: String,
    pub sender_addr: String,
}

impl TransferConsent {
    pub fn build(filename: &str, total_size: u64, checksum: &str, sender_addr: &str) -> Self {
        let ext = Path::new(filename)
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("unknown")
            .to_string();

        TransferConsent {
            filename: filename.to_string(),
            size_mb: total_size as f64 / (1024.0 * 1024.0),
            extension: ext,
            risk: classify(filename),
            checksum: checksum.to_string(),
            fingerprint: session_fingerprint(checksum),
            sender_addr: sender_addr.to_string(),
        }
    }
}

// ─── ACCEPTANCE LOG ───────────────────────────────────────────────────────────

/// A record of every transfer acceptance decision — always logged locally.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AcceptanceRecord {
    pub timestamp: chrono::DateTime<Utc>,
    pub filename: String,
    pub size_bytes: u64,
    pub checksum: String,
    pub fingerprint: String,
    pub risk_level: String,
    pub sender_addr: String,
    pub decision: String, // "accepted" | "rejected" | "timeout"
    pub dest_path: String,
}

fn acceptance_log_path() -> std::path::PathBuf {
    let home = dirs::home_dir().unwrap_or_else(|| std::path::PathBuf::from("."));
    home.join(".punch").join("logs").join("transfers.json")
}

/// Log a transfer acceptance decision locally.
/// Always called regardless of --log flag — this is a safety record.
pub async fn log_acceptance(
    consent: &TransferConsent,
    total_size: u64,
    accepted: bool,
    dest_path: &str,
) -> anyhow::Result<()> {
    let record = AcceptanceRecord {
        timestamp: Utc::now(),
        filename: consent.filename.clone(),
        size_bytes: total_size,
        checksum: consent.checksum.clone(),
        fingerprint: consent.fingerprint.clone(),
        risk_level: consent.risk.label().to_string(),
        sender_addr: consent.sender_addr.clone(),
        decision: if accepted { "accepted" } else { "rejected" }.to_string(),
        dest_path: dest_path.to_string(),
    };

    write_acceptance_record(record).await
}

async fn write_acceptance_record(record: AcceptanceRecord) -> anyhow::Result<()> {
    crate::dashboard_server::emit(
        "transfer_decision",
        serde_json::json!({
            "filename": record.filename,
            "size_bytes": record.size_bytes,
            "decision": record.decision,
            "risk_level": record.risk_level,
            "fingerprint": record.fingerprint,
            "dest_path": record.dest_path,
        }),
    );

    crate::logger::append_json(acceptance_log_path(), record).await
}
