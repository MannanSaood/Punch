//! Letting a paired device control this computer: with the keys for music and
//! video, or with the pointer and the keyboard.
//!
//! The keys for media need a permission and no question. The pointer is full
//! control of the account, like a terminal: a person here is asked each time, and
//! whatever ends terminals ends it as well.

use super::reach::{may_ask, Asked, Reply, Session, UNEXPECTED};
use super::remote::{Action, FromCaller, FromHost};
use super::shell::{may_host, prove_unlock, Access, ApprovedBy, Record};
use super::terminal::End;
use super::{wire, DeviceInfo, Need, Permission};
use crate::OperationContext;
use anyhow::Context;
use iroh::endpoint::Connection;
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, watch};

/// For the caller to open the stream, which it does at once.
const OPENING_TIMEOUT: Duration = Duration::from_secs(10);
/// Nobody holds a remote for longer without pressing a key.
const MEDIA_IDLE: Duration = Duration::from_secs(10 * 60);
/// More than a person presses.
const BETWEEN_KEYS: Duration = Duration::from_millis(50);

/// What was checked before a person is asked.
pub(super) struct Checked {
    pointer: bool,
    unlocked: bool,
    administrator: bool,
}

/// The error is what the caller is told, which is less than the log here says.
pub(super) async fn check(session: &mut Session, pointer: bool) -> Result<Checked, Reply> {
    if !pointer {
        // Not again at once if this computer could not do it.
        if !may_ask(session.device.id(), Permission::Media) {
            return Err(Reply::Busy);
        }
        return Ok(Checked {
            pointer,
            unlocked: false,
            administrator: false,
        });
    }
    let administrator = may_host()?;
    if !session.also_needs(&[Need::Control]).await {
        return Err(Reply::NotAllowed);
    }
    if !may_ask(session.device.id(), Permission::Control) {
        return Err(Reply::Busy);
    }
    let unlocked = prove_unlock(session, Permission::Control).await?;
    Ok(Checked {
        pointer,
        unlocked,
        administrator,
    })
}

/// A paired device wants to control this computer.
pub struct ControlRequest {
    pub(super) asked: Asked,
    pub(super) checked: Checked,
}

impl ControlRequest {
    pub fn device(&self) -> DeviceInfo {
        DeviceInfo::from(&self.asked.session.device)
    }

    /// The pointer and the keyboard, and not only the keys for media. **A person
    /// has to approve that.**
    pub fn is_pointer(&self) -> bool {
        self.checked.pointer
    }

    /// Whether the other device proved just now that a person is there.
    pub fn is_unlocked(&self) -> bool {
        self.checked.unlocked
    }

    /// Whether this account can become Administrator. Say so when asking.
    pub fn is_administrator(&self) -> bool {
        self.checked.administrator
    }

    /// Resolves when an answer no longer matters.
    pub async fn gone(&self) {
        self.asked.gone().await;
    }

    pub async fn decline(self) {
        self.asked.decline().await;
    }

    /// This computer cannot do that, or not now.
    pub async fn turn_away(self) {
        self.asked.turn_away().await;
    }

    /// Runs it to its end. `actions` gets what to do, and nothing after this has
    /// returned. While `paused` is true, drop it all. Cancelling the context
    /// stops it.
    pub async fn accept(
        self,
        context: &OperationContext,
        actions: mpsc::Sender<Action>,
        paused: watch::Receiver<bool>,
    ) -> anyhow::Result<End> {
        let Checked {
            pointer, unlocked, ..
        } = self.checked;
        let session = match pointer {
            true => self.asked.accept().await?,
            false => self.asked.let_in().await?,
        };
        // Like a terminal, there is none without a record of it.
        let record = match pointer {
            true => {
                match Record::begin(&session, Access::Pointer, ApprovedBy::Person, unlocked).await {
                    Ok(record) => Some(record),
                    Err(error) => {
                        session.end(End::Failed).await;
                        return Err(error);
                    }
                }
            }
            false => None,
        };
        let result = Self::run(&session, pointer, context, actions, paused).await;
        let end = *result.as_ref().unwrap_or(&End::Failed);
        session.end(end).await;
        if let Some(record) = record {
            record.end(end).await?;
        }
        result
    }

