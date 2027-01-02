//! One place to enter a code, whatever it was made for.
//!
//! The device that made the code says what it is. Nothing is fetched, opened or
//! approved by entering it.

use super::chat::ChatGuest;
use super::devices::pair::PairingGuest;
use super::forward::ForwardGuest;
use super::group::GroupGuest;
use super::peer::{Joined, Purpose};
use super::pipe::PipeReceiver;
use super::transfer::FileReceiver;
use crate::OperationContext;

/// What a code led to. Drop it to leave.
pub enum Opened {
    /// Look at [`FileReceiver::files`], then accept or decline.
    Files(FileReceiver),
    /// Look at [`ForwardGuest::offer`], then connect or decline.
    Port(ForwardGuest),
    Chat(ChatGuest),
    Pipe(PipeReceiver),
    /// Somebody wants to pair the two devices.
    Pairing(PairingGuest),
    /// Files from or for several people.
    Group(GroupGuest),
}

impl std::fmt::Debug for Opened {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Files(_) => "Files",
            Self::Port(_) => "Port",
            Self::Chat(_) => "Chat",
            Self::Pipe(_) => "Pipe",
            Self::Pairing(_) => "Pairing",
            Self::Group(_) => "Group",
        })
    }
}

/// Find out what a code is for.
pub async fn open(server: &str, code: &str, context: OperationContext) -> anyhow::Result<Opened> {
    let joined = Joined::<serde_json::Value>::open(server, code, None, &context).await?;
    Ok(match joined.purpose() {
        Purpose::File => Opened::Files(FileReceiver::new(joined.typed()?, context)?),
        Purpose::Forward => Opened::Port(ForwardGuest::new(joined.typed()?, context)),
        Purpose::Chat => Opened::Chat(ChatGuest::new(joined.typed()?, context)),
        Purpose::Pipe => Opened::Pipe(PipeReceiver::new(joined.typed()?, context)),
        Purpose::Pair => Opened::Pairing(PairingGuest::new(joined.typed()?, context)),
        Purpose::Group => Opened::Group(GroupGuest::new(joined.typed()?, context)?),
        Purpose::Paired => anyhow::bail!("that is not a code for this"),
    })
}
