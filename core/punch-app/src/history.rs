//! What this device did, for the page that shows it. Kept on this device only,
//! without codes, messages or anything that a terminal showed.

use crate::model::*;
use crate::{App, Result};
use chrono::{DateTime, Utc};
use punch_core::ConnectionKind;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Done,
    Stopped,
    Declined,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PastFile {
    pub name: String,
    pub size: u64,
    /// How many files were in it, if it was a folder.
    #[serde(default)]
    pub folder: Option<u32>,
}

/// One session that is over.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Past {
    pub kind: Kind,
    /// The name of the paired device. Empty if a code was used.
    pub device: String,
    /// What somebody called themselves who came with a code for a group.
    #[serde(default)]
    pub guest: String,
    pub began: DateTime<Utc>,
    pub ended: DateTime<Utc>,
    pub outcome: Outcome,
    pub connection: Option<ConnectionKind>,
    #[serde(default)]
    pub files: Vec<PastFile>,
    #[serde(default)]
    pub port: Option<u16>,
    /// How many bytes went through that port.
    #[serde(default)]
    pub traffic: u64,
    /// A terminal of this computer, or files, that nobody here was asked about.
    #[serde(default)]
    pub unattended: bool,
}

impl Past {
    pub(crate) fn of(session: &Session) -> Self {
        let files = session.files.iter().map(|file| PastFile {
            name: file.name.clone(),
            size: file.size,
            folder: file.folder.as_ref().map(|it| it.files),
        });
        Self {
            kind: session.kind,
            device: session
                .peer
                .as_ref()
                .map(|it| it.name.clone())
                .unwrap_or_default(),
            guest: session.guest.clone().unwrap_or_default(),
            began: session.since,
            ended: session.ended.unwrap_or_else(Utc::now),
            outcome: match session.state {
                State::Done => Outcome::Done,
                State::Stopped => Outcome::Stopped,
                State::Declined => Outcome::Declined,
                _ => Outcome::Failed,
            },
            connection: session.connection,
            files: files.collect(),
            port: session.port.as_ref().map(|it| it.port),
            traffic: session.traffic,
            unattended: session.unasked,
        }
    }
}

impl App {
    pub(crate) async fn remember(&self, past: Past) {
        let settings = self.settings();
        let wanted = match past.kind {
            // The core keeps its own log of these, which cannot be turned off.
            Kind::HostedTerminal | Kind::HostedPointer => false,
            // Everybody who came has an entry of their own.
            Kind::Collect | Kind::HandOut => false,
            // Somebody wanted more or less sound.
            Kind::Media => false,
            // It is how a person finds out about them.
            _ if past.unattended => true,
            Kind::Chat => settings.keep_history && settings.chat_log,
            _ => settings.keep_history,
        };
        if wanted {
            let written = punch_core::append_log(punch_core::HISTORY, past).await;
            if let Err(error) = written {
                tracing::warn!("the history could not be written: {error:#}");
            }
        }
    }

    /// Newest first. Also has who controlled this computer, with the terminals that the `punch` command hosted.
    pub async fn history(&self) -> Result<Vec<Past>> {
        let mut all: Vec<Past> = punch_core::read_log(punch_core::HISTORY).await?;
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        all.extend(terminals().await?);
        all.sort_by_key(|it| std::cmp::Reverse(it.ended));
        Ok(all)
    }
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
async fn terminals() -> anyhow::Result<Vec<Past>> {
    use punch_core::devices::shell::{self, Access, ApprovedBy};
    use punch_core::devices::terminal::End;
    let records = shell::history().await?;
    let past = records.into_iter().filter_map(|record| {
        // One without an end is still running, or Punch was killed.
        let end = record.ended?;
        let lasted = chrono::Duration::try_seconds(i64::try_from(record.seconds).ok()?)?;
        Some(Past {
            kind: match record.access {
                Access::Terminal => Kind::HostedTerminal,
                Access::Pointer => Kind::HostedPointer,
            },
            device: record.device,
            guest: String::new(),
            began: record.time - lasted,
            ended: record.time,
            outcome: match end {
                End::Stopped => Outcome::Stopped,
                End::Failed => Outcome::Failed,
                _ => Outcome::Done,
            },
            connection: None,
            files: vec![],
            port: None,
            traffic: 0,
            unattended: record.approved_by == ApprovedBy::Unattended,
        })
    });
    Ok(past.collect())
}