    async fn run(
        session: &Session,
        pointer: bool,
        context: &OperationContext,
        actions: mpsc::Sender<Action>,
        paused: watch::Receiver<bool>,
    ) -> anyhow::Result<End> {
        // Time has passed since these were checked, so check them again.
        anyhow::ensure!(
            session.is_allowed().await && (!pointer || may_host().is_ok()),
            "the device is no longer allowed to do this"
        );
        let settings = session.devices.settings()?;
        let minutes = |it: u32| Duration::from_secs(60 * u64::from(it));
        let (idle, total) = match pointer {
            true => (
                minutes(settings.idle_minutes),
                minutes(settings.max_minutes),
            ),
            false => (MEDIA_IDLE, Duration::MAX),
        };
        let pass = session.pass();
        let connection = &session.connection;
        let stopped = context.cancellation_token();
        let program_stopped = session.context.cancellation_token();
        let interrupted = async {
            tokio::select! {
                biased;
                () = pass.ended() => match may_still(session, pointer) {
                    true => End::Stopped,
                    false => End::Revoked,
                },
                () = stopped.cancelled() => End::Stopped,
                () = program_stopped.cancelled() => End::Stopped,
                _ = connection.closed() => End::Left,
            }
        };
        tokio::select! {
            biased;
            end = interrupted => Ok(end),
            () = sleep(total) => Ok(End::TimeUp),
            end = serve(connection, pointer, idle, &actions, paused) => end,
        }
    }
}

async fn sleep(time: Duration) {
    match Instant::now().checked_add(time) {
        Some(end) => tokio::time::sleep_until(end.into()).await,
        None => std::future::pending().await,
    }
}

/// After [`super::Devices::stop_terminals`], the device may ask again.
fn may_still(session: &Session, pointer: bool) -> bool {
    let permission = match pointer {
        true => Permission::Control,
        false => Permission::Media,
    };
    let (devices, id) = (&session.devices, session.device.id());
    devices.admit(id, &[Need::Permission(permission)]).is_some()
}

async fn serve(
    connection: &Connection,
    pointer: bool,
    idle: Duration,
    actions: &mpsc::Sender<Action>,
    mut paused: watch::Receiver<bool>,
) -> anyhow::Result<End> {
    // Not the stream of the questions, so that a yes cannot be saved up for later.
    let opened = tokio::time::timeout(OPENING_TIMEOUT, connection.accept_bi());
    let (mut send, mut recv) = opened
        .await
        .context("the other device did not begin to control")??;
    let beginning = tokio::time::timeout(OPENING_TIMEOUT, wire::recv(&mut recv)).await;
    let beginning = beginning.context("the other device did not begin to control")??;
    anyhow::ensure!(matches!(beginning, FromCaller::Begin), UNEXPECTED);
    let telling = async move {
        loop {
            let now = FromHost {
                paused: *paused.borrow_and_update(),
            };
            wire::send(&mut send, &now).await?;
            if paused.changed().await.is_err() {
                return std::future::pending::<anyhow::Result<End>>().await;
            }
        }
    };
    let doing = async {
        loop {
            let next = wire::recv::<FromCaller>(&mut recv);
            let Ok(next) = tokio::time::timeout(idle, next).await else {
                return Ok(End::Idle);
            };
            let action = match next? {
                FromCaller::Begin => anyhow::bail!(UNEXPECTED),
                FromCaller::Act { action } => action,
                FromCaller::Leave => return Ok(End::Left),
            };
            anyhow::ensure!(action.is_possible(pointer), UNEXPECTED);
            let is_media = matches!(action, Action::Media { .. });
            // Whoever does all this has stopped.
            if actions.send(action).await.is_err() {
                return Ok(End::Failed);
            }
            if is_media {
                tokio::time::sleep(BETWEEN_KEYS).await;
            }
        }
    };
    tokio::select! {
        end = doing => end,
        end = telling => end,
    }
}
