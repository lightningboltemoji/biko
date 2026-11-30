//! The v1 envelope (spec/envelope.md §3).

use super::Key32;
use super::pad;
use crate::Error;
use chacha20poly1305::aead::{AeadInPlace, KeyInit};
use chacha20poly1305::{Tag, XChaCha20Poly1305, XNonce};
use rand_core::{CryptoRng, RngCore};

pub const VERSION: u8 = 0x01;
pub const HEADER: usize = 1 + 4 + 24;
pub const TAG: usize = 16;
pub const OVERHEAD: usize = HEADER + TAG;

/// How a payload is padded before sealing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Padding {
    /// Log entries and device labels: fixed buckets up to 64 KiB.
    Entry,
    /// Snapshots and chunks: Padmé with a 1 KiB floor.
    Blob,
    /// Only the length prefix (fixed-size secrets, the local cache).
    None,
}

pub fn seal(
    key: &Key32,
    epoch: u32,
    ad: &[u8],
    payload: &[u8],
    padding: Padding,
    rng: &mut (impl RngCore + CryptoRng),
) -> Result<Vec<u8>, Error> {
    let padded_len = match padding {
        Padding::Entry => pad::entry_padded_len(payload.len()).ok_or(Error::TooLarge)?,
        Padding::Blob => pad::blob_padded_len(payload.len()),
        Padding::None => 4 + payload.len(),
    };
    let len = u32::try_from(payload.len()).map_err(|_| Error::TooLarge)?;

    let mut out = Vec::with_capacity(HEADER + padded_len + TAG);
    out.push(VERSION);
    out.extend_from_slice(&epoch.to_be_bytes());
    let mut nonce = [0u8; 24];
    rng.fill_bytes(&mut nonce);
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(payload);
    out.resize(HEADER + padded_len, 0);

    let cipher = XChaCha20Poly1305::new(key.expose().into());
    let aead_ad = header_ad(&out[..5], ad);
    let tag = cipher
        .encrypt_in_place_detached(XNonce::from_slice(&nonce), &aead_ad, &mut out[HEADER..])
        .map_err(|_| Error::Crypto)?;
    out.extend_from_slice(&tag);
    Ok(out)
}

/// The AEAD's associated data: the version and epoch bytes, then the kind's.
/// So the whole header is authenticated whatever the kind.
fn header_ad(header: &[u8], ad: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(5 + ad.len());
    v.extend_from_slice(header);
    v.extend_from_slice(ad);
    v
}

/// The epoch in a sealed object's header, read before choosing a key.
pub fn sealed_epoch(sealed: &[u8]) -> Result<u32, Error> {
    if sealed.len() < OVERHEAD + 4 || sealed[0] != VERSION {
        return Err(Error::Malformed);
    }
    Ok(u32::from_be_bytes(sealed[1..5].try_into().unwrap()))
}

/// Opens a sealed object and returns its payload. Fails on a wrong key, wrong
/// associated data, a tampered byte, or non-zero padding.
pub fn open(key: &Key32, ad: &[u8], sealed: &[u8]) -> Result<Vec<u8>, Error> {
    sealed_epoch(sealed)?;
    let nonce = XNonce::from_slice(&sealed[5..HEADER]);
    let body_end = sealed.len() - TAG;
    let tag = Tag::from_slice(&sealed[body_end..]);
    let mut buf = sealed[HEADER..body_end].to_vec();
    let cipher = XChaCha20Poly1305::new(key.expose().into());
    let aead_ad = header_ad(&sealed[..5], ad);
    cipher.decrypt_in_place_detached(nonce, &aead_ad, &mut buf, tag).map_err(|_| Error::Crypto)?;

    let len = u32::from_be_bytes(buf[..4].try_into().unwrap()) as usize;
    if 4 + len > buf.len() || buf[4 + len..].iter().any(|&b| b != 0) {
        return Err(Error::Malformed);
    }
    buf.truncate(4 + len);
    buf.drain(..4);
    Ok(buf)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::SeedableRng;
    use rand::rngs::StdRng;

    #[test]
    fn roundtrip_and_sizes() {
        let mut rng = StdRng::seed_from_u64(1);
        let key = Key32::random(&mut rng);
        for (payload_len, padding, sealed_len) in [
            (0, Padding::Entry, 256),
            (207, Padding::Entry, 256),
            (208, Padding::Entry, 1024),
            (10, Padding::Blob, 1024),
            (32, Padding::None, 81),
        ] {
            let payload = vec![7u8; payload_len];
            let s = seal(&key, 3, b"ad", &payload, padding, &mut rng).unwrap();
            assert_eq!(s.len(), sealed_len);
            assert_eq!(sealed_epoch(&s).unwrap(), 3);
            assert_eq!(open(&key, b"ad", &s).unwrap(), payload);
        }
    }

    #[test]
    fn rejects_tampering() {
        let mut rng = StdRng::seed_from_u64(2);
        let key = Key32::random(&mut rng);
        let s = seal(&key, 0, b"ad", b"hello", Padding::Entry, &mut rng).unwrap();
        assert!(open(&key, b"other", &s).is_err());
        assert!(open(&Key32::random(&mut rng), b"ad", &s).is_err());
        for i in [0, 1, 6, 40, s.len() - 1] {
            let mut t = s.clone();
            t[i] ^= 1;
            assert!(open(&key, b"ad", &t).is_err(), "byte {i}");
        }
        assert!(open(&key, b"ad", &s[..20]).is_err());
    }

    #[test]
    fn too_large_entry() {
        let mut rng = StdRng::seed_from_u64(3);
        let key = Key32::random(&mut rng);
        let big = vec![0u8; pad::MAX_ENTRY_PAYLOAD + 1];
        assert!(matches!(seal(&key, 0, b"", &big, Padding::Entry, &mut rng), Err(Error::TooLarge)));
        let max = vec![0u8; pad::MAX_ENTRY_PAYLOAD];
        assert_eq!(seal(&key, 0, b"", &max, Padding::Entry, &mut rng).unwrap().len(), 65536);
    }
}
