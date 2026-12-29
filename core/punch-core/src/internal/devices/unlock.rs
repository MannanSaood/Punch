//! Proof that a person is at the other device: a signature by a key that its
//! hardware only uses after a fingerprint, a face or the screen lock.

use p256::ecdsa::signature::Verifier;
use p256::ecdsa::{DerSignature, VerifyingKey};
use p256::pkcs8::DecodePublicKey;

const LABEL: &[u8] = b"punch unlock 1";
/// Longer ones are not P-256 keys or signatures.
const MAX_KEY: usize = 120;
const MAX_SIGNATURE: usize = 80;

/// What the hardware signs. `binding` belongs to one connection.
pub fn message(binding: &[u8; 32], challenge: &[u8; 32]) -> Vec<u8> {
    [LABEL, binding, challenge].concat()
}

/// `key` is a P-256 public key as SubjectPublicKeyInfo in DER, which is what
/// Android gives out.
pub fn check_key(key: &[u8]) -> anyhow::Result<()> {
    parse(key).map(drop)
}

fn parse(key: &[u8]) -> anyhow::Result<VerifyingKey> {
    anyhow::ensure!(key.len() <= MAX_KEY, "invalid unlock key");
    VerifyingKey::from_public_key_der(key).map_err(|_| anyhow::anyhow!("invalid unlock key"))
}

pub(crate) fn verify(key: &[u8], message: &[u8], signature: &[u8]) -> bool {
    let (Ok(key), true) = (parse(key), signature.len() <= MAX_SIGNATURE) else {
        return false;
    };
    DerSignature::from_bytes(signature).is_ok_and(|it| key.verify(message, &it).is_ok())
}

/// What an app has to supply for that. Called on the asking device.
pub trait UnlockKey: Send + Sync {
    /// The public key, made the first time. See [`check_key`] for its form.
    fn public_key(&self) -> anyhow::Result<Vec<u8>>;

    /// Ask the person to unlock, and sign `message` with ECDSA and SHA-256.
    /// `computer` is what they are unlocking it for. May block.
    fn sign(&self, message: &[u8], computer: &str) -> anyhow::Result<Vec<u8>>;
}

#[cfg(test)]
pub(crate) mod testing {
    use super::*;
    use p256::ecdsa::{signature::Signer, SigningKey};
    use p256::pkcs8::EncodePublicKey;

    pub struct Finger(SigningKey);

    impl Finger {
        pub fn new() -> Self {
            loop {
                if let Ok(key) = SigningKey::from_slice(&rand::random::<[u8; 32]>()) {
                    return Self(key);
                }
            }
        }
    }

    impl UnlockKey for Finger {
        fn public_key(&self) -> anyhow::Result<Vec<u8>> {
            Ok(self.0.verifying_key().to_public_key_der()?.to_vec())
        }

        fn sign(&self, message: &[u8], _computer: &str) -> anyhow::Result<Vec<u8>> {
            let signature: DerSignature = self.0.sign(message);
            Ok(signature.as_bytes().to_vec())
        }
    }

    #[test]
    fn only_the_right_key_message_and_signature_are_accepted() {
        let (finger, other) = (Finger::new(), Finger::new());
        let key = finger.public_key().unwrap();
        let signed = message(&[1; 32], &[2; 32]);
        let signature = finger.sign(&signed, "").unwrap();
        assert!(verify(&key, &signed, &signature));
        assert!(!verify(&other.public_key().unwrap(), &signed, &signature));
        assert!(!verify(&key, &message(&[1; 32], &[3; 32]), &signature));
        assert!(!verify(&key, &message(&[2; 32], &[2; 32]), &signature));
        for broken in [&signature[1..], &[], &[0; 200]] {
            assert!(!verify(&key, &signed, broken));
        }
        for broken in [&key[1..], &[][..], &[4; 65], &[0; 5000]] {
            assert!(check_key(broken).is_err());
        }
    }
}
