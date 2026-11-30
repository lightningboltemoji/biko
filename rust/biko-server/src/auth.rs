//! Signup, login (OPAQUE), password changes, sessions and `/me` (PLAN §11.1).

use crate::state::{
    ApiError, ApiResult, Auth, Peer, PendingLogin, State, client_ip, hash, new_token, now_ms,
    parse_id,
};
use axum::Json;
use axum::extract::Path;
use axum::http::{HeaderMap, StatusCode};
use biko_core::crypto::envelope::OVERHEAD;
use biko_core::crypto::identity::KeyBundle;
use biko_core::ids::{AccountId, SessionId};
use biko_core::opaque::{self, credential_identifier};
use biko_core::protocol::*;
use sqlx::Row;
use std::time::{Duration, Instant};

pub fn normalize_invite(code: &str) -> String {
    code.chars().filter(|c| c.is_ascii_alphanumeric()).map(|c| c.to_ascii_uppercase()).collect()
}

pub async fn info(axum::extract::State(st): axum::extract::State<State>) -> Json<ServerInfo> {
    Json(ServerInfo {
        open_signup: st.cfg.open_signup,
        server_version: crate::state::SERVER_VERSION.into(),
        protocol: PROTOCOL_VERSION.into(),
        // A separately deployed web app reports its own hash.
        web_build: if st.cfg.web_origins.is_empty() { crate::web::WEB_BUILD } else { "" }.into(),
    })
}

/// Checks an invite without consuming it.
async fn invite_ok(st: &State, invite: Option<&str>) -> ApiResult<Option<Vec<u8>>> {
    if st.cfg.open_signup {
        return Ok(None);
    }
    let code = invite.map(normalize_invite).filter(|c| !c.is_empty());
    let Some(code) = code else {
        return Err(ApiError::new(ErrorCode::InviteInvalid, "An invite code is required."));
    };
    let h = hash(code.as_bytes());
    let row = sqlx::query("select uses_left, expires_at from invites where code_hash = ?")
        .bind(&h)
        .fetch_optional(&st.db)
        .await?;
    let valid = row.is_some_and(|r| {
        let uses: i64 = r.get("uses_left");
        let exp: Option<i64> = r.get("expires_at");
        uses > 0 && exp.is_none_or(|e| e > now_ms())
    });
    if !valid {
        return Err(ApiError::new(ErrorCode::InviteInvalid, "That invite code isn't valid."));
    }
    Ok(Some(h))
}

async fn username_taken(st: &State, username: &str) -> ApiResult<bool> {
    Ok(sqlx::query("select 1 from accounts where username = ?")
        .bind(username)
        .fetch_optional(&st.db)
        .await?
        .is_some())
}

fn rate_limited() -> ApiError {
    ApiError::new(ErrorCode::RateLimited, "Too many attempts. Try again later.")
}

pub async fn signup_start(
    axum::extract::State(st): axum::extract::State<State>,
    Peer(peer): Peer,
    headers: HeaderMap,
    Json(req): Json<SignupStartReq>,
) -> ApiResult<Json<SignupStartResp>> {
    if !st.limits.signup(&client_ip(&headers, peer, st.cfg.trust_proxy)) {
        return Err(rate_limited());
    }
    let username = normalize_username(&req.username).ok_or_else(|| {
        ApiError::new(
            ErrorCode::InvalidUsername,
            "Use 3–32 letters, digits, hyphens or underscores.",
        )
    })?;
    invite_ok(&st, req.invite.as_deref()).await?;
    if username_taken(&st, &username).await? {
        return Err(ApiError::new(ErrorCode::UsernameTaken, "That username is taken."));
    }
    let response = st
        .opaque
        .registration_start(&req.registration_request, &credential_identifier(&username))
        .map_err(|_| ApiError::bad("Malformed registration request."))?;
    Ok(Json(SignupStartResp { registration_response: response }))
}

async fn new_session(
    tx: &mut sqlx::SqliteConnection,
    account: &AccountId,
) -> ApiResult<(String, SessionId)> {
    let token = new_token();
    let id = SessionId::new_random();
    let now = now_ms();
    sqlx::query("insert into sessions (id, account_id, token_hash, created_at, last_seen_at) values (?, ?, ?, ?, ?)")
        .bind(id.0.to_vec())
        .bind(account.0.to_vec())
        .bind(hash(token.as_bytes()))
        .bind(now)
        .bind(now)
        .execute(&mut *tx)
        .await?;
    Ok((token, id))
}

