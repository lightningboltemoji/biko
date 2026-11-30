//! Logs: changes, entries, appends and checkpoints (PLAN §8, §11.1).

use crate::auth::effective_quota;
use crate::hub::ConnId;
use crate::spaces::{require_writer, role_in};
use crate::state::{ApiError, ApiResult, Auth, State, now_ms, parse_id};
use axum::Json;
use axum::extract::{Path, Query, State as S};
use axum::http::StatusCode;
use biko_core::crypto::identity::{KeyBundle, entry_hash, verify_entry};
use biko_core::crypto::pad::ENTRY_BUCKETS;
use biko_core::ids::{AccountId, BlobId, ClientEntryId, LogId, SpaceId};
use biko_core::protocol::*;
use serde::Deserialize;
use sqlx::Row;

/// One entry to append: its idempotency key, sealed bytes and signature.
pub struct Append {
    pub client_id: ClientEntryId,
    pub sealed: Vec<u8>,
    pub sig: Vec<u8>,
}

/// The uploader's Ed25519 key, from their key bundle.
async fn signing_key(st: &State, account: &AccountId) -> ApiResult<[u8; 32]> {
    let kb: Vec<u8> = sqlx::query("select key_bundle from accounts where id = ?")
        .bind(account.0.to_vec())
        .fetch_optional(&st.db)
        .await?
        .ok_or_else(ApiError::unauthorized)?
        .get("key_bundle");
    let kb = KeyBundle::from_bytes(&kb)
        .map_err(|_| ApiError::new(ErrorCode::Internal, "Unreadable key bundle."))?;
    Ok(kb.ed25519_public)
}

