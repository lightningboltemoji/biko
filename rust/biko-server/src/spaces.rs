//! Spaces, members, roles and key epochs (PLAN §11.1).

use crate::state::{ApiError, ApiResult, Auth, State, now_ms, parse_id};
use axum::Json;
use axum::extract::{Path, State as S};
use axum::http::StatusCode;
use biko_core::crypto::hpke::SEALED_LEN;
use biko_core::crypto::identity::{KeyBundle, verify_keyring};
use biko_core::ids::{AccountId, SpaceId};
use biko_core::protocol::*;
use sqlx::Row;
use std::collections::HashSet;

/// The caller's role in a space; 404 for non-members, so IDs don't leak.
pub async fn role_in(st: &State, space: &SpaceId, account: &AccountId) -> ApiResult<Role> {
    let r = sqlx::query("select role from members where space_id = ? and account_id = ?")
        .bind(space.0.to_vec())
        .bind(account.0.to_vec())
        .fetch_optional(&st.db)
        .await?
        .ok_or_else(ApiError::not_found)?;
    Role::parse(r.get::<String, _>("role").as_str()).ok_or_else(ApiError::not_found)
}

pub async fn require_writer(st: &State, space: &SpaceId, account: &AccountId) -> ApiResult<()> {
    if role_in(st, space, account).await?.can_write() { Ok(()) } else { Err(ApiError::forbidden()) }
}

pub async fn require_owner(st: &State, space: &SpaceId, account: &AccountId) -> ApiResult<()> {
    if role_in(st, space, account).await? == Role::Owner {
        Ok(())
    } else {
        Err(ApiError::forbidden())
    }
}

pub async fn member_ids(st: &State, space: &SpaceId) -> ApiResult<Vec<AccountId>> {
    let rows = sqlx::query("select account_id from members where space_id = ?")
        .bind(space.0.to_vec())
        .fetch_all(&st.db)
        .await?;
    Ok(rows
        .into_iter()
        .filter_map(|r| AccountId::from_slice(&r.get::<Vec<u8>, _>("account_id")))
        .collect())
}

pub async fn list(S(st): S<State>, auth: Auth) -> ApiResult<Json<Vec<SpaceInfo>>> {
    let rows = sqlx::query(
        "select s.id, m.role, s.current_epoch, o.id as owner_id, o.username as owner_name, o.key_bundle as owner_kb \
         from members m join spaces s on s.id = m.space_id join accounts o on o.id = s.owner_id where m.account_id = ?",
    )
    .bind(auth.account.0.to_vec())
    .fetch_all(&st.db)
    .await?;
    let mut out = Vec::new();
    for r in rows {
        let Some(id) = SpaceId::from_slice(&r.get::<Vec<u8>, _>("id")) else { continue };
        let keyring = sqlx::query("select epoch, sealed, sig from keyring where space_id = ? and account_id = ? order by epoch")
            .bind(id.0.to_vec())
            .bind(auth.account.0.to_vec())
            .fetch_all(&st.db)
            .await?
            .into_iter()
            .map(|k| KeyringEntry {
                epoch: k.get::<i64, _>("epoch") as u32,
                sealed: k.get("sealed"),
                sig: k.get::<Option<Vec<u8>>, _>("sig").unwrap_or_default(),
            })
            .collect();
        let (x25519_public, ed25519_public) = keys_of(&r.get::<Vec<u8>, _>("owner_kb"));
        out.push(SpaceInfo {
            id,
            role: Role::parse(r.get::<String, _>("role").as_str()).unwrap_or(Role::Viewer),
            current_epoch: r.get::<i64, _>("current_epoch") as u32,
            owner: SpaceOwner {
                account_id: AccountId::from_slice(&r.get::<Vec<u8>, _>("owner_id"))
                    .unwrap_or_default(),
                username: r.get("owner_name"),
                x25519_public,
                ed25519_public,
            },
            keyring,
        });
    }
    Ok(Json(out))
}