pub async fn signup_finish(
    axum::extract::State(st): axum::extract::State<State>,
    Peer(peer): Peer,
    headers: HeaderMap,
    Json(req): Json<SignupFinishReq>,
) -> ApiResult<Json<SignupFinishResp>> {
    if !st.limits.signup(&client_ip(&headers, peer, st.cfg.trust_proxy)) {
        return Err(rate_limited());
    }
    let username = normalize_username(&req.username)
        .ok_or_else(|| ApiError::new(ErrorCode::InvalidUsername, "Invalid username."))?;
    KeyBundle::from_bytes(&req.key_bundle).map_err(|_| ApiError::bad("Malformed key bundle."))?;
    let record = opaque::Server::registration_finish(&req.registration_upload)
        .map_err(|_| ApiError::bad("Malformed registration upload."))?;

    let _w = st.write.lock().await;
    let invite = invite_ok(&st, req.invite.as_deref()).await?;
    if username_taken(&st, &username).await? {
        return Err(ApiError::new(ErrorCode::UsernameTaken, "That username is taken."));
    }
    let mut tx = st.db.begin().await?;
    let inserted = sqlx::query(
        "insert into accounts (id, username, opaque_record, key_bundle, created_at) values (?, ?, ?, ?, ?)",
    )
    .bind(req.account_id.0.to_vec())
    .bind(&username)
    .bind(&record)
    .bind(&req.key_bundle)
    .bind(now_ms())
    .execute(&mut *tx)
    .await;
    if inserted.is_err() {
        return Err(ApiError::new(ErrorCode::Conflict, "Account ID already in use."));
    }
    if let Some(h) = invite {
        sqlx::query("update invites set uses_left = uses_left - 1 where code_hash = ?")
            .bind(&h)
            .execute(&mut *tx)
            .await?;
        sqlx::query("delete from invites where code_hash = ? and uses_left <= 0")
            .bind(&h)
            .execute(&mut *tx)
            .await?;
    }
    let (token, session_id) = new_session(&mut tx, &req.account_id).await?;
    tx.commit().await?;
    tracing::info!(%username, "account created");
    Ok(Json(SignupFinishResp { account_id: req.account_id, session_token: token, session_id }))
}

pub async fn login_start(
    axum::extract::State(st): axum::extract::State<State>,
    Peer(peer): Peer,
    headers: HeaderMap,
    Json(req): Json<LoginStartReq>,
) -> ApiResult<Json<LoginStartResp>> {
    let ip = client_ip(&headers, peer, st.cfg.trust_proxy);
    let username = req.username.trim().to_ascii_lowercase();
    if !st.limits.login(&username, &ip) {
        return Err(rate_limited());
    }
    let row = sqlx::query("select id, opaque_record, key_bundle from accounts where username = ?")
        .bind(&username)
        .fetch_optional(&st.db)
        .await?;
    let (account, record) = match row {
        Some(r) => {
            let id: Vec<u8> = r.get("id");
            let rec: Vec<u8> = r.get("opaque_record");
            let kb: Vec<u8> = r.get("key_bundle");
            (AccountId::from_slice(&id).map(|id| (id, kb)), Some(rec))
        }
        None => (None, None),
    };
    // Unknown usernames get a fake response that looks like a real one.
    let (response, state) = st
        .opaque
        .login_start(record.as_deref(), &req.credential_request, &credential_identifier(&username))
        .map_err(|_| ApiError::bad("Malformed credential request."))?;
    let login_id = new_token();
    let mut logins = st.logins.lock().unwrap();
    logins.retain(|_, p| p.expires > Instant::now());
    logins.insert(
        login_id.clone(),
        PendingLogin {
            account,
            state,
            expires: Instant::now() + Duration::from_secs(limits::LOGIN_STATE_SECS),
        },
    );
    Ok(Json(LoginStartResp { login_id, credential_response: response }))
}

