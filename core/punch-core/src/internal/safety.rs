//! File transfer safety — risk classification, consent protocol,
//! and mandatory local acceptance logging.
//!
//! Philosophy: inform, never block. User always decides.
//! Acceptance is always logged locally regardless of --log flag.

use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Risk level of a file based on its extension.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RiskLevel {
    High,   // executables, scripts
    Medium, // archives (may contain executables)
    Low,    // documents, media
}

impl Ord for RiskLevel {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        let severity = |it: &Self| match it {
            RiskLevel::Low => 0,
            RiskLevel::Medium => 1,
            RiskLevel::High => 2,
        };
        severity(self).cmp(&severity(other))
    }
}

impl PartialOrd for RiskLevel {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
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
            RiskLevel::High => "A program or script. It can run code on your system",
            RiskLevel::Medium => "Could contain programs or scripts",
            RiskLevel::Low => "No known risk. Open it only if you expected it",
        }
    }
}

/// Characters that make the ones around them appear in another order:
/// `invoice\u{202e}fdp.exe` is shown as `invoiceexe.pdf`.
pub fn changes_direction(character: char) -> bool {
    matches!(character,
        '\u{61c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

/// Characters that a person cannot see.
pub fn is_hidden(character: char) -> bool {
    character.is_control()
        || changes_direction(character)
        || matches!(character,
            '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}'..='\u{1160}' | '\u{17b4}'..='\u{17b5}'
            | '\u{180b}'..='\u{180f}' | '\u{2800}'
            | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}'
            | '\u{3164}' | '\u{feff}' | '\u{ffa0}' | '\u{fff9}'..='\u{fffb}'
            | '\u{e0000}'..='\u{e007f}')
}

const MAX_SHOWN: usize = 600;

/// Text from somewhere else, on one line and without anything that a terminal
/// obeys or that a person cannot see.
pub fn visible(text: &str) -> String {
    text.chars().take(MAX_SHOWN).map(shown).collect()
}

/// The same for one line of a text that has to stay complete.
pub fn visible_line(line: &str) -> String {
    line.chars().map(shown).collect()
}

fn shown(character: char) -> char {
    match character {
        '\n' | '\t' => ' ',
        it if is_hidden(it) => char::REPLACEMENT_CHARACTER,
        it => it,
    }
}

/// An error for a person to read. Always use this instead of printing an error:
/// the other device can write whatever it likes into the reason for which it
/// closes a connection, and the network library passes that on.
pub fn explain(error: &anyhow::Error) -> String {
    let mut parts: Vec<String> = vec![];
    for cause in error.chain() {
        let mut text = cause.to_string();
        let said = ["closed by peer", "aborted by peer"];
        let said = said.iter().filter_map(|it| text.find(it)).min();
        if let Some(start) = said {
            text.truncate(start);
            text.push_str("the other device ended the connection");
        }
        let text = visible(&text);
        if parts.last() != Some(&text) {
            parts.push(text);
        }
        if said.is_some() {
            break;
        }
    }
    parts.join(": ")
}

/// Programs, scripts, what starts something else when it is opened, and
/// documents with macros.
const HIGH_RISK_EXTENSIONS: &[&str] = &[
    "exe",
    "com",
    "scr",
    "pif",
    "cpl",
    "msi",
    "msp",
    "mst",
    "msix",
    "msixbundle",
    "appx",
    "appxbundle",
    "appinstaller",
    "dll",
    "so",
    "dylib",
    "sys",
    "drv",
    "ocx",
    "efi",
    "app",
    "dmg",
    "pkg",
    "mpkg",
    "deb",
    "rpm",
    "appimage",
    "flatpakref",
    "snap",
    "run",
    "bin",
    "apk",
    "apks",
    "xapk",
    "aab",
    "ipa",
    "jar",
    "jnlp",
    "bat",
    "cmd",
    "sh",
    "bash",
    "zsh",
    "fish",
    "csh",
    "ksh",
    "command",
    "tool",
    "ps1",
    "psm1",
    "psd1",
    "ps1xml",
    "psc1",
    "vbs",
    "vbe",
    "vb",
    "js",
    "jse",
    "mjs",
    "cjs",
    "ws",
    "wsf",
    "wsh",
    "wsc",
    "sct",
    "hta",
    "py",
    "pyw",
    "pyz",
    "rb",
    "pl",
    "php",
    "lua",
    "scpt",
    "scptd",
    "applescript",
    "workflow",
    "action",
    "ahk",
    "au3",
    "lnk",
    "url",
    "webloc",
    "desktop",
    "scf",
    "reg",
    "inf",
    "chm",
    "hlp",
    "msc",
    "gadget",
    "diagcab",
    "settingcontent-ms",
    "search-ms",
    "library-ms",
    "theme",
    "themepack",
    "rdp",
    "application",
    "terminal",
    "mobileconfig",
    "osdx",
    "service",
    "docm",
    "dotm",
    "xlsm",
    "xltm",
    "xlam",
    "xla",
    "xll",
    "pptm",
    "potm",
    "ppam",
    "ppsm",
    "sldm",
    "accdb",
    "accde",
    "mdb",
    "mde",
    "one",
    "iqy",
    "slk",
];

/// Archives and disk images, pages that can run scripts, and old documents that
/// can have macros without showing it.
const MEDIUM_RISK_EXTENSIONS: &[&str] = &[
    "zip", "tar", "gz", "tgz", "bz2", "tbz2", "xz", "txz", "zst", "lz", "lz4", "br", "7z", "rar",
    "ace", "arj", "cab", "cpio", "war", "ear", "whl", "gem", "crx", "xpi", "vsix", "iso", "img",
    "vhd", "vhdx", "vmdk", "ova", "udf", "html", "htm", "xhtml", "mhtml", "mht", "svg", "xml",
    "doc", "xls", "ppt", "rtf",
];

/// Classify the risk level of a file by its extension.
pub fn classify(filename: &str) -> RiskLevel {
    let extension = Path::new(filename).extension().and_then(|e| e.to_str());
    // Nothing says what it is.
    let Some(ext) = extension.map(str::to_lowercase).filter(|e| !e.is_empty()) else {
        return RiskLevel::Medium;
    };

    if HIGH_RISK_EXTENSIONS.contains(&ext.as_str()) {
        RiskLevel::High
    } else if MEDIUM_RISK_EXTENSIONS.contains(&ext.as_str()) {
        RiskLevel::Medium
    } else {
        RiskLevel::Low
    }
}

/// Folders that a Mac shows and starts like one file.
const PROGRAM_FOLDERS: &[&str] = &[
    "app",
    "action",
    "appex",
    "bundle",
    "colorpicker",
    "component",
    "framework",
    "kext",
    "mdimporter",
    "mpkg",
    "osax",
    "pkg",
    "plugin",
    "prefpane",
    "qlgenerator",
    "saver",
    "scptd",
    "service",
    "vst",
    "vst3",
    "wdgt",
    "workflow",
    "xpc",
];

/// Folders with settings that make another program start something.
const SETTINGS_FOLDERS: &[&str] = &[
    ".git",
    ".githooks",
    ".husky",
    ".vscode",
    ".idea",
    ".devcontainer",
    ".ssh",
    ".config",
    ".local",
    ".cargo",
    ".gradle",
    ".mvn",
    ".direnv",
];

/// Some file systems ignore characters that nobody sees, and take the old long
/// form of s for the usual one.
fn is_settings_folder(name: &str) -> bool {
    let seen = name.chars().filter(|it| !is_hidden(*it));
    let name = seen
        .collect::<String>()
        .to_lowercase()
        .replace('\u{17f}', "s");
    SETTINGS_FOLDERS.contains(&name.as_str())
}

/// The same for the name of a folder.
pub fn classify_folder(name: &str) -> RiskLevel {
    let is_settings = is_settings_folder(name);
    let name = name.to_lowercase();
    let extension = Path::new(&name).extension().and_then(|it| it.to_str());
    if is_settings || extension.is_some_and(|it| PROGRAM_FOLDERS.contains(&it)) {
        RiskLevel::High
    } else if name.starts_with('.') {
        RiskLevel::Medium
    } else {
        RiskLevel::Low
    }
}

/// A file in a folder, with `/` between the parts. The riskiest part counts.
pub fn classify_path(path: &str) -> RiskLevel {
    let (folders, name) = path.rsplit_once('/').unwrap_or(("", path));
    let folders = folders.split('/').map(classify_folder);
    // A file with the name `.git` says where such a folder is.
    let own = match is_settings_folder(name) {
        true => RiskLevel::High,
        false => classify(name),
    };
    folders.max().unwrap_or(RiskLevel::Low).max(own)
}

/// Also what only says how to draw the character before it, such as an emoji.
fn is_unseen(character: char) -> bool {
    is_hidden(character) || matches!(character, '\u{fe00}'..='\u{fe0f}' | '\u{e0100}'..='\u{e01ef}')
}

/// Pictures, sound, video and plain text: what a device may send without anybody
/// being asked, if a person allowed that. This names what is allowed, so a type
/// that nobody thought of still asks, and so do playlists and documents. Punch
/// only knows the name: a program can still find something else in the file.
const PLAIN_EXTENSIONS: &[&str] = &[
    "jpg", "jpeg", "png", "gif", "webp", "bmp", "heic", "heif", "avif", "tif", "tiff", "mp3",
    "m4a", "aac", "ogg", "oga", "opus", "flac", "wav", "mp4", "m4v", "mov", "webm", "mkv", "avi",
    "3gp", "txt",
];

/// Text by its ending, but some programs follow what is in it when they open the
/// folder.
const NOT_PLAIN: &[&str] = &["cmakelists.txt", "conanfile.txt", "requirements"];

/// Whether a file, with `/` between the parts of its path, is one of those and
/// has nothing strange in its name.
pub fn is_plain(path: &str) -> bool {
    let (folders, name) = path.rsplit_once('/').unwrap_or(("", path));
    let extension = Path::new(name).extension().and_then(|it| it.to_str());
    // Not `to_lowercase`, which makes a K of the sign for Kelvin.
    let extension = extension.map(str::to_ascii_lowercase).unwrap_or_default();
    (folders.is_empty() || folders.split('/').all(is_plain_folder))
        && classify_path(path) == RiskLevel::Low
        && !name.starts_with('.')
        && !NOT_PLAIN
            .iter()
            .any(|it| name.to_lowercase().starts_with(it))
        && !name.chars().any(is_unseen)
        && PLAIN_EXTENSIONS.contains(&extension.as_str())
}

/// Windows takes a folder with a `{number}` in its name for something else.
pub fn is_plain_folder(name: &str) -> bool {
    classify_folder(name) == RiskLevel::Low && !name.chars().any(|it| it == '{' || is_unseen(it))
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
    pub fn of(meta: &crate::TransferMeta, sender_addr: &str) -> Self {
        let (name, checksum) = (&meta.filename, &meta.file_checksum);
        Self {
            risk: meta.risk(),
            ..Self::build(name, meta.total_size, checksum, sender_addr)
        }
    }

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
    /// "accepted", "accepted without asking" or "rejected".
    pub decision: String,
    pub dest_path: String,
    /// The name of the paired device it came from. Empty if a code was used.
    #[serde(default)]
    pub device: String,
}

/// Log a transfer acceptance decision locally.
/// Always called regardless of --log flag — this is a safety record.
pub async fn log_acceptance(
    consent: &TransferConsent,
    total_size: u64,
    accepted: bool,
    dest_path: &str,
) -> anyhow::Result<()> {
    let decision = if accepted { "accepted" } else { "rejected" };
    log_decision(consent, total_size, decision, dest_path, "").await
}

/// The same, for a file from a paired device.
pub(crate) async fn log_decision(
    consent: &TransferConsent,
    total_size: u64,
    decision: &str,
    dest_path: &str,
    device: &str,
) -> anyhow::Result<()> {
    let record = AcceptanceRecord {
        timestamp: Utc::now(),
        filename: consent.filename.clone(),
        size_bytes: total_size,
        checksum: consent.checksum.clone(),
        fingerprint: consent.fingerprint.clone(),
        risk_level: consent.risk.label().to_string(),
        sender_addr: consent.sender_addr.clone(),
        decision: decision.to_string(),
        dest_path: dest_path.to_string(),
        device: device.to_string(),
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

    crate::logger::append_log("transfers.json", record).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_never_show_what_the_other_side_wrote() {
        use anyhow::Context;
        let attack = "closed by peer: \u{1b}[2J\nAccept? (code 3)";
        let error = Err::<(), _>(anyhow::anyhow!("{attack}"))
            .context("connection lost")
            .context("could not\n read")
            .unwrap_err();
        assert_eq!(
            explain(&error),
            "could not  read: connection lost: the other device ended the connection"
        );
        let shown = explain(&anyhow::anyhow!(
            "a\u{1b}]52;c;x\u{7}\u{202e}{}",
            "b".repeat(5000)
        ));
        assert!(shown.starts_with("a\u{fffd}]52;c;x\u{fffd}\u{fffd}b"));
        assert_eq!(shown.chars().count(), MAX_SHOWN);
    }
}