pub async fn create(
    S(st): S<State>,
    auth: Auth,
    Json(req): Json<CreateSpaceReq>,
) -> ApiResult<StatusCode> {
    if req.sealed_key.len() != SEALED_LEN {
        return Err(ApiError::bad("Malformed sealed key."));
    }
    let key = owner_key(&st, &auth.account).await?;
    if !verify_keyring(&key, &req.id, 0, &auth.account, &req.sealed_key, &req.sig) {
        return Err(unsigned());
    }
    let _w = st.write.lock().await;
    let mut tx = st.db.begin().await?;
    let now = now_ms();
    let created = sqlx::query("insert into spaces (id, owner_id, created_at) values (?, ?, ?)")
        .bind(req.id.0.to_vec())
        .bind(auth.account.0.to_vec())
        .bind(now)
        .execute(&mut *tx)
        .await;
    if created.is_err() {
        return Err(ApiError::new(ErrorCode::Conflict, "That space already exists."));
    }
    sqlx::query(
        "insert into members (space_id, account_id, role, added_at) values (?, ?, 'owner', ?)",
    )
    .bind(req.id.0.to_vec())
    .bind(auth.account.0.to_vec())
    .bind(now)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "insert into keyring (space_id, account_id, epoch, sealed, sig) values (?, ?, 0, ?, ?)",
    )
    .bind(req.id.0.to_vec())
    .bind(auth.account.0.to_vec())
    .bind(&req.sealed_key)
    .bind(&req.sig)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(StatusCode::CREATED)
}

/// Deletes a space with every log and blob in it.
pub async fn delete(
    S(st): S<State>,
    auth: Auth,
    Path(space): Path<String>,
) -> ApiResult<StatusCode> {
    let space: SpaceId = parse_id(&space)?;
    require_owner(&st, &space, &auth.account).await?;
    let members = member_ids(&st, &space).await?;
    let _w = st.write.lock().await;
    delete_space_locked(&st, &space).await?;
    st.hub.drop_space(&space);
    for m in members {
        st.hub.spaces_changed(&m);
    }
    Ok(StatusCode::NO_CONTENT)
}

