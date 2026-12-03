//! Shared server state, the database, errors and small helpers.

use crate::hub::Hub;
use crate::ratelimit::Limits;
use axum::Json;
use axum::extract::FromRequestParts;
use axum::http::StatusCode;
use axum::http::request::Parts;
use axum::response::{IntoResponse, Response};
use biko_core::ids::{AccountId, SessionId};
use biko_core::protocol::{ErrorBody, ErrorCode, limits};
use sha2::{Digest, Sha256};
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};
use sqlx::{Row, SqlitePool};
use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const SERVER_VERSION: &str = env!("CARGO_PKG_VERSION");

pub fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64
}

#[derive(Clone, Debug)]
pub struct Config {
    pub data: PathBuf,
    pub open_signup: bool,
    /// Bytes per account; `None` = unlimited.
    pub default_quota: Option<u64>,
    /// Take the client address from `X-Forwarded-For` (behind a reverse proxy).
    pub trust_proxy: bool,
    /// Where the web app is deployed, when it isn't served from here
    /// (.agents/docs/deploy.md). Non-empty means: answer the API only, and
    /// allow these origins to call it.
    pub web_origins: Vec<String>,
    /// End sessions unused for `SESSION_IDLE_DAYS`. Off for the server inside
    /// the Mac app (decisions/embedded.md), whose one device may stay closed
    /// for weeks and should still unlock with Touch ID.
    pub expire_sessions: bool,
}

/// A login between `login/start` and `login/finish`.
pub struct PendingLogin {
    pub account: Option<(AccountId, Vec<u8>)>, // id, key bundle
    pub state: Vec<u8>,
    pub expires: Instant,
}

pub struct AppState {
    pub db: SqlitePool,
    /// Serializes writes: one writer at a time, and live broadcasts in seq order.
    pub write: tokio::sync::Mutex<()>,
    pub cfg: Config,
    pub opaque: biko_core::opaque::Server,
    pub hub: Hub,
    pub logins: Mutex<HashMap<String, PendingLogin>>,
    pub limits: Limits,
}

pub type State = Arc<AppState>;

impl AppState {
    pub fn blob_dir(&self) -> PathBuf {
        self.cfg.data.join("blobs")
    }
}

pub async fn open_db(data: &Path) -> anyhow::Result<SqlitePool> {
    std::fs::create_dir_all(data)?;
    let opts = SqliteConnectOptions::new()
        .filename(data.join("biko.db"))
        .create_if_missing(true)
        .journal_mode(SqliteJournalMode::Wal)
        .synchronous(SqliteSynchronous::Normal)
        .foreign_keys(true)
        .busy_timeout(Duration::from_secs(10));
    let pool = SqlitePoolOptions::new().max_connections(8).connect_with(opts).await?;
    migrate(&pool).await?;
    Ok(pool)
}

/// Schema migrations, in order. `PRAGMA user_version` records how many ran.
const MIGRATIONS: &[&str] = &[
    include_str!("../migrations/0001_init.sql"),
    include_str!("../migrations/0002_entry_signatures.sql"),
    include_str!("../migrations/0003_keyring_signatures.sql"),
];

async fn migrate(pool: &SqlitePool) -> anyhow::Result<()> {
    let mut conn = pool.acquire().await?;
    let mut version: i64 = sqlx::query("pragma user_version").fetch_one(&mut *conn).await?.get(0);
    if version == 0 {
        // Early builds used sqlx's migrator, which kept its own table; adopt
        // it. (Without that table the query fails, which means a fresh start.)
        let legacy: Option<i64> = sqlx::query("select max(version) from _sqlx_migrations")
            .fetch_optional(&mut *conn)
            .await
            .ok()
            .flatten()
            .and_then(|r| r.get::<Option<i64>, _>(0));
        version = legacy.unwrap_or(0);
    }
    for (i, sql) in MIGRATIONS.iter().enumerate().skip(version as usize) {
        let mut tx = sqlx::Connection::begin(&mut *conn).await?;
        sqlx::raw_sql(*sql).execute(&mut *tx).await?;
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!("pragma user_version = {}", i + 1)))
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
    }
    Ok(())
}

/// Loads the OPAQUE server setup, creating it on first run. Losing this file
/// breaks every login, so it's written once with owner-only permissions.
pub fn load_server_setup(data: &Path) -> anyhow::Result<biko_core::opaque::Server> {
    let path = data.join("server-setup.key");
    if path.exists() {
        let bytes = std::fs::read(&path)?;
        return biko_core::opaque::Server::from_bytes(&bytes)
            .map_err(|_| anyhow::anyhow!("{} is corrupt", path.display()));
    }
    let s = biko_core::opaque::Server::generate();
    let tmp = data.join("server-setup.key.tmp");
    std::fs::write(&tmp, s.to_bytes())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600))?;
    }
    std::fs::rename(&tmp, &path)?;
    Ok(s)
}

