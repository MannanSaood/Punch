//! Turns a short code into an authenticated, encrypted channel.
//!
//! This is SPAKE2, a password-authenticated key exchange, followed by explicit
//! key confirmation. Whoever carries the messages, including the server, learns
//! nothing that allows guessing the secret offline: every guess costs one live
//! attempt against a real peer.
//!
//! ```text
//! host  -> guest   Hello  { host share }
//! guest -> host    Reply  { guest share, guest confirmation }
//! host  -> guest   Accept { host confirmation }   or   Reject
//! ```
//!
//! The guest confirms first, so a guest that walks away before replying has
//! gained nothing, and one that replies has used up one of the host's attempts.
//!
//! This module performs no I/O; `rendezvous` carries the messages.

use super::code::PairingCode;
use chacha20poly1305::{
    aead::{Aead, KeyInit},
    ChaCha20Poly1305, Key, Nonce,
};
use hkdf::Hkdf;
use hmac::{Hmac, Mac};
use sha2::{Digest, Sha256};
use spake2::{Ed25519Group, Identity, Password, Spake2};
use zeroize::Zeroizing;

const PROTOCOL: &str = "punch pairing v2";

/// The peer does not know the same secret, or somebody altered the exchange.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mismatch;

impl std::fmt::Display for Mismatch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the codes do not match")
    }
}

impl std::error::Error for Mismatch {}

fn identities(code: &PairingCode) -> (Password, Identity, Identity) {
    (
        Password::new(code.secret()),
        Identity::new(format!("{PROTOCOL} host {}", code.slot()).as_bytes()),
        Identity::new(format!("{PROTOCOL} guest {}", code.slot()).as_bytes()),
    )
}

pub struct HostPairing {
    spake: Spake2<Ed25519Group>,
    share: Vec<u8>,
}

impl HostPairing {
    /// Start one attempt. Every attempt needs a new `HostPairing`.
    pub fn start(code: &PairingCode) -> Self {
        let (password, host, guest) = identities(code);
        let (spake, share) = Spake2::<Ed25519Group>::start_a(&password, &host, &guest);
        Self { spake, share }
    }

    pub fn share(&self) -> &[u8] {
        &self.share
    }

    /// Check the guest's reply. On success, returns the host confirmation to
    /// send back and the ready channel.
    pub fn finish(
        self,
        guest_share: &[u8],
        guest_confirmation: &[u8],
    ) -> Result<(Vec<u8>, SecureChannel), Mismatch> {
        let shared = Zeroizing::new(self.spake.finish(guest_share).map_err(|_| Mismatch)?);
        let keys = Keys::derive(&shared, &self.share, guest_share);
        verify(&keys.guest_confirm, guest_confirmation)?;
        Ok((
            confirmation(&keys.host_confirm),
            SecureChannel::new(&keys.host_to_guest, &keys.guest_to_host),
        ))
    }
}

pub struct GuestPairing {
    keys: Keys,
    share: Vec<u8>,
}

impl GuestPairing {
    pub fn respond(code: &PairingCode, host_share: &[u8]) -> Result<Self, Mismatch> {
        let (password, host, guest) = identities(code);
        let (spake, share) = Spake2::<Ed25519Group>::start_b(&password, &host, &guest);
        let shared = Zeroizing::new(spake.finish(host_share).map_err(|_| Mismatch)?);
        Ok(Self {
            keys: Keys::derive(&shared, host_share, &share),
            share,
        })
    }

    pub fn share(&self) -> &[u8] {
        &self.share
    }

    pub fn confirmation(&self) -> Vec<u8> {
        confirmation(&self.keys.guest_confirm)
    }

    pub fn finish(self, host_confirmation: &[u8]) -> Result<SecureChannel, Mismatch> {
        verify(&self.keys.host_confirm, host_confirmation)?;
        Ok(SecureChannel::new(
            &self.keys.guest_to_host,
            &self.keys.host_to_guest,
        ))
    }
}

type KeyBytes = Zeroizing<[u8; 32]>;

struct Keys {
    host_confirm: KeyBytes,
    guest_confirm: KeyBytes,
    host_to_guest: KeyBytes,
    guest_to_host: KeyBytes,
}