pub async fn login_finish(
    axum::extract::State(st): axum::extract::State<State>,
    Json(req): Json<LoginFinishReq>,
) -> ApiResult<Json<LoginFinishResp>> {
    let failed = || ApiError::new(ErrorCode::LoginFailed, "Wrong username or password.");
    let pending = st.logins.lock().unwrap().remove(&req.login_id).ok_or_else(failed)?;
    if pending.expires < Instant::now() {
        return Err(failed());
    }
    let verified =
        opaque::Server::login_finish(&pending.state, &req.credential_finalization).is_ok();
    let Some((account, key_bundle)) = pending.account.filter(|_| verified) else {
        return Err(failed());
    };
    let _w = st.write.lock().await;
    let mut tx = st.db.begin().await?;
    let (token, session_id) = new_session(&mut tx, &account).await?;
    tx.commit().await?;
    Ok(Json(LoginFinishResp { session_token: token, session_id, account_id: account, key_bundle }))
}

/// Proves the password again on this session (a full OPAQUE login against
/// the session's own account), which changing it requires: a stolen token
/// alone can't replace the password and lock the owner out.
pub async fn reauth(
    axum::extract::State(st): axum::extract::State<State>,
    auth: Auth,
    Json(req): Json<LoginFinishReq>,
) -> ApiResult<StatusCode> {
    let failed = || ApiError::new(ErrorCode::LoginFailed, "The current password is wrong.");
    let pending = st.logins.lock().unwrap().remove(&req.login_id).ok_or_else(failed)?;
    if pending.expires < Instant::now() {
        return Err(failed());
    }
    let verified =
        opaque::Server::login_finish(&pending.state, &req.credential_finalization).is_ok();
    if !verified || pending.account.map(|(a, _)| a) != Some(auth.account) {
        return Err(failed());
    }
    let _w = st.write.lock().await;
    sqlx::query("update sessions set reauth_at = ? where id = ?")
        .bind(now_ms())
        .bind(auth.session.0.to_vec())
        .execute(&st.db)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// How long a password proof lasts for changing it.
const REAUTH_MS: i64 = 10 * 60 * 1000;

async fn require_reauth(st: &State, auth: &Auth) -> ApiResult<()> {
    let at: Option<i64> = sqlx::query("select reauth_at from sessions where id = ?")
        .bind(auth.session.0.to_vec())
        .fetch_optional(&st.db)
        .await?
        .and_then(|r| r.get::<Option<i64>, _>("reauth_at"));
    if at.is_some_and(|t| now_ms() - t < REAUTH_MS) {
        Ok(())
    } else {
        Err(ApiError::new(ErrorCode::Forbidden, "Confirm your current password first."))
    }
}

async fn username_of(st: &State, account: &AccountId) -> ApiResult<String> {
    let r = sqlx::query("select username from accounts where id = ?")
        .bind(account.0.to_vec())
        .fetch_one(&st.db)
        .await?;
    Ok(r.get("username"))
}

pub async fn password_start(
    axum::extract::State(st): axum::extract::State<State>,
    auth: Auth,
    Json(req): Json<PasswordStartReq>,
) -> ApiResult<Json<PasswordStartResp>> {
    require_reauth(&st, &auth).await?;
    let username = username_of(&st, &auth.account).await?;
    let response = st
        .opaque
        .registration_start(&req.registration_request, &credential_identifier(&username))
        .map_err(|_| ApiError::bad("Malformed registration request."))?;
    Ok(Json(PasswordStartResp { registration_response: response }))
}

/// Swaps the OPAQUE record and the wrapped account key together, and signs
/// every other device out.
pub async fn password_finish(
    axum::extract::State(st): axum::extract::State<State>,
    auth: Auth,
    Json(req): Json<PasswordFinishReq>,
) -> ApiResult<StatusCode> {
    let record = opaque::Server::registration_finish(&req.registration_upload)
        .map_err(|_| ApiError::bad("Malformed registration upload."))?;
    if req.wrapped_account_key.len() != OVERHEAD + 4 + 32 {
        return Err(ApiError::bad("Malformed wrapped key."));
    }
    require_reauth(&st, &auth).await?;
    let _w = st.write.lock().await;
    let mut tx = st.db.begin().await?;
    let r = sqlx::query("select key_bundle from accounts where id = ?")
        .bind(auth.account.0.to_vec())
        .fetch_one(&mut *tx)
        .await?;
    let mut kb = KeyBundle::from_bytes(&r.get::<Vec<u8>, _>("key_bundle"))
        .map_err(|_| ApiError::bad("Corrupt key bundle."))?;
    kb.wrapped_account_key = req.wrapped_account_key;
    sqlx::query("update accounts set opaque_record = ?, key_bundle = ? where id = ?")
        .bind(&record)
        .bind(kb.to_bytes())
        .bind(auth.account.0.to_vec())
        .execute(&mut *tx)
        .await?;
    sqlx::query("delete from sessions where account_id = ? and id != ?")
        .bind(auth.account.0.to_vec())
        .bind(auth.session.0.to_vec())
        .execute(&mut *tx)
        .await?;
    sqlx::query("update sessions set reauth_at = null where id = ?")
        .bind(auth.session.0.to_vec())
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    st.hub.close_other_sessions(&auth.account, &auth.session);
    Ok(StatusCode::NO_CONTENT)
}

pub async fn logout(
    axum::extract::State(st): axum::extract::State<State>,
    auth: Auth,
) -> ApiResult<StatusCode> {
    let _w = st.write.lock().await;
    sqlx::query("delete from sessions where id = ?")
        .bind(auth.session.0.to_vec())
        .execute(&st.db)
        .await?;
    st.hub.close_session(&auth.session);
    Ok(StatusCode::NO_CONTENT)
}

pub async fn sessions(
    axum::extract::State(st): axum::extract::State<State>,
    auth: Auth,
) -> ApiResult<Json<Vec<SessionInfo>>> {
    let rows = sqlx::query("select id, label_sealed, created_at, last_seen_at from sessions where account_id = ? order by last_seen_at desc")
        .bind(auth.account.0.to_vec())
        .fetch_all(&st.db)
        .await?;
    let out = rows
        .into_iter()
        .filter_map(|r| {
            let id = SessionId::from_slice(&r.get::<Vec<u8>, _>("id"))?;
            Some(SessionInfo {
                id,
                label_sealed: r.get("label_sealed"),
                created_at: r.get("created_at"),
                last_seen_at: r.get("last_seen_at"),
                current: id == auth.session,
            })
        })
        .collect();
    Ok(Json(out))
}

pub async fn put_session_label(
    axum::extract::State(st): axum::extract::State<State>,
    auth: Auth,
    Json(req): Json<PutSessionLabelReq>,
) -> ApiResult<StatusCode> {
    if req.label_sealed.len() > 1024 {
        return Err(ApiError::new(ErrorCode::TooLarge, "Label too large."));
    }
    let _w = st.write.lock().await;
    sqlx::query("update sessions set label_sealed = ? where id = ?")
        .bind(&req.label_sealed)
        .bind(auth.session.0.to_vec())
        .execute(&st.db)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn delete_session(
    axum::extract::State(st): axum::extract::State<State>,
    auth: Auth,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    let id: SessionId = parse_id(&id)?;
    let _w = st.write.lock().await;
    let r = sqlx::query("delete from sessions where id = ? and account_id = ?")
        .bind(id.0.to_vec())
        .bind(auth.account.0.to_vec())
        .execute(&st.db)
        .await?;
    if r.rows_affected() == 0 {
        return Err(ApiError::not_found());
    }
    st.hub.close_session(&id);
    Ok(StatusCode::NO_CONTENT)
}

/// The quota for an account: its own, else the server default; 0 = unlimited.
pub fn effective_quota(st: &State, own: Option<i64>) -> Option<u64> {
    match own.map(|q| q as u64).or(st.cfg.default_quota) {
        Some(0) | None => None,
        Some(q) => Some(q),
    }
}

pub async fn me(
    axum::extract::State(st): axum::extract::State<State>,
    auth: Auth,
) -> ApiResult<Json<Me>> {
    let r = sqlx::query(
        "select username, used_bytes, quota_bytes, key_bundle from accounts where id = ?",
    )
    .bind(auth.account.0.to_vec())
    .fetch_one(&st.db)
    .await?;
    Ok(Json(Me {
        account_id: auth.account,
        username: r.get("username"),
        used_bytes: r.get::<i64, _>("used_bytes") as u64,
        quota_bytes: effective_quota(&st, r.get("quota_bytes")),
        key_bundle: r.get("key_bundle"),
    }))
}
