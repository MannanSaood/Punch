//! Two devices get to know each other: `punch pair`.
//!
//! The code only brings them together. What keeps strangers out are the words,
//! which both people compare, and that both of them approve.

use super::unlock::check_key;
use super::{checked_name, digest, platform, wire, DeviceInfo, Devices, NewDevice};
use crate::code::PairingCode;
use crate::internal::peer::{
    Hosting, Joined, Patience, Purpose, CLOSE_DECLINED, CLOSE_DONE, CLOSE_FAILED,
};
use crate::{Failure, FailureKind, OperationContext};
use anyhow::Context;
use iroh::endpoint::{Connection, RecvStream, SendStream};
use iroh::{PublicKey, SecretKey, Signature};
use serde::{Deserialize, Serialize};
use std::time::Duration;
use zeroize::Zeroizing;

/// For the messages that need no person.
const EXCHANGE_TIMEOUT: Duration = Duration::from_secs(20);
/// For two people to compare the words.
pub const APPROVAL_TIMEOUT: Duration = Duration::from_secs(5 * 60);
const GOODBYE_TIMEOUT: Duration = Duration::from_secs(5);
const WORDS: usize = 4;

/// Which end of a connection a device is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Role {
    Host,
    Guest,
}

/// 32 bytes that only the two ends of this connection know, different for every
/// connection and every label.
pub(crate) fn export(connection: &Connection, label: &str) -> anyhow::Result<Zeroizing<[u8; 32]>> {
    let mut secret = Zeroizing::new([0; 32]);
    connection
        .export_keying_material(&mut *secret, label.as_bytes(), b"")
        .map_err(|_| anyhow::anyhow!("the connection has no secret to export"))?;
    Ok(secret)
}

/// What a device signs to show on this connection that it has its permanent key.
fn statement(
    connection: &Connection,
    role: Role,
    host: &[u8; 32],
    guest: &[u8; 32],
) -> anyhow::Result<[u8; 32]> {
    let role: &[u8] = match role {
        Role::Host => b"host",
        Role::Guest => b"guest",
    };
    let binding = export(connection, "punch identity")?;
    Ok(digest("punch identity 1", &[role, host, guest, &*binding]))
}

pub(crate) fn prove(
    identity: &SecretKey,
    connection: &Connection,
    role: Role,
    other: &[u8; 32],
) -> anyhow::Result<String> {
    let own = *identity.public().as_bytes();
    let (host, guest) = match role {
        Role::Host => (&own, other),
        Role::Guest => (other, &own),
    };
    let signature = identity.sign(&statement(connection, role, host, guest)?);
    Ok(data_encoding::HEXLOWER.encode(&signature.to_bytes()))
}

/// Check what `other`, which has this role, signed.
pub(crate) fn check_proof(
    proof: &str,
    connection: &Connection,
    role: Role,
    own: &PublicKey,
    other: &[u8; 32],
) -> anyhow::Result<()> {
    let own = own.as_bytes();
    let (host, guest) = match role {
        Role::Host => (other, own),
        Role::Guest => (own, other),
    };
    let wrong = "the other device could not prove who it is";
    let proof = data_encoding::HEXLOWER
        .decode(proof.as_bytes())
        .ok()
        .and_then(|it| <[u8; 64]>::try_from(it).ok())
        .context(wrong)?;
    anyhow::ensure!(own != other, wrong);
    PublicKey::from_bytes(other)
        .ok()
        .context(wrong)?
        .verify(
            &statement(connection, role, host, guest)?,
            &Signature::from_bytes(&proof),
        )
        .ok()
        .context(wrong)
}

/// What a device says about itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Card {
    #[serde(with = "super::hex")]
    key: [u8; 32],
    name: String,
    platform: String,
    #[serde(with = "super::hex_option")]
    unlock: Option<Vec<u8>>,
}