/// Appends entries to a log, creating it on first append. Repeats of a
/// `client_id` return the original seq. New entries go live to subscribers.
/// Each must be signed by the uploader (spec/envelope.md §8.6); clients check
/// that again themselves, so this only turns away broken or forged uploads
/// early.
pub async fn append(
    st: &State,
    account: &AccountId,
    space: &SpaceId,
    log: &LogId,
    entries: &[Append],
    author_conn: Option<ConnId>,
) -> ApiResult<Vec<u64>> {
    if entries.is_empty() || entries.len() > limits::MAX_APPEND_BATCH {
        return Err(ApiError::bad("Send 1–100 entries."));
    }
    // Padding is checked here too, so a careless client can't leak exact sizes.
    if entries.iter().any(|e| !ENTRY_BUCKETS.contains(&e.sealed.len())) {
        return Err(ApiError::new(ErrorCode::TooLarge, "Entries must be padded to a bucket."));
    }
    require_writer(st, space, account).await?;
    let key = signing_key(st, account).await?;
    if !entries
        .iter()
        .all(|e| verify_entry(&key, space, log, account, &entry_hash(&e.sealed), &e.sig))
    {
        return Err(ApiError::new(
            ErrorCode::BadSignature,
            "An entry isn't signed by this account.",
        ));
    }
    let _w = st.write.lock().await;
    let mut tx = st.db.begin().await?;
    let owner = sqlx::query("select a.id, a.used_bytes, a.quota_bytes from spaces s join accounts a on a.id = s.owner_id where s.id = ?")
        .bind(space.0.to_vec())
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(ApiError::not_found)?;
    let owner_id: Vec<u8> = owner.get("id");
    let used: i64 = owner.get("used_bytes");
    let quota = effective_quota(st, owner.get("quota_bytes"));
    let now = now_ms();
    let mut seqs = Vec::with_capacity(entries.len());
    let mut fresh = Vec::new();
    let mut added: i64 = 0;
    for Append { client_id, sealed, sig } in entries {
        let existing = sqlx::query(
            "select seq from entries where space_id = ? and log_id = ? and client_id = ?",
        )
        .bind(space.0.to_vec())
        .bind(log.0.to_vec())
        .bind(client_id.0.to_vec())
        .fetch_optional(&mut *tx)
        .await?;
        if let Some(r) = existing {
            seqs.push(r.get::<i64, _>("seq") as u64);
            continue;
        }
        let cursor: i64 =
            sqlx::query("update spaces set cursor = cursor + 1 where id = ? returning cursor")
                .bind(space.0.to_vec())
                .fetch_one(&mut *tx)
                .await?
                .get("cursor");
        let len = sealed.len() as i64;
        let seq: i64 = sqlx::query(
            "insert into logs (space_id, id, head_seq, changed_cursor, bytes) values (?, ?, 1, ?, ?) \
             on conflict(space_id, id) do update set head_seq = head_seq + 1, \
             changed_cursor = excluded.changed_cursor, bytes = bytes + excluded.bytes returning head_seq",
        )
        .bind(space.0.to_vec())
        .bind(log.0.to_vec())
        .bind(cursor)
        .bind(len)
        .fetch_one(&mut *tx)
        .await?
        .get("head_seq");
        sqlx::query(
            "insert into entries (space_id, log_id, seq, client_id, account_id, sealed, sig, created_at) values (?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(space.0.to_vec())
        .bind(log.0.to_vec())
        .bind(seq)
        .bind(client_id.0.to_vec())
        .bind(account.0.to_vec())
        .bind(sealed)
        .bind(sig)
        .bind(now)
        .execute(&mut *tx)
        .await?;
        added += len;
        seqs.push(seq as u64);
        fresh.push((seq as u64, sealed.clone(), sig.clone()));
    }
    if added > 0 {
        if quota.is_some_and(|q| (used + added) as u64 > q) {
            return Err(ApiError::new(ErrorCode::QuotaExceeded, "Storage quota exceeded."));
        }
        sqlx::query("update accounts set used_bytes = used_bytes + ? where id = ?")
            .bind(added)
            .bind(&owner_id)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    for (seq, sealed, sig) in fresh {
        let msg =
            ServerMsg::Entry { space_id: *space, log_id: *log, seq, sealed, author: *account, sig };
        st.hub.broadcast(space, &msg, author_conn);
    }
    Ok(seqs)
}

pub async fn post_entries(
    S(st): S<State>,
    auth: Auth,
    Path((space, log)): Path<(String, String)>,
    Json(req): Json<AppendReq>,
) -> ApiResult<Json<AppendResp>> {
    let space: SpaceId = parse_id(&space)?;
    let log: LogId = parse_id(&log)?;
    let entries: Vec<_> = req
        .entries
        .into_iter()
        .map(|e| Append { client_id: e.client_id, sealed: e.sealed, sig: e.sig })
        .collect();
    let seqs = append(&st, &auth.account, &space, &log, &entries, None).await?;
    Ok(Json(AppendResp { seqs }))
}

#[derive(Deserialize)]
pub struct CursorQ {
    #[serde(default)]
    cursor: u64,
}

pub async fn changes(
    S(st): S<State>,
    auth: Auth,
    Path(space): Path<String>,
    Query(q): Query<CursorQ>,
) -> ApiResult<Json<ChangesResp>> {
    let space: SpaceId = parse_id(&space)?;
    role_in(&st, &space, &auth.account).await?;
    // One read transaction, so the cursor and the logs agree.
    let mut tx = st.db.begin().await?;
    let cursor: i64 = sqlx::query("select cursor from spaces where id = ?")
        .bind(space.0.to_vec())
        .fetch_one(&mut *tx)
        .await?
        .get("cursor");
    let rows = sqlx::query(
        "select id, head_seq, checkpoint_seq, checkpoint_blob from logs where space_id = ? and changed_cursor > ?",
    )
    .bind(space.0.to_vec())
    .bind(q.cursor as i64)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    let logs =
        rows.into_iter()
            .filter_map(|r| {
                let checkpoint = match (
                    r.get::<Option<i64>, _>("checkpoint_seq"),
                    r.get::<Option<Vec<u8>>, _>("checkpoint_blob"),
                ) {
                    (Some(seq), Some(b)) => BlobId::from_slice(&b)
                        .map(|blob_id| Checkpoint { seq: seq as u64, blob_id }),
                    _ => None,
                };
                Some(LogHead {
                    id: LogId::from_slice(&r.get::<Vec<u8>, _>("id"))?,
                    head_seq: r.get::<i64, _>("head_seq") as u64,
                    checkpoint,
                })
            })
            .collect();
    Ok(Json(ChangesResp { cursor: cursor as u64, logs }))
}

#[derive(Deserialize)]
pub struct EntriesQ {
    #[serde(default)]
    after: u64,
    limit: Option<usize>,
}

pub async fn get_entries(
    S(st): S<State>,
    auth: Auth,
    Path((space, log)): Path<(String, String)>,
    Query(q): Query<EntriesQ>,
) -> ApiResult<Json<EntriesResp>> {
    let space: SpaceId = parse_id(&space)?;
    let log: LogId = parse_id(&log)?;
    role_in(&st, &space, &auth.account).await?;
    let limit = q.limit.unwrap_or(limits::ENTRIES_PAGE).clamp(1, limits::ENTRIES_PAGE);
    let mut tx = st.db.begin().await?;
    let head: i64 = sqlx::query("select head_seq from logs where space_id = ? and id = ?")
        .bind(space.0.to_vec())
        .bind(log.0.to_vec())
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(ApiError::not_found)?
        .get("head_seq");
    let rows = sqlx::query("select seq, sealed, account_id, sig from entries where space_id = ? and log_id = ? and seq > ? order by seq limit ?")
        .bind(space.0.to_vec())
        .bind(log.0.to_vec())
        .bind(q.after as i64)
        .bind(limit as i64)
        .fetch_all(&mut *tx)
        .await?;
    tx.commit().await?;
    let entries = rows
        .into_iter()
        .map(|r| SealedEntry {
            seq: r.get::<i64, _>("seq") as u64,
            sealed: r.get("sealed"),
            author: AccountId::from_slice(&r.get::<Vec<u8>, _>("account_id")).unwrap_or_default(),
            sig: r.get::<Option<Vec<u8>>, _>("sig").unwrap_or_default(),
        })
        .collect();
    Ok(Json(EntriesResp { head_seq: head as u64, entries }))
}

/// Accepts a checkpoint at or beyond the current one (§8.4).
pub async fn put_checkpoint(
    S(st): S<State>,
    auth: Auth,
    Path((space, log)): Path<(String, String)>,
    Json(c): Json<Checkpoint>,
) -> ApiResult<StatusCode> {
    let space: SpaceId = parse_id(&space)?;
    let log: LogId = parse_id(&log)?;
    require_writer(&st, &space, &auth.account).await?;
    let _w = st.write.lock().await;
    let r = sqlx::query("select head_seq, checkpoint_seq from logs where space_id = ? and id = ?")
        .bind(space.0.to_vec())
        .bind(log.0.to_vec())
        .fetch_optional(&st.db)
        .await?
        .ok_or_else(ApiError::not_found)?;
    let head: i64 = r.get("head_seq");
    let current: Option<i64> = r.get("checkpoint_seq");
    if c.seq as i64 > head || c.seq == 0 {
        return Err(ApiError::bad("Checkpoint beyond the log."));
    }
    if current.is_some_and(|cur| (c.seq as i64) < cur) {
        return Err(ApiError::new(ErrorCode::CheckpointStale, "A later checkpoint exists."));
    }
    let blob = sqlx::query("select 1 from blobs where space_id = ? and id = ?")
        .bind(space.0.to_vec())
        .bind(c.blob_id.0.to_vec())
        .fetch_optional(&st.db)
        .await?;
    if blob.is_none() {
        return Err(ApiError::bad("Upload the snapshot blob first."));
    }
    sqlx::query(
        "update logs set checkpoint_seq = ?, checkpoint_blob = ? where space_id = ? and id = ?",
    )
    .bind(c.seq as i64)
    .bind(c.blob_id.0.to_vec())
    .bind(space.0.to_vec())
    .bind(log.0.to_vec())
    .execute(&st.db)
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Purges a log and its entries.
pub async fn delete_log(
    S(st): S<State>,
    auth: Auth,
    Path((space, log)): Path<(String, String)>,
) -> ApiResult<StatusCode> {
    let space: SpaceId = parse_id(&space)?;
    let log: LogId = parse_id(&log)?;
    require_writer(&st, &space, &auth.account).await?;
    let _w = st.write.lock().await;
    let mut tx = st.db.begin().await?;
    let r = sqlx::query("delete from logs where space_id = ? and id = ? returning bytes")
        .bind(space.0.to_vec())
        .bind(log.0.to_vec())
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(ApiError::not_found)?;
    let bytes: i64 = r.get("bytes");
    sqlx::query("update accounts set used_bytes = max(0, used_bytes - ?) where id = (select owner_id from spaces where id = ?)")
        .bind(bytes)
        .bind(space.0.to_vec())
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
