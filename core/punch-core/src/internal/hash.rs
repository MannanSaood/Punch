//! The checksum of files: SHA-512.
//!
//! A file is cut into parts that are hashed on their own, because they arrive in
//! any order. Its checksum is the SHA-512 of its size, the size of a part and the
//! checksums of all parts. So two different files with the same checksum would
//! need two different inputs with the same SHA-512.

use data_encoding::HEXLOWER;
use sha2::{Digest, Sha512};

pub(crate) type Hash = [u8; 64];
/// Of a checksum as text.
pub(crate) const LENGTH: usize = 2 * size_of::<Hash>();

/// Of something short that is not a file.
pub(crate) fn of(bytes: &[u8]) -> String {
    text(&Sha512::digest(bytes).into())
}

pub(crate) fn text(hash: &Hash) -> String {
    HEXLOWER.encode(hash)
}

pub(crate) fn read(text: &str) -> Option<Hash> {
    HEXLOWER.decode(text.as_bytes()).ok()?.try_into().ok()
}

/// The checksum of one part of a file, while it is read or arrives.
#[derive(Clone, Default)]
pub(crate) struct Part(Sha512);

impl Part {
    pub fn update(&mut self, bytes: &[u8]) {
        self.0.update(bytes);
    }

    pub fn finish(&self) -> Hash {
        self.0.clone().finalize().into()
    }
}

/// The checksum of a whole file from those of all its parts, in order.
pub(crate) fn whole(parts: &[Hash], part_size: u64, total: u64) -> Hash {
    let mut hasher = Sha512::new();
    hasher.update(b"punch file 1\0");
    hasher.update(part_size.to_be_bytes());
    hasher.update(total.to_be_bytes());
    for part in parts {
        hasher.update(part);
    }
    hasher.finalize().into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(bytes: &[u8]) -> Hash {
        let mut part = Part::default();
        // In pieces, as they arrive.
        bytes.chunks(3).for_each(|piece| part.update(piece));
        part.finish()
    }

    #[test]
    fn every_part_its_place_and_all_sizes_count() {
        let (a, b) = (part(b"first part"), part(b"second"));
        let right = whole(&[a, b], 10, 16);
        assert_eq!(right, whole(&[a, b], 10, 16));
        for wrong in [
            whole(&[b, a], 10, 16),
            whole(&[a], 10, 16),
            whole(&[a, b, b], 10, 16),
            whole(&[a, b], 11, 16),
            whole(&[a, b], 10, 17),
            whole(&[part(b"First part"), b], 10, 16),
        ] {
            assert_ne!(right, wrong);
        }
    }

    #[test]
    fn a_part_has_the_usual_sha_512() {
        // The example in FIPS 180.
        let abc = "ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a\
                   2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f";
        assert_eq!((text(&part(b"abc")), of(b"abc")), (abc.into(), abc.into()));
        assert_eq!(read(abc), Some(part(b"abc")));
        assert_eq!(read("dd"), None);
    }
}
