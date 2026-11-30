//! Sealing, padding, key derivation and key sealing (spec/envelope.md).

pub mod ad;
pub mod envelope;
pub mod hpke;
pub mod identity;
pub mod kdf;
pub mod pad;
pub mod secret_key;

pub use envelope::{Padding, open, seal, sealed_epoch};

use rand_core::{CryptoRng, RngCore};
use std::fmt;
use zeroize::{Zeroize, ZeroizeOnDrop};

/// A 256-bit symmetric key, wiped on drop.
#[derive(Clone, Zeroize, ZeroizeOnDrop, PartialEq, Eq)]
pub struct Key32(pub(crate) [u8; 32]);

impl Key32 {
    pub fn random(rng: &mut (impl RngCore + CryptoRng)) -> Key32 {
        let mut k = [0u8; 32];
        rng.fill_bytes(&mut k);
        Key32(k)
    }

    pub fn new_random() -> Key32 {
        Key32::random(&mut rand_core::OsRng)
    }

    pub fn from_bytes(b: [u8; 32]) -> Key32 {
        Key32(b)
    }

    pub fn from_slice(b: &[u8]) -> Option<Key32> {
        <[u8; 32]>::try_from(b).ok().map(Key32)
    }

    /// The raw key. Callers must not let it outlive the `Key32` unprotected.
    pub fn expose(&self) -> &[u8; 32] {
        &self.0
    }
}

impl fmt::Debug for Key32 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Key32(…)")
    }
}
