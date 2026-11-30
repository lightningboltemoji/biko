//! Content-addressed blobs in the data folder (PLAN §10.2, §11.1).

use crate::auth::effective_quota;
use crate::spaces::{require_writer, role_in};
use crate::state::{ApiError, ApiResult, Auth, State, now_ms, parse_id};
use axum::Json;
use axum::body::{Body, Bytes};
use axum::extract::{Path, State as S};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use biko_core::ids::{BlobId, SpaceId};
use biko_core::protocol::*;
use sqlx::Row;
use std::path::PathBuf;

/// `blobs/<space>/<first two hex chars>/<blob>`
pub fn blob_path(st: &State, space: &SpaceId, id: &BlobId) -> PathBuf {
    let hex = id.to_hex();
    st.blob_dir().join(space.to_hex()).join(&hex[..2]).join(hex)
}

pub async fn missing(
    S(st): S<State>,
    auth: Auth,
    Path(space): Path<String>,
    Json(req): Json<BlobsMissingReq>,
) -> ApiResult<Json<BlobsMissingResp>> {
    let space: SpaceId = parse_id(&space)?;
    role_in(&st, &space, &auth.account).await?;
    if req.ids.len() > 1000 {
        return Err(ApiError::bad("Ask about at most 1000 blobs at once."));
    }
    let mut out = Vec::new();
    for id in req.ids {
        let have = sqlx::query("select 1 from blobs where space_id = ? and id = ?")
            .bind(space.0.to_vec())
            .bind(id.0.to_vec())
            .fetch_optional(&st.db)
            .await?;
        if have.is_none() {
            out.push(id);
        }
    }
    Ok(Json(BlobsMissingResp { missing: out }))
}

pub async fn put(
    S(st): S<State>,
    auth: Auth,
    Path((space, id)): Path<(String, String)>,
    body: Body,
) -> ApiResult<StatusCode> {
    let space: SpaceId = parse_id(&space)?;
    let id: BlobId = parse_id(&id)?;
    require_writer(&st, &space, &auth.account).await?;
    let bytes: Bytes = axum::body::to_bytes(body, limits::MAX_BLOB_SEALED)
        .await
        .map_err(|_| ApiError::new(ErrorCode::TooLarge, "Blob too large."))?;
    if BlobId::of(&bytes) != id {
        return Err(ApiError::new(ErrorCode::HashMismatch, "The bytes don't match the blob ID."));
    }
    let _w = st.write.lock().await;
    let exists = sqlx::query("select 1 from blobs where space_id = ? and id = ?")
        .bind(space.0.to_vec())
        .bind(id.0.to_vec())
        .fetch_optional(&st.db)
        .await?;
    if exists.is_some() {
        return Ok(StatusCode::NO_CONTENT);
    }
    let owner = sqlx::query("select a.id, a.used_bytes, a.quota_bytes from spaces s join accounts a on a.id = s.owner_id where s.id = ?")
        .bind(space.0.to_vec())
        .fetch_one(&st.db)
        .await?;
    let used: i64 = owner.get("used_bytes");
    if effective_quota(&st, owner.get("quota_bytes"))
        .is_some_and(|q| used as u64 + bytes.len() as u64 > q)
    {
        return Err(ApiError::new(ErrorCode::QuotaExceeded, "Storage quota exceeded."));
    }
    let path = blob_path(&st, &space, &id);
    tokio::fs::create_dir_all(path.parent().unwrap()).await?;
    let tmp = path.with_extension("tmp");
    tokio::fs::write(&tmp, &bytes).await?;
    tokio::fs::rename(&tmp, &path).await?;
    let mut tx = st.db.begin().await?;
    sqlx::query("insert into blobs (space_id, id, size, created_at) values (?, ?, ?, ?)")
        .bind(space.0.to_vec())
        .bind(id.0.to_vec())
        .bind(bytes.len() as i64)
        .bind(now_ms())
        .execute(&mut *tx)
        .await?;
    sqlx::query("update accounts set used_bytes = used_bytes + ? where id = ?")
        .bind(bytes.len() as i64)
        .bind(owner.get::<Vec<u8>, _>("id"))
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn get(
    S(st): S<State>,
    auth: Auth,
    Path((space, id)): Path<(String, String)>,
) -> ApiResult<Response> {
    let space: SpaceId = parse_id(&space)?;
    let id: BlobId = parse_id(&id)?;
    role_in(&st, &space, &auth.account).await?;
    let known = sqlx::query("select 1 from blobs where space_id = ? and id = ?")
        .bind(space.0.to_vec())
        .bind(id.0.to_vec())
        .fetch_optional(&st.db)
        .await?;
    if known.is_none() {
        return Err(ApiError::not_found());
    }
    let bytes =
        tokio::fs::read(blob_path(&st, &space, &id)).await.map_err(|_| ApiError::not_found())?;
    Ok((
        [
            (header::CONTENT_TYPE, "application/octet-stream"),
            (header::CACHE_CONTROL, "private, max-age=31536000, immutable"),
        ],
        bytes,
    )
        .into_response())
}

/// Client-driven cleanup (§8.6). Refuses a blob a checkpoint still points to.
pub async fn delete(
    S(st): S<State>,
    auth: Auth,
    Path((space, id)): Path<(String, String)>,
) -> ApiResult<StatusCode> {
    let space: SpaceId = parse_id(&space)?;
    let id: BlobId = parse_id(&id)?;
    require_writer(&st, &space, &auth.account).await?;
    let _w = st.write.lock().await;
    let live = sqlx::query("select 1 from logs where space_id = ? and checkpoint_blob = ?")
        .bind(space.0.to_vec())
        .bind(id.0.to_vec())
        .fetch_optional(&st.db)
        .await?;
    if live.is_some() {
        return Err(ApiError::new(ErrorCode::Conflict, "A checkpoint still uses this blob."));
    }
    let mut tx = st.db.begin().await?;
    let r = sqlx::query("delete from blobs where space_id = ? and id = ? returning size")
        .bind(space.0.to_vec())
        .bind(id.0.to_vec())
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(ApiError::not_found)?;
    let size: i64 = r.get("size");
    sqlx::query("update accounts set used_bytes = max(0, used_bytes - ?) where id = (select owner_id from spaces where id = ?)")
        .bind(size)
        .bind(space.0.to_vec())
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    let _ = tokio::fs::remove_file(blob_path(&st, &space, &id)).await;
    Ok(StatusCode::NO_CONTENT)
}
