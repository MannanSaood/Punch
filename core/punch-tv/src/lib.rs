//! Shows a screen live on a TV with Google Cast, as Chrome does: the TV has the
//! app for that already, and gets pictures and sound encrypted over UDP.
//!
//! Written after the specification of the Open Screen project,
//! <https://chromium.googlesource.com/openscreen/+/HEAD/cast/protocol/>.
//! Everything here stays in the local network, unless somebody passes it on: see
//! [`Far`].

mod channel;
#[cfg(any(test, feature = "fake"))]
pub mod fake;
mod find;
mod message;
mod packets;
mod real;
mod show;
mod stream;
mod way;

pub use channel::Connected;
pub use find::{find, find_own, Tv};
pub use show::{Chosen, Codec, End, Kind, Now, Offer, Piece, Show};
pub use way::{Far, FarPackets};