impl Keys {
    fn derive(shared: &[u8], host_share: &[u8], guest_share: &[u8]) -> Self {
        // SPAKE2's own output covers the identities and both shares without
        // their side byte. Salting with the exact messages binds all of it.
        let transcript = Sha256::new()
            .chain_update(PROTOCOL)
            .chain_update(host_share)
            .chain_update(guest_share)
            .finalize();
        let hkdf = Hkdf::<Sha256>::new(Some(&transcript), shared);
        let expand = |label: &str| {
            let mut key = Zeroizing::new([0u8; 32]);
            hkdf.expand(format!("{PROTOCOL} {label}").as_bytes(), &mut *key)
                .expect("32 bytes is a valid HKDF length");
            key
        };
        Self {
            host_confirm: expand("host confirm"),
            guest_confirm: expand("guest confirm"),
            host_to_guest: expand("host to guest"),
            guest_to_host: expand("guest to host"),
        }
    }
}

fn mac(key: &KeyBytes) -> Hmac<Sha256> {
    <Hmac<Sha256> as hmac::KeyInit>::new_from_slice(&**key)
        .expect("HMAC accepts any key length")
        .chain_update(PROTOCOL)
}

fn confirmation(key: &KeyBytes) -> Vec<u8> {
    mac(key).finalize().into_bytes().to_vec()
}

/// Constant-time comparison.
fn verify(key: &KeyBytes, received: &[u8]) -> Result<(), Mismatch> {
    mac(key).verify_slice(received).map_err(|_| Mismatch)
}

/// Encrypted messages in both directions. Each direction has its own key and a
/// counter nonce, so a message that is changed, repeated, reordered, reflected
/// or left out makes the next `open` fail.
pub struct SecureChannel {
    sealing: ChaCha20Poly1305,
    opening: ChaCha20Poly1305,
    sealed: u64,
    opened: u64,
}

impl SecureChannel {
    fn new(sealing: &KeyBytes, opening: &KeyBytes) -> Self {
        Self {
            sealing: ChaCha20Poly1305::new(Key::from_slice(&**sealing)),
            opening: ChaCha20Poly1305::new(Key::from_slice(&**opening)),
            sealed: 0,
            opened: 0,
        }
    }

    pub fn seal(&mut self, plaintext: &[u8]) -> anyhow::Result<Vec<u8>> {
        let nonce = take_nonce(&mut self.sealed)?;
        self.sealing
            .encrypt(&nonce, plaintext)
            .map_err(|_| anyhow::anyhow!("could not encrypt the message"))
    }

    pub fn open(&mut self, ciphertext: &[u8]) -> anyhow::Result<Vec<u8>> {
        let nonce = take_nonce(&mut self.opened)?;
        self.opening
            .decrypt(&nonce, ciphertext)
            .map_err(|_| anyhow::anyhow!("a message was altered on its way here"))
    }
}