// ------------------------------------------------------------ errors

#[derive(Debug)]
pub struct ApiError {
    pub code: ErrorCode,
    pub message: String,
}

impl ApiError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> ApiError {
        ApiError { code, message: message.into() }
    }
    pub fn bad(message: impl Into<String>) -> ApiError {
        ApiError::new(ErrorCode::BadRequest, message)
    }
    pub fn not_found() -> ApiError {
        ApiError::new(ErrorCode::NotFound, "Not found.")
    }
    pub fn forbidden() -> ApiError {
        ApiError::new(ErrorCode::Forbidden, "Not allowed.")
    }
    pub fn unauthorized() -> ApiError {
        ApiError::new(ErrorCode::Unauthorized, "Sign in again.")
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let status =
            StatusCode::from_u16(self.code.status()).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        (status, Json(ErrorBody { error: self.code, message: self.message })).into_response()
    }
}

impl From<sqlx::Error> for ApiError {
    fn from(e: sqlx::Error) -> ApiError {
        tracing::error!(error = %e, "database error");
        ApiError::new(ErrorCode::Internal, "Internal error.")
    }
}

impl From<std::io::Error> for ApiError {
    fn from(e: std::io::Error) -> ApiError {
        tracing::error!(error = %e, "io error");
        ApiError::new(ErrorCode::Internal, "Internal error.")
    }
}

pub type ApiResult<T> = Result<T, ApiError>;

// ------------------------------------------------------------ tokens

pub fn new_token() -> String {
    use rand::RngCore;
    let mut b = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut b);
    biko_core::ids::b64(&b)
}

pub fn hash(s: &[u8]) -> Vec<u8> {
    Sha256::digest(s).to_vec()
}

/// The caller's session, from `Authorization: Bearer <token>`.
#[derive(Clone, Copy, Debug)]
pub struct Auth {
    pub account: AccountId,
    pub session: SessionId,
}

/// Looks up a token; refreshes `last_seen_at` at most once a minute.
pub async fn session_for_token(st: &AppState, token: &str) -> ApiResult<Auth> {
    let db = &st.db;
    let now = now_ms();
    let row = sqlx::query("select id, account_id, last_seen_at from sessions where token_hash = ?")
        .bind(hash(token.as_bytes()))
        .fetch_optional(db)
        .await?
        .ok_or_else(ApiError::unauthorized)?;
    let last: i64 = row.get("last_seen_at");
    let id: Vec<u8> = row.get("id");
    if st.cfg.expire_sessions && now - last > limits::SESSION_IDLE_DAYS * 24 * 3600 * 1000 {
        sqlx::query("delete from sessions where id = ?").bind(&id).execute(db).await?;
        return Err(ApiError::unauthorized());
    }
    if now - last > 60_000 {
        sqlx::query("update sessions set last_seen_at = ? where id = ?")
            .bind(now)
            .bind(&id)
            .execute(db)
            .await?;
    }
    let account: Vec<u8> = row.get("account_id");
    Ok(Auth {
        account: AccountId::from_slice(&account).ok_or_else(ApiError::unauthorized)?,
        session: SessionId::from_slice(&id).ok_or_else(ApiError::unauthorized)?,
    })
}

impl FromRequestParts<State> for Auth {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &State) -> Result<Auth, ApiError> {
        let header = parts
            .headers
            .get(axum::http::header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .ok_or_else(ApiError::unauthorized)?;
        let token = header.strip_prefix("Bearer ").ok_or_else(ApiError::unauthorized)?;
        session_for_token(state, token.trim()).await
    }
}

/// The peer address, when the server was started with connect info.
pub struct Peer(pub Option<SocketAddr>);

impl<S: Send + Sync> FromRequestParts<S> for Peer {
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Peer, Self::Rejection> {
        Ok(Peer(parts.extensions.get::<axum::extract::ConnectInfo<SocketAddr>>().map(|c| c.0)))
    }
}

/// The client's address, honouring `X-Forwarded-For` only when configured.
pub fn client_ip(
    parts_headers: &axum::http::HeaderMap,
    peer: Option<SocketAddr>,
    trust_proxy: bool,
) -> String {
    if trust_proxy
        && let Some(v) = parts_headers.get("x-forwarded-for").and_then(|v| v.to_str().ok())
        && let Some(last) = v.split(',').map(str::trim).rfind(|s| !s.is_empty())
    {
        return last.to_string();
    }
    peer.map(|p| p.ip().to_string()).unwrap_or_else(|| "unknown".into())
}

pub fn parse_id<T: std::str::FromStr>(s: &str) -> ApiResult<T> {
    s.parse().map_err(|_| ApiError::bad("Invalid identifier."))
}
