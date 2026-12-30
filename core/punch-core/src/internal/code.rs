//! Pairing codes such as `7421-K7M-Q2X`.
//!
//! The four digits are the *slot*. The server assigns it and uses it to
//! introduce two devices. The six characters are the *secret*, which must never
//! be sent anywhere: both devices prove they know it instead (see `pairing`).

use rand::{rand_core::UnwrapErr, rngs::SysRng, RngExt};
use zeroize::Zeroizing;

/// 32 symbols, without 0/O and 1/I, which are easy to confuse.
const ALPHABET: &[u8; 32] = b"23456789ABCDEFGHJKLMNPQRSTUVWXYZ";
const SLOT_LEN: usize = 4;
const SECRET_LEN: usize = 6;

/// What a QR code starts with. The code follows, and nothing else: no server, no
/// link and no name.
pub const QR_PREFIX: &str = "PUNCH:";

/// Deliberately does not implement `Display`, so that showing the secret always
/// takes an explicit call to [`PairingCode::reveal`].
#[derive(Clone)]
pub struct PairingCode {
    slot: String,
    secret: Zeroizing<String>,
}

fn invalid(message: &str) -> crate::Failure {
    crate::Failure::new(crate::FailureKind::InvalidCode, message)
}

impl PairingCode {
    /// Combine a server-assigned slot with a fresh secret made on this device.
    pub fn generate(slot: &str) -> anyhow::Result<Self> {
        anyhow::ensure!(valid_slot(slot), "server assigned an invalid slot");
        let secret = (0..SECRET_LEN)
            .map(|_| ALPHABET[UnwrapErr(SysRng).random_range(0..ALPHABET.len())] as char)
            .collect();
        Ok(Self {
            slot: slot.to_string(),
            secret: Zeroizing::new(secret),
        })
    }

    /// Parse what a person typed. Case, spaces and dashes do not matter.
    pub fn parse(input: &str) -> anyhow::Result<Self> {
        let compact: Zeroizing<String> = Zeroizing::new(
            input
                .chars()
                .filter(|c| !c.is_whitespace() && *c != '-')
                .map(|c| c.to_ascii_uppercase())
                .collect(),
        );
        anyhow::ensure!(
            compact.is_ascii() && compact.len() == SLOT_LEN + SECRET_LEN,
            invalid("a code has 4 digits and 6 characters, like 7421-K7M-Q2X")
        );
        let (slot, secret) = compact.split_at(SLOT_LEN);
        anyhow::ensure!(valid_slot(slot), invalid("a code starts with 4 digits"));
        anyhow::ensure!(
            !secret.contains(['0', '1', 'I', 'O']),
            invalid("codes never contain 0, 1, I or O; please check the code")
        );
        anyhow::ensure!(
            secret.bytes().all(|b| ALPHABET.contains(&b)),
            invalid("a code contains only letters and digits")
        );
        Ok(Self {
            slot: slot.to_string(),
            secret: Zeroizing::new(secret.to_string()),
        })
    }

    /// Read what a camera found in a QR code: [`QR_PREFIX`] and a code, exactly as
    /// [`PairingCode::reveal`] writes it. Everything else is refused, because
    /// anybody can put a QR code somewhere. A code from here is used like one that
    /// was typed: it approves nothing.
    pub fn from_qr(text: &str) -> anyhow::Result<Self> {
        let code = text.strip_prefix(QR_PREFIX).filter(|it| it.len() == 12);
        let code = code.and_then(|it| Some((it, Self::parse(it).ok()?)));
        match code {
            Some((written, code)) if *code.reveal() == written => Ok(code),
            _ => Err(invalid("this is not a QR code of Punch").into()),
        }
    }

    /// For devices that need no code, because they share a key already. Such a
    /// name and secret are far too long for people.
    pub(crate) fn between_devices(name: String, secret: String) -> Self {
        Self {
            slot: name,
            secret: Zeroizing::new(secret),
        }
    }

    /// The public part, which may be sent to the server and written to logs.
    pub fn slot(&self) -> &str {
        &self.slot
    }

    pub(crate) fn secret(&self) -> &str {
        &self.secret
    }

    /// The full code, for the person who will share it.
    pub fn reveal(&self) -> Zeroizing<String> {
        let (first, second) = self.secret.split_at(SECRET_LEN / 2);
        Zeroizing::new(format!("{}-{first}-{second}", self.slot))
    }
}

impl std::fmt::Debug for PairingCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "PairingCode({}-***-***)", self.slot)
    }
}

fn valid_slot(slot: &str) -> bool {
    slot.len() == SLOT_LEN && slot.bytes().all(|b| b.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn codes_survive_how_people_type_them() {
        let code = PairingCode::parse("7421-K7M-Q2X").unwrap();
        assert_eq!((code.slot(), code.secret()), ("7421", "K7MQ2X"));
        assert_eq!(*code.reveal(), "7421-K7M-Q2X");
        for typed in ["7421k7mq2x", " 7421 K7M q2x\n", "74-21-K7-MQ-2X"] {
            assert_eq!(*PairingCode::parse(typed).unwrap().reveal(), "7421-K7M-Q2X");
        }
    }

    #[test]
    fn malformed_codes_are_rejected() {
        for bad in [
            "",
            "7421",
            "7421-K7M-Q2",
            "7421-K7M-Q2XX",
            "K7MQ-742-123",
            "7421-K0M-Q2X",
            "7421-KIM-Q2X",
            "7421-K7M-Q2!",
            "7421-K7M-é2",
            "７421-K7M-Q2X",
        ] {
            assert!(PairingCode::parse(bad).is_err(), "accepted {bad:?}");
        }
        assert!(PairingCode::generate("74a1").is_err());
    }

    #[test]
    fn only_a_code_is_taken_from_a_qr_code() {
        let code = PairingCode::from_qr("PUNCH:7421-K7M-Q2X").unwrap();
        assert_eq!(*code.reveal(), "7421-K7M-Q2X");
        for bad in [
            "",
            "PUNCH:",
            "7421-K7M-Q2X",
            "punch:7421-K7M-Q2X",
            "PUNCH:7421K7MQ2X",
            "PUNCH:7421-k7m-q2x",
            "PUNCH: 7421-K7M-Q2X",
            "PUNCH:7421-K7M-Q2X\n",
            "PUNCH:7421-K7M-Q2X?server=wss://example.com",
            "PUNCH:PUNCH:7421-K7M-Q2X",
            "https://example.com/PUNCH:7421-K7M-Q2X",
            "PUNCH:7421-K0M-Q2X",
            "PUNCH:7421-K7M-é2",
        ] {
            assert!(PairingCode::from_qr(bad).is_err(), "accepted {bad:?}");
        }
    }

    #[test]
    fn generated_secrets_are_varied_and_round_trip() {
        let mut seen = HashSet::new();
        let mut symbols = HashSet::new();
        for _ in 0..2000 {
            let code = PairingCode::generate("7421").unwrap();
            let parsed = PairingCode::parse(&code.reveal()).unwrap();
            assert_eq!(parsed.secret(), code.secret());
            symbols.extend(code.secret().bytes());
            seen.insert(code.secret().to_string());
        }
        assert!(seen.len() >= 1995);
        assert_eq!(symbols.len(), ALPHABET.len());
    }

    #[test]
    fn debug_output_hides_the_secret() {
        let code = PairingCode::parse("7421-K7M-Q2X").unwrap();
        assert_eq!(format!("{code:?}"), "PairingCode(7421-***-***)");
    }
}