fn take_nonce(counter: &mut u64) -> anyhow::Result<Nonce> {
    let current = *counter;
    *counter = current
        .checked_add(1)
        .ok_or_else(|| anyhow::anyhow!("too many messages on one channel"))?;
    let mut nonce = Nonce::default();
    nonce[4..].copy_from_slice(&current.to_be_bytes());
    Ok(nonce)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code(text: &str) -> PairingCode {
        PairingCode::parse(text).unwrap()
    }

    fn pair(host: &str, guest: &str) -> Result<(SecureChannel, SecureChannel), Mismatch> {
        let host_side = HostPairing::start(&code(host));
        let guest_side = GuestPairing::respond(&code(guest), host_side.share())?;
        let (confirm, host_channel) =
            host_side.finish(guest_side.share(), &guest_side.confirmation())?;
        Ok((host_channel, guest_side.finish(&confirm)?))
    }

    #[test]
    fn matching_codes_give_a_working_channel_both_ways() {
        let (mut host, mut guest) = pair("7421-K7M-Q2X", "7421k7mq2x").unwrap();
        for text in ["one", "two", ""] {
            let sealed = host.seal(text.as_bytes()).unwrap();
            assert_eq!(guest.open(&sealed).unwrap(), text.as_bytes());
            let sealed = guest.seal(text.as_bytes()).unwrap();
            assert_eq!(host.open(&sealed).unwrap(), text.as_bytes());
        }
    }

    #[test]
    fn any_difference_in_the_code_is_detected() {
        for wrong in ["7421-K7M-Q2Y", "7421-A7M-Q2X", "7422-K7M-Q2X"] {
            assert!(pair("7421-K7M-Q2X", wrong).is_err(), "accepted {wrong}");
        }
    }

    #[test]
    fn altered_or_malformed_messages_are_rejected() {
        let secret = code("7421-K7M-Q2X");
        let host = HostPairing::start(&secret);
        let guest = GuestPairing::respond(&secret, host.share()).unwrap();
        let mut confirm = guest.confirmation();
        confirm[0] ^= 1;
        assert!(host.finish(guest.share(), &confirm).is_err());

        for bad in [
            &[][..],
            &[0u8; 33],
            &[0x41u8; 33],
            &[0x42u8; 5],
            &[0xffu8; 33],
        ] {
            let host = HostPairing::start(&secret);
            assert!(host.finish(bad, &[0; 32]).is_err());
        }
        // Truncated confirmations must not pass.
        let host = HostPairing::start(&secret);
        let guest = GuestPairing::respond(&secret, host.share()).unwrap();
        let confirm = guest.confirmation();
        assert!(host.finish(guest.share(), &confirm[..16]).is_err());
    }

    #[test]
    fn a_host_cannot_be_fed_its_own_messages() {
        let secret = code("7421-K7M-Q2X");
        let host = HostPairing::start(&secret);
        let share = host.share().to_vec();
        assert!(host.finish(&share, &[0; 32]).is_err());

        // Nor does the guest accept its own confirmation as the host's.
        let host = HostPairing::start(&secret);
        let guest = GuestPairing::respond(&secret, host.share()).unwrap();
        let own = guest.confirmation();
        assert!(guest.finish(&own).is_err());
    }

    #[test]
    fn a_middleman_without_the_secret_is_detected_by_both_sides() {
        let real = code("7421-K7M-Q2X");
        let guess = code("7421-AAA-AAA");

        let host = HostPairing::start(&real);
        let fake_guest = GuestPairing::respond(&guess, host.share()).unwrap();
        assert!(host
            .finish(fake_guest.share(), &fake_guest.confirmation())
            .is_err());

        let fake_host = HostPairing::start(&guess);
        let guest = GuestPairing::respond(&real, fake_host.share()).unwrap();
        assert!(fake_host
            .finish(guest.share(), &guest.confirmation())
            .is_err());
        assert!(guest.finish(&[0; 32]).is_err());
    }

    #[test]
    fn recordings_cannot_be_replayed_into_a_later_attempt() {
        let secret = code("7421-K7M-Q2X");
        let first = HostPairing::start(&secret);
        let guest = GuestPairing::respond(&secret, first.share()).unwrap();
        let (share, confirm) = (guest.share().to_vec(), guest.confirmation());
        first.finish(&share, &confirm).unwrap();
        assert!(HostPairing::start(&secret)
            .finish(&share, &confirm)
            .is_err());
    }

    #[test]
    fn channel_detects_replay_reordering_omission_reflection_and_tampering() {
        let fresh = || pair("7421-K7M-Q2X", "7421-K7M-Q2X").unwrap();

        let (mut host, mut guest) = fresh();
        let first = host.seal(b"1").unwrap();
        guest.open(&first).unwrap();
        assert!(guest.open(&first).is_err(), "replay");

        let (mut host, mut guest) = fresh();
        let _skipped = host.seal(b"1").unwrap();
        let second = host.seal(b"2").unwrap();
        assert!(guest.open(&second).is_err(), "omission or reordering");

        let (mut host, _) = fresh();
        let own = host.seal(b"1").unwrap();
        assert!(host.open(&own).is_err(), "reflection");

        let (mut host, mut guest) = fresh();
        let mut altered = host.seal(b"1").unwrap();
        altered[0] ^= 1;
        assert!(guest.open(&altered).is_err(), "tampering");
    }
}
