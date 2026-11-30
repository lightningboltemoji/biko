//! The on-device cache: record types, key names, and sealing under the cache key.
//!
//! Everything under `a/<account>/` is loaded at unlock. Downloaded blobs live
//! under `b/<account>/` and are read on demand.

use crate::Error;
use crate::crypto::envelope::{Padding, open, seal};
use crate::crypto::{Key32, ad};
use crate::ids::{AccountId, AttachmentId, BlobId, ClientEntryId, LogId, SessionId, SpaceId};
use crate::protocol::{Checkpoint, Role};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

pub fn account_prefix(a: &AccountId) -> String {
    format!("a/{a}/")
}

pub fn blob_prefix(a: &AccountId) -> String {
    format!("b/{a}/")
}

pub fn account_key(a: &AccountId) -> String {
    format!("a/{a}/account")
}

pub fn space_key(a: &AccountId, s: &SpaceId) -> String {
    format!("a/{a}/space/{s}")
}

pub fn log_key(a: &AccountId, s: &SpaceId, l: &LogId) -> String {
    format!("a/{a}/log/{s}/{l}")
}

pub fn outbox_key(a: &AccountId, s: &SpaceId, l: &LogId, c: &ClientEntryId) -> String {
    format!("a/{a}/out/{s}/{l}/{c}")
}

pub fn upload_key(a: &AccountId, s: &SpaceId, att: &AttachmentId) -> String {
    format!("a/{a}/up/{s}/{att}")
}

pub fn blob_key(a: &AccountId, s: &SpaceId, b: &BlobId) -> String {
    format!("b/{a}/{s}/{b}")
}

pub fn space_prefix_keys(a: &AccountId, s: &SpaceId) -> Vec<String> {
    vec![
        format!("a/{a}/space/{s}"),
        format!("a/{a}/log/{s}/"),
        format!("a/{a}/out/{s}/"),
        format!("a/{a}/up/{s}/"),
        format!("b/{a}/{s}/"),
    ]
}

pub fn seal_record<T: Serialize>(cache: &Key32, a: &AccountId, key: &str, v: &T) -> Vec<u8> {
    let plain = postcard::to_allocvec(v).expect("records serialize");
    seal(cache, 0, &ad::cache(a, key), &plain, Padding::None, &mut rand_core::OsRng)
        .expect("sealing a record")
}

pub fn open_record<T: DeserializeOwned>(
    cache: &Key32,
    a: &AccountId,
    key: &str,
    sealed: &[u8],
) -> Result<T, Error> {
    let plain = open(cache, &ad::cache(a, key), sealed)?;
    postcard::from_bytes(&plain).map_err(|_| Error::Malformed)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AccountRecord {
    pub username: String,
    pub key_bundle: Vec<u8>,
    pub session_id: Option<SessionId>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SpaceRecord {
    pub role: Role,
    pub current_epoch: u32,
    pub keys: Vec<(u32, [u8; 32])>,
    pub cursor: u64,
    pub rollback: bool,
    /// Kept for the record format; spaces verify once per session regardless.
    pub verified: bool,
    /// Created here; the server hasn't confirmed it yet.
    pub creating: bool,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum LogKind {
    Index,
    Note,
    Settings,
}

/// One point in a log's history: an entry, who wrote it, when, and the CRDT
/// version it brought (encoded `VersionVector` of the update's end).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct HistoryPoint {
    pub seq: u64,
    pub at: i64,
    pub author: AccountId,
    pub end_vv: Vec<u8>,
    pub check: SigCheck,
}

/// Whether a history point's author signed it (spec/envelope.md §8.6).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum SigCheck {
    /// Signed by the author's pinned key (or written on this account).
    Verified,
    /// Unsigned, signed by someone else, or naming another author inside.
    Invalid,
    /// Signed, but the author's key isn't known here yet: checked again later.
    Pending { sig: Vec<u8>, hash: [u8; 32] },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LogRecord {
    pub kind: LogKind,
    pub last_seq: u64,
    pub checkpoint: Option<Checkpoint>,
    pub since_checkpoint: (u64, u64),
    /// History points known; entries before `history_from` came in a snapshot.
    pub history: Vec<HistoryPoint>,
    pub history_from: u64,
    /// Encoded `VersionVector`: everything up to here is in an entry.
    pub exported: Vec<u8>,
    pub snapshot: Vec<u8>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OutboxRecord {
    pub sealed: Vec<u8>,
    pub at: i64,
    pub end_vv: Vec<u8>,
    pub order: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct UploadRecord {
    pub manifest: crate::doc::index::Manifest,
    /// Sealed chunks not yet confirmed on the server.
    pub chunks: Vec<(BlobId, Vec<u8>)>,
}