impl Card {
    fn parse(text: &str) -> anyhow::Result<Self> {
        let card: Self = wire::parse(text.as_bytes())?;
        anyhow::ensure!(
            checked_name(&card.name)? == card.name,
            "the other device has an invalid name"
        );
        anyhow::ensure!(
            (1..=20).contains(&card.platform.len())
                && card.platform.bytes().all(|b| b.is_ascii_alphanumeric()),
            "the other device has an invalid description"
        );
        if let Some(key) = &card.unlock {
            check_key(key)?;
        }
        Ok(card)
    }
}

/// The card is kept as the text that was sent, because that is what counts for
/// the commitment and the words.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Reveal {
    #[serde(with = "super::hex")]
    nonce: [u8; 32],
    card: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Commitment {
    #[serde(with = "super::hex")]
    commitment: [u8; 32],
}

impl Reveal {
    fn commitment(&self) -> [u8; 32] {
        digest(
            "punch pairing commit 1",
            &[&self.nonce, self.card.as_bytes()],
        )
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Proof {
    proof: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Approval {
    approved: bool,
}

fn words(
    connection: &Connection,
    label: &str,
    host: &Reveal,
    guest: &Reveal,
) -> anyhow::Result<[&'static str; WORDS]> {
    let secret = export(connection, "punch words")?;
    let digest = digest(
        label,
        &[
            &*secret,
            &host.nonce,
            host.card.as_bytes(),
            &guest.nonce,
            guest.card.as_bytes(),
        ],
    );
    Ok(pick(&digest))
}

/// The first 44 bits, 11 for each word.
fn pick(digest: &[u8; 32]) -> [&'static str; WORDS] {
    let bits = u64::from_be_bytes(*digest.first_chunk().expect("a digest has 32 bytes"));
    let list = bip39::Language::English.word_list();
    std::array::from_fn(|index| list[(bits >> (64 - 11 * (index + 1))) as usize & 2047])
}

enum End {
    Host(Box<Hosting>),
    Guest(Box<Joined<()>>),
}

impl End {
    async fn close(self) {
        match self {
            Self::Host(hosting) => hosting.close().await,
            Self::Guest(joined) => joined.close().await,
        }
    }
}

/// The side that shows the code.
pub struct PairingHost {
    hosting: Hosting,
    devices: Devices,
    unlock: Option<Vec<u8>>,
    context: OperationContext,
}

impl PairingHost {
    /// `unlock` is the public key of [`super::unlock::UnlockKey`], if this
    /// device has one.
    pub async fn open(
        server: &str,
        devices: Devices,
        unlock: Option<Vec<u8>>,
        context: OperationContext,
    ) -> anyhow::Result<Self> {
        Ok(Self {
            hosting: Hosting::open(server, Purpose::Pair, &context).await?,
            devices,
            unlock,
            context,
        })
    }

    pub fn code(&self) -> &PairingCode {
        self.hosting.code()
    }

    /// Wait for the other device. The code is used up, whatever happens next.
    pub async fn wait(mut self) -> anyhow::Result<Introduction> {
        let connection = self
            .hosting
            .next(&(), Patience::None, &self.context)
            .await?;
        self.hosting.retire_code();
        Introduction::begin(
            End::Host(Box::new(self.hosting)),
            connection,
            Role::Host,
            self.devices,
            self.unlock,
            self.context,
        )
        .await
    }
}

/// The side that types the code.
pub async fn join(
    server: &str,
    code: &str,
    devices: Devices,
    unlock: Option<Vec<u8>>,
    context: OperationContext,
) -> anyhow::Result<Introduction> {
    let joined = Joined::open(server, code, Purpose::Pair, &context).await?;
    PairingGuest::new(joined, context)
        .meet(devices, unlock)
        .await
}

/// The side that typed the code, before anything about this device is told.
pub struct PairingGuest {
    joined: Joined<()>,
    context: OperationContext,
}

impl PairingGuest {
    pub(crate) fn new(joined: Joined<()>, context: OperationContext) -> Self {
        Self { joined, context }
    }

    pub async fn meet(
        self,
        devices: Devices,
        unlock: Option<Vec<u8>>,
    ) -> anyhow::Result<Introduction> {
        let connection = self.joined.connect(&self.context).await?;
        Introduction::begin(
            End::Guest(Box::new(self.joined)),
            connection,
            Role::Guest,
            devices,
            unlock,
            self.context,
        )
        .await
    }
}

/// The two devices are connected, and nobody has approved anything yet.
pub struct Introduction {
    end: End,
    connection: Connection,
    send: SendStream,
    recv: RecvStream,
    devices: Devices,
    card: Card,
    words: [&'static str; WORDS],
    link: Zeroizing<[u8; 32]>,
    context: OperationContext,
}

impl Introduction {
    async fn begin(
        end: End,
        connection: Connection,
        role: Role,
        devices: Devices,
        unlock: Option<Vec<u8>>,
        context: OperationContext,
    ) -> anyhow::Result<Self> {
        let met = context
            .cancellable(async {
                tokio::time::timeout(
                    EXCHANGE_TIMEOUT,
                    meet(
                        &connection,
                        role,
                        devices.identity(),
                        own_card(&devices, unlock)?,
                    ),
                )
                .await
                .context("the other device did not answer in time")?
            })
            .await;
        match met {
            Ok(met) => Ok(Self {
                end,
                connection,
                send: met.send,
                recv: met.recv,
                devices,
                card: met.card,
                words: met.words,
                link: met.link,
                context,
            }),
            Err(error) => {
                connection.close(CLOSE_FAILED.into(), b"pairing failed");
                end.close().await;
                Err(error)
            }
        }
    }

    /// Both people have to see the same four words.
    pub fn words(&self) -> [&'static str; WORDS] {
        self.words
    }

    /// What the other device calls itself. Anyone can choose any name.
    pub fn name(&self) -> &str {
        &self.card.name
    }

    pub fn platform(&self) -> &str {
        &self.card.platform
    }

    /// The entry that approving will replace, with all its permissions.
    pub fn replaces(&self) -> Option<DeviceInfo> {
        let all = self.devices.all().ok()?;
        let same = all.iter().find(|device| device.key == self.card.key);
        same.map(DeviceInfo::from)
    }

    /// Resolves if the other device leaves, so that nobody answers in vain.
    pub async fn gone(&self) {
        self.connection.closed().await;
    }

    /// The words are the same here. Waits until the other person says so too,
    /// and only then keeps the device.
    pub async fn approve(mut self) -> anyhow::Result<DeviceInfo> {
        let context = self.context.clone();
        let agreed = context
            .cancellable(async {
                wire::send(&mut self.send, &Approval { approved: true }).await?;
                let answer = wire::recv::<Approval>(&mut self.recv);
                let answer = tokio::time::timeout(APPROVAL_TIMEOUT, answer)
                    .await
                    .context("the other person did not answer in time")?
                    .context("the other device did not approve")?;
                anyhow::ensure!(
                    answer.approved,
                    Failure::new(FailureKind::Declined, "the other device did not approve")
                );
                self.devices
                    .add(NewDevice {
                        name: self.card.name.clone(),
                        platform: self.card.platform.clone(),
                        key: self.card.key,
                        link: self.link.clone(),
                        unlock: self.card.unlock.clone(),
                    })
                    .await
            })
            .await;
        if agreed.is_ok() {
            // Closing now could throw away our own approval.
            let _ = self.send.finish();
            let _ = tokio::time::timeout(GOODBYE_TIMEOUT, self.send.stopped()).await;
            self.connection.close(CLOSE_DONE.into(), b"paired");
        } else {
            self.connection
                .close(CLOSE_DECLINED.into(), b"not approved");
        }
        self.end.close().await;
        agreed
    }

    pub async fn reject(mut self) {
        let _ = wire::send(&mut self.send, &Approval { approved: false }).await;
        let _ = self.send.finish();
        let _ = tokio::time::timeout(GOODBYE_TIMEOUT, self.send.stopped()).await;
        self.connection
            .close(CLOSE_DECLINED.into(), b"not approved");
        self.end.close().await;
    }
}

struct Met {
    send: SendStream,
    recv: RecvStream,
    card: Card,
    words: [&'static str; WORDS],
    link: Zeroizing<[u8; 32]>,
}

fn own_card(devices: &Devices, unlock: Option<Vec<u8>>) -> anyhow::Result<Card> {
    if let Some(key) = &unlock {
        check_key(key)?;
    }
    Ok(Card {
        key: *devices.public_key().as_bytes(),
        name: devices.settings()?.name,
        platform: platform().into(),
        unlock,
    })
}

/// Commit, then reveal: whoever sits in between has to choose their keys before
/// they know what the words will be.
async fn reveal(
    role: Role,
    own: &Reveal,
    send: &mut SendStream,
    recv: &mut RecvStream,
) -> anyhow::Result<Reveal> {
    match role {
        Role::Host => {
            let commitment = own.commitment();
            wire::send(send, &Commitment { commitment }).await?;
            let theirs = wire::recv(recv).await?;
            wire::send(send, own).await?;
            Ok(theirs)
        }
        Role::Guest => {
            let promised: Commitment = wire::recv(recv).await?;
            wire::send(send, own).await?;
            let theirs: Reveal = wire::recv(recv).await?;
            anyhow::ensure!(
                theirs.commitment() == promised.commitment,
                "the other device changed its mind; somebody may be in between"
            );
            Ok(theirs)
        }
    }
}

/// Words for two devices that do not get to know each other. They only belong to
/// this connection. Each use has a `label` of its own.
pub(crate) async fn compare(
    connection: &Connection,
    role: Role,
    label: &str,
    send: &mut SendStream,
    recv: &mut RecvStream,
) -> anyhow::Result<Vec<&'static str>> {
    let own = Reveal {
        nonce: rand::random(),
        card: String::new(),
    };
    let theirs = reveal(role, &own, send, recv).await?;
    anyhow::ensure!(
        theirs.card.is_empty(),
        "the other device sent something this version of Punch does not know"
    );
    let (host, guest) = match role {
        Role::Host => (&own, &theirs),
        Role::Guest => (&theirs, &own),
    };
    Ok(words(connection, label, host, guest)?.to_vec())
}

async fn meet(
    connection: &Connection,
    role: Role,
    identity: &SecretKey,
    card: Card,
) -> anyhow::Result<Met> {
    let own = Reveal {
        nonce: rand::random(),
        card: serde_json::to_string(&card)?,
    };
    let (mut send, mut recv) = match role {
        Role::Host => connection.open_bi().await?,
        Role::Guest => connection.accept_bi().await?,
    };
    let theirs = reveal(role, &own, &mut send, &mut recv).await?;
    let card = Card::parse(&theirs.card)?;
    let proof = prove(identity, connection, role, &card.key)?;
    wire::send(&mut send, &Proof { proof }).await?;
    let Proof { proof } = wire::recv(&mut recv).await?;
    let (their_role, host, guest) = match role {
        Role::Host => (Role::Guest, &own, &theirs),
        Role::Guest => (Role::Host, &theirs, &own),
    };
    check_proof(
        &proof,
        connection,
        their_role,
        &identity.public(),
        &card.key,
    )?;

    let own_key = *identity.public().as_bytes();
    let (host_key, guest_key) = match role {
        Role::Host => (own_key, card.key),
        Role::Guest => (card.key, own_key),
    };
    let secret = export(connection, "punch link")?;
    let link = Zeroizing::new(digest("punch link 1", &[&*secret, &host_key, &guest_key]));
    Ok(Met {
        words: words(connection, "punch pairing words 1", host, guest)?,
        send,
        recv,
        card,
        link,
    })
}
