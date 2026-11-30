//! Associated data for every sealed kind (spec/envelope.md §6).

use super::envelope::VERSION;
use crate::ids::{AccountId, AttachmentId, LogId, SessionId, SpaceId};

pub fn account_key(account: &AccountId) -> Vec<u8> {
    cat(&[b"biko/v1/account-key", &account.0])
}

pub fn identity(account: &AccountId) -> Vec<u8> {
    cat(&[b"biko/v1/identity", &account.0])
}

/// A device's label names its session, so the server can't move one label
/// to another device.
pub fn device_label(account: &AccountId, session: &SessionId) -> Vec<u8> {
    cat(&[b"biko/v1/device-label", &account.0, &session.0])
}

pub fn entry(space: &SpaceId, log: &LogId, epoch: u32) -> Vec<u8> {
    cat(&[b"biko/v1/entry", &space.0, &log.0, &epoch.to_be_bytes(), &[VERSION]])
}

pub fn snapshot(space: &SpaceId, log: &LogId, covered_seq: u64, epoch: u32) -> Vec<u8> {
    cat(&[
        b"biko/v1/snapshot",
        &space.0,
        &log.0,
        &covered_seq.to_be_bytes(),
        &epoch.to_be_bytes(),
        &[VERSION],
    ])
}

pub fn chunk(space: &SpaceId, set: &AttachmentId, index: u32) -> Vec<u8> {
    cat(&[b"biko/v1/chunk", &space.0, &set.0, &index.to_be_bytes(), &[VERSION]])
}

pub fn presence(space: &SpaceId, log: &LogId, epoch: u32) -> Vec<u8> {
    cat(&[b"biko/v1/presence", &space.0, &log.0, &epoch.to_be_bytes(), &[VERSION]])
}

pub fn cache(account: &AccountId, storage_key: &str) -> Vec<u8> {
    cat(&[b"biko/v1/cache", &account.0, storage_key.as_bytes()])
}

fn cat(parts: &[&[u8]]) -> Vec<u8> {
    let mut v = Vec::with_capacity(parts.iter().map(|p| p.len()).sum());
    for p in parts {
        v.extend_from_slice(p);
    }
    v
}
