//! Plaintext payloads inside envelopes (spec/envelope.md §7–8).

use crate::Error;
use crate::crypto::envelope::{Padding, open, seal};
use crate::crypto::pad::CHUNK_PAYLOAD;
use crate::crypto::{Key32, ad};
use crate::ids::{AccountId, AttachmentId, BlobId, SpaceId};
use rand_core::{CryptoRng, RngCore};
use serde::{Deserialize, Serialize};

/// Where a chunked payload lives and how to open it.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ChunkRef {
    pub id: AttachmentId,
    pub key: [u8; 32],
    pub len: u64,
    pub chunks: Vec<BlobId>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct EntryPayload {
    pub v: u8,
    pub author: AccountId,
    pub at: i64,
    pub body: EntryBody,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum EntryBody {
    Update(Vec<u8>),
    Chunked(ChunkRef),
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct SnapshotPayload {
    pub v: u8,
    pub covered_seq: u64,
    pub body: SnapshotBody,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum SnapshotBody {
    Inline(Vec<u8>),
    Chunked(ChunkRef),
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct PresencePayload {
    pub v: u8,
    pub name: String,
    pub anchor: Vec<u8>,
    pub head: Vec<u8>,
}

pub fn encode<T: Serialize>(v: &T) -> Vec<u8> {
    postcard::to_allocvec(v).expect("payloads serialize")
}

pub fn decode<'a, T: Deserialize<'a>>(b: &'a [u8]) -> Result<T, Error> {
    postcard::from_bytes(b).map_err(|_| Error::Malformed)
}

/// One sealed chunk, ready to upload.
#[derive(Clone, Debug)]
pub struct SealedChunk {
    pub id: BlobId,
    pub bytes: Vec<u8>,
}

/// Splits `data` into sealed chunks under a fresh file key.
pub fn seal_chunks(
    space: &SpaceId,
    data: &[u8],
    rng: &mut (impl RngCore + CryptoRng),
) -> Result<(ChunkRef, Vec<SealedChunk>), Error> {
    let set = AttachmentId::random(rng);
    let key = Key32::random(rng);
    seal_chunks_with(space, set, &key, data, rng)
}

pub fn seal_chunks_with(
    space: &SpaceId,
    set: AttachmentId,
    key: &Key32,
    data: &[u8],
    rng: &mut (impl RngCore + CryptoRng),
) -> Result<(ChunkRef, Vec<SealedChunk>), Error> {
    let mut chunks = Vec::new();
    let pieces: Vec<&[u8]> =
        if data.is_empty() { vec![&[][..]] } else { data.chunks(CHUNK_PAYLOAD).collect() };
    for (i, piece) in pieces.into_iter().enumerate() {
        let bytes = seal(key, 0, &ad::chunk(space, &set, i as u32), piece, Padding::Blob, rng)?;
        chunks.push(SealedChunk { id: BlobId::of(&bytes), bytes });
    }
    let r = ChunkRef {
        id: set,
        key: *key.expose(),
        len: data.len() as u64,
        chunks: chunks.iter().map(|c| c.id).collect(),
    };
    Ok((r, chunks))
}

/// Verifies and opens one chunk of a set.
pub fn open_chunk(
    space: &SpaceId,
    r: &ChunkRef,
    index: usize,
    sealed: &[u8],
) -> Result<Vec<u8>, Error> {
    let expected = r.chunks.get(index).ok_or(Error::Malformed)?;
    if BlobId::of(sealed) != *expected {
        return Err(Error::Crypto);
    }
    open(&Key32::from_bytes(r.key), &ad::chunk(space, &r.id, index as u32), sealed)
}

/// Opens a whole set, given every chunk in order.
pub fn open_chunks(space: &SpaceId, r: &ChunkRef, sealed: &[Vec<u8>]) -> Result<Vec<u8>, Error> {
    if sealed.len() != r.chunks.len() {
        return Err(Error::Malformed);
    }
    // `len` comes from whoever wrote the reference: check it against what the
    // chunks can hold before trusting it with an allocation.
    if r.len > r.chunks.len() as u64 * CHUNK_PAYLOAD as u64 {
        return Err(Error::Malformed);
    }
    let mut out = Vec::with_capacity(r.len as usize);
    for (i, s) in sealed.iter().enumerate() {
        out.extend_from_slice(&open_chunk(space, r, i, s)?);
    }
    if out.len() as u64 != r.len {
        return Err(Error::Malformed);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::SeedableRng;
    use rand::rngs::StdRng;

    #[test]
    fn an_impossible_length_is_refused_not_allocated() {
        let mut rng = StdRng::seed_from_u64(6);
        let space = SpaceId::random(&mut rng);
        let (mut r, chunks) = seal_chunks(&space, b"small", &mut rng).unwrap();
        r.len = u64::MAX;
        let sealed: Vec<Vec<u8>> = chunks.into_iter().map(|c| c.bytes).collect();
        assert!(matches!(open_chunks(&space, &r, &sealed), Err(Error::Malformed)));
    }

    #[test]
    fn chunk_roundtrip() {
        let mut rng = StdRng::seed_from_u64(5);
        let space = SpaceId::random(&mut rng);
        let data: Vec<u8> = (0..(CHUNK_PAYLOAD * 2 + 17)).map(|i| (i % 251) as u8).collect();
        let (r, chunks) = seal_chunks(&space, &data, &mut rng).unwrap();
        assert_eq!(chunks.len(), 3);
        let sealed: Vec<_> = chunks.iter().map(|c| c.bytes.clone()).collect();
        assert_eq!(open_chunks(&space, &r, &sealed).unwrap(), data);

        // Swapping chunk order fails the hash check.
        let mut swapped = sealed.clone();
        swapped.swap(0, 1);
        assert!(open_chunks(&space, &r, &swapped).is_err());
        // Another space fails the associated data.
        assert!(open_chunks(&SpaceId::random(&mut rng), &r, &sealed).is_err());
    }

    #[test]
    fn empty_payload_is_one_chunk() {
        let mut rng = StdRng::seed_from_u64(6);
        let space = SpaceId::random(&mut rng);
        let (r, chunks) = seal_chunks(&space, &[], &mut rng).unwrap();
        assert_eq!(chunks.len(), 1);
        assert_eq!(open_chunks(&space, &r, &[chunks[0].bytes.clone()]).unwrap(), Vec::<u8>::new());
    }
}