/// Removes a space's rows, files and charged bytes. Caller holds the write lock.
pub async fn delete_space_locked(st: &State, space: &SpaceId) -> ApiResult<()> {
    let mut tx = st.db.begin().await?;
    let owner: Option<Vec<u8>> = sqlx::query("select owner_id from spaces where id = ?")
        .bind(space.0.to_vec())
        .fetch_optional(&mut *tx)
        .await?
        .map(|r| r.get("owner_id"));
    let entries: i64 =
        sqlx::query("select coalesce(sum(bytes), 0) as b from logs where space_id = ?")
            .bind(space.0.to_vec())
            .fetch_one(&mut *tx)
            .await?
            .get("b");
    let blobs: i64 =
        sqlx::query("select coalesce(sum(size), 0) as b from blobs where space_id = ?")
            .bind(space.0.to_vec())
            .fetch_one(&mut *tx)
            .await?
            .get("b");
    sqlx::query("delete from spaces where id = ?").bind(space.0.to_vec()).execute(&mut *tx).await?;
    if let Some(owner) = owner {
        sqlx::query("update accounts set used_bytes = max(0, used_bytes - ?) where id = ?")
            .bind(entries + blobs)
            .bind(owner)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    let dir = st.blob_dir().join(space.to_hex());
    if dir.exists() {
        tokio::fs::remove_dir_all(&dir).await?;
    }
    Ok(())
}

/// The account's Ed25519 key, which signs the keyrings of spaces it owns.
async fn owner_key(st: &State, account: &AccountId) -> ApiResult<[u8; 32]> {
    let kb: Vec<u8> = sqlx::query("select key_bundle from accounts where id = ?")
        .bind(account.0.to_vec())
        .fetch_optional(&st.db)
        .await?
        .ok_or_else(ApiError::unauthorized)?
        .get("key_bundle");
    KeyBundle::from_bytes(&kb)
        .map(|k| k.ed25519_public)
        .map_err(|_| ApiError::new(ErrorCode::Internal, "Unreadable key bundle."))
}

fn unsigned() -> ApiError {
    ApiError::new(ErrorCode::BadSignature, "Space keys must be signed by the space's owner.")
}

fn keys_of(kb: &[u8]) -> (Vec<u8>, Vec<u8>) {
    KeyBundle::from_bytes(kb)
        .map(|k| (k.x25519_public.to_vec(), k.ed25519_public.to_vec()))
        .unwrap_or_default()
}

pub async fn user_keys(
    S(st): S<State>,
    _auth: Auth,
    Path(username): Path<String>,
) -> ApiResult<Json<UserKeys>> {
    let username = normalize_username(&username).ok_or_else(ApiError::not_found)?;
    let r = sqlx::query("select id, username, key_bundle from accounts where username = ?")
        .bind(&username)
        .fetch_optional(&st.db)
        .await?
        .ok_or_else(ApiError::not_found)?;
    let (x, ed) = keys_of(&r.get::<Vec<u8>, _>("key_bundle"));
    Ok(Json(UserKeys {
        account_id: AccountId::from_slice(&r.get::<Vec<u8>, _>("id"))
            .ok_or_else(ApiError::not_found)?,
        username: r.get("username"),
        x25519_public: x,
        ed25519_public: ed,
    }))
}

pub async fn members(
    S(st): S<State>,
    auth: Auth,
    Path(space): Path<String>,
) -> ApiResult<Json<Vec<MemberInfo>>> {
    let space: SpaceId = parse_id(&space)?;
    role_in(&st, &space, &auth.account).await?;
    let rows = sqlx::query(
        "select a.id, a.username, a.key_bundle, m.role from members m join accounts a on a.id = m.account_id \
         where m.space_id = ? order by m.added_at",
    )
    .bind(space.0.to_vec())
    .fetch_all(&st.db)
    .await?;
    let out = rows
        .into_iter()
        .filter_map(|r| {
            let (x, ed) = keys_of(&r.get::<Vec<u8>, _>("key_bundle"));
            Some(MemberInfo {
                account_id: AccountId::from_slice(&r.get::<Vec<u8>, _>("id"))?,
                username: r.get("username"),
                role: Role::parse(r.get::<String, _>("role").as_str())?,
                x25519_public: x,
                ed25519_public: ed,
            })
        })
        .collect();
    Ok(Json(out))
}

async fn current_epoch(st: &State, space: &SpaceId) -> ApiResult<u32> {
    let r = sqlx::query("select current_epoch from spaces where id = ?")
        .bind(space.0.to_vec())
        .fetch_one(&st.db)
        .await?;
    Ok(r.get::<i64, _>("current_epoch") as u32)
}

pub async fn add_member(
    S(st): S<State>,
    auth: Auth,
    Path(space): Path<String>,
    Json(req): Json<AddMemberReq>,
) -> ApiResult<StatusCode> {
    let space: SpaceId = parse_id(&space)?;
    require_owner(&st, &space, &auth.account).await?;
    if req.role == Role::Owner {
        return Err(ApiError::bad("A space has one owner."));
    }
    let _w = st.write.lock().await;
    let epoch = current_epoch(&st, &space).await?;
    let epochs: HashSet<u32> = req.keyring.iter().map(|k| k.epoch).collect();
    if epochs != (0..=epoch).collect::<HashSet<u32>>()
        || req.keyring.iter().any(|k| k.sealed.len() != SEALED_LEN)
    {
        return Err(ApiError::bad("The keyring must hold every epoch's key."));
    }
    let key = owner_key(&st, &auth.account).await?;
    if !req
        .keyring
        .iter()
        .all(|k| verify_keyring(&key, &space, k.epoch, &req.account_id, &k.sealed, &k.sig))
    {
        return Err(unsigned());
    }
    let exists = sqlx::query("select 1 from accounts where id = ?")
        .bind(req.account_id.0.to_vec())
        .fetch_optional(&st.db)
        .await?;
    if exists.is_none() {
        return Err(ApiError::not_found());
    }
    let mut tx = st.db.begin().await?;
    let added = sqlx::query(
        "insert into members (space_id, account_id, role, added_at) values (?, ?, ?, ?)",
    )
    .bind(space.0.to_vec())
    .bind(req.account_id.0.to_vec())
    .bind(req.role.as_str())
    .bind(now_ms())
    .execute(&mut *tx)
    .await;
    if added.is_err() {
        return Err(ApiError::new(ErrorCode::Conflict, "Already a member."));
    }
    for k in &req.keyring {
        sqlx::query(
            "insert into keyring (space_id, account_id, epoch, sealed, sig) values (?, ?, ?, ?, ?)",
        )
        .bind(space.0.to_vec())
        .bind(req.account_id.0.to_vec())
        .bind(k.epoch as i64)
        .bind(&k.sealed)
        .bind(&k.sig)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    for m in member_ids(&st, &space).await? {
        st.hub.spaces_changed(&m);
    }
    Ok(StatusCode::CREATED)
}

/// The owner removes a member, or a member leaves. The owner can't leave.
pub async fn remove_member(
    S(st): S<State>,
    auth: Auth,
    Path((space, account)): Path<(String, String)>,
) -> ApiResult<StatusCode> {
    let space: SpaceId = parse_id(&space)?;
    let account: AccountId = parse_id(&account)?;
    let my_role = role_in(&st, &space, &auth.account).await?;
    let leaving = account == auth.account;
    if leaving && my_role == Role::Owner {
        return Err(ApiError::bad("The owner can't leave; delete the space instead."));
    }
    if !leaving && my_role != Role::Owner {
        return Err(ApiError::forbidden());
    }
    let _w = st.write.lock().await;
    let r = sqlx::query(
        "delete from members where space_id = ? and account_id = ? and role != 'owner'",
    )
    .bind(space.0.to_vec())
    .bind(account.0.to_vec())
    .execute(&st.db)
    .await?;
    if r.rows_affected() == 0 {
        return Err(ApiError::not_found());
    }
    st.hub.unsubscribe_account(&account, &space);
    st.hub.spaces_changed(&account);
    for m in member_ids(&st, &space).await? {
        st.hub.spaces_changed(&m);
    }
    Ok(StatusCode::NO_CONTENT)
}

pub async fn set_role(
    S(st): S<State>,
    auth: Auth,
    Path((space, account)): Path<(String, String)>,
    Json(req): Json<SetRoleReq>,
) -> ApiResult<StatusCode> {
    let space: SpaceId = parse_id(&space)?;
    let account: AccountId = parse_id(&account)?;
    require_owner(&st, &space, &auth.account).await?;
    if req.role == Role::Owner {
        return Err(ApiError::bad("A space has one owner."));
    }
    let _w = st.write.lock().await;
    let r = sqlx::query(
        "update members set role = ? where space_id = ? and account_id = ? and role != 'owner'",
    )
    .bind(req.role.as_str())
    .bind(space.0.to_vec())
    .bind(account.0.to_vec())
    .execute(&st.db)
    .await?;
    if r.rows_affected() == 0 {
        return Err(ApiError::not_found());
    }
    st.hub.spaces_changed(&account);
    Ok(StatusCode::NO_CONTENT)
}

/// A new key epoch, sealed to exactly the current members (§6.4).
pub async fn rotate_keys(
    S(st): S<State>,
    auth: Auth,
    Path(space): Path<String>,
    Json(req): Json<RotateKeysReq>,
) -> ApiResult<StatusCode> {
    let space: SpaceId = parse_id(&space)?;
    require_owner(&st, &space, &auth.account).await?;
    let _w = st.write.lock().await;
    let epoch = current_epoch(&st, &space).await?;
    if req.epoch != epoch + 1 {
        return Err(ApiError::new(ErrorCode::Conflict, "The next epoch is already taken."));
    }
    let members: HashSet<AccountId> = member_ids(&st, &space).await?.into_iter().collect();
    let sealed_for: HashSet<AccountId> = req.sealed.iter().map(|m| m.account_id).collect();
    if members != sealed_for || req.sealed.iter().any(|m| m.sealed.len() != SEALED_LEN) {
        return Err(ApiError::bad("Seal the new key to every current member."));
    }
    let key = owner_key(&st, &auth.account).await?;
    if !req
        .sealed
        .iter()
        .all(|m| verify_keyring(&key, &space, req.epoch, &m.account_id, &m.sealed, &m.sig))
    {
        return Err(unsigned());
    }
    let mut tx = st.db.begin().await?;
    for m in &req.sealed {
        sqlx::query(
            "insert into keyring (space_id, account_id, epoch, sealed, sig) values (?, ?, ?, ?, ?)",
        )
        .bind(space.0.to_vec())
        .bind(m.account_id.0.to_vec())
        .bind(req.epoch as i64)
        .bind(&m.sealed)
        .bind(&m.sig)
        .execute(&mut *tx)
        .await?;
    }
    sqlx::query("update spaces set current_epoch = ? where id = ?")
        .bind(req.epoch as i64)
        .bind(space.0.to_vec())
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    for m in members {
        st.hub.spaces_changed(&m);
    }
    Ok(StatusCode::NO_CONTENT)
}
