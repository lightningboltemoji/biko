//! Sealing a space key to a member's X25519 key (spec/envelope.md §8.4).

use super::Key32;
use crate::Error;
use crate::ids::SpaceId;
use hpke::aead::ChaCha20Poly1305;
use hpke::kdf::HkdfSha256;
use hpke::kem::X25519HkdfSha256;
use hpke::{Deserializable, Kem as _, OpModeR, OpModeS, Serializable};
use rand_core::{CryptoRng, RngCore};

type Kem = X25519HkdfSha256;

pub const SEALED_LEN: usize = 32 + 32 + 16;

fn info(space: &SpaceId, epoch: u32) -> Vec<u8> {
    let mut v = b"biko/v1/space-key".to_vec();
    v.extend_from_slice(&space.0);
    v.extend_from_slice(&epoch.to_be_bytes());
    v
}

/// The X25519 public key for a 32-byte secret (HPKE clamps it).
pub fn x25519_public(secret: &[u8; 32]) -> Result<[u8; 32], Error> {
    let sk = <Kem as hpke::Kem>::PrivateKey::from_bytes(secret).map_err(|_| Error::Crypto)?;
    let pk = Kem::sk_to_pk(&sk);
    Ok(pk.to_bytes().into())
}

pub fn seal_space_key(
    recipient_x25519: &[u8; 32],
    space: &SpaceId,
    epoch: u32,
    space_key: &Key32,
    rng: &mut (impl RngCore + CryptoRng),
) -> Result<Vec<u8>, Error> {
    let pk =
        <Kem as hpke::Kem>::PublicKey::from_bytes(recipient_x25519).map_err(|_| Error::Crypto)?;
    let (enc, ct) = hpke::single_shot_seal::<ChaCha20Poly1305, HkdfSha256, Kem, _>(
        &OpModeS::Base,
        &pk,
        &info(space, epoch),
        space_key.expose(),
        &[],
        rng,
    )
    .map_err(|_| Error::Crypto)?;
    let mut out = enc.to_bytes().to_vec();
    out.extend_from_slice(&ct);
    Ok(out)
}

pub fn open_space_key(
    x25519_secret: &[u8; 32],
    space: &SpaceId,
    epoch: u32,
    sealed: &[u8],
) -> Result<Key32, Error> {
    if sealed.len() != SEALED_LEN {
        return Err(Error::Malformed);
    }
    let sk =
        <Kem as hpke::Kem>::PrivateKey::from_bytes(x25519_secret).map_err(|_| Error::Crypto)?;
    let enc =
        <Kem as hpke::Kem>::EncappedKey::from_bytes(&sealed[..32]).map_err(|_| Error::Malformed)?;
    let pt = hpke::single_shot_open::<ChaCha20Poly1305, HkdfSha256, Kem>(
        &OpModeR::Base,
        &sk,
        &enc,
        &info(space, epoch),
        &sealed[32..],
        &[],
    )
    .map_err(|_| Error::Crypto)?;
    Key32::from_slice(&pt).ok_or(Error::Malformed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::SeedableRng;
    use rand::rngs::StdRng;

    #[test]
    fn seal_open_and_binding() {
        let mut rng = StdRng::seed_from_u64(9);
        let secret = [3u8; 32];
        let public = x25519_public(&secret).unwrap();
        let space = SpaceId([1; 16]);
        let key = Key32::random(&mut rng);
        let sealed = seal_space_key(&public, &space, 2, &key, &mut rng).unwrap();
        assert_eq!(sealed.len(), SEALED_LEN);
        assert_eq!(open_space_key(&secret, &space, 2, &sealed).unwrap(), key);
        // Bound to the space and the epoch.
        assert!(open_space_key(&secret, &space, 3, &sealed).is_err());
        assert!(open_space_key(&secret, &SpaceId([2; 16]), 2, &sealed).is_err());
        assert!(open_space_key(&[4u8; 32], &space, 2, &sealed).is_err());
    }
}
