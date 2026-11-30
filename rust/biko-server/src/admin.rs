//! The admin CLI: invites, users and backups (PLAN §10.4).

use crate::auth::normalize_invite;
use crate::state::{AppState, Config, hash, now_ms, open_db};
use anyhow::{Context, bail};
use biko_core::ids::SpaceId;
use sqlx::{Row, SqlitePool};
use std::path::Path;
use std::sync::Arc;

/// Parses `7d`, `12h`, `30m`, `45s` into milliseconds.
pub fn parse_duration(s: &str) -> anyhow::Result<i64> {
    let s = s.trim();
    let (num, unit) = s.split_at(s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len()));
    let n: i64 = num.parse().context("expected a number, like 7d")?;
    let mult = match unit {
        "d" => 86_400_000,
        "h" => 3_600_000,
        "m" => 60_000,
        "s" | "" => 1000,
        _ => bail!("unknown unit {unit:?}; use d, h, m or s"),
    };
    Ok(n * mult)
}

/// Parses `5GiB`, `500MB`, `1024`, or `0` (unlimited) into bytes.
pub fn parse_size(s: &str) -> anyhow::Result<u64> {
    let s = s.trim();
    let (num, unit) =
        s.split_at(s.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(s.len()));
    let n: f64 = num.parse().context("expected a number, like 5GiB")?;
    let mult: f64 = match unit.trim().to_ascii_lowercase().as_str() {
        "" | "b" => 1.0,
        "k" | "kb" => 1e3,
        "kib" => 1024.0,
        "m" | "mb" => 1e6,
        "mib" => 1024.0 * 1024.0,
        "g" | "gb" => 1e9,
        "gib" => 1024.0 * 1024.0 * 1024.0,
        "t" | "tb" => 1e12,
        "tib" => 1024f64.powi(4),
        u => bail!("unknown size unit {u:?}"),
    };
    Ok((n * mult) as u64)
}

/// A readable one-time code: 16 characters from Crockford's base32.
pub fn new_invite_code() -> String {
    use rand::Rng;
    const ALPHABET: &[u8] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
    let mut rng = rand::rngs::OsRng;
    let raw: String = (0..16).map(|_| ALPHABET[rng.gen_range(0..ALPHABET.len())] as char).collect();
    raw.as_bytes().chunks(4).map(|c| std::str::from_utf8(c).unwrap()).collect::<Vec<_>>().join("-")
}

pub async fn invite(data: &Path, uses: u32, expires: Option<&str>) -> anyhow::Result<String> {
    let db = open_db(data).await?;
    let code = new_invite_code();
    let expires_at = expires.map(parse_duration).transpose()?.map(|d| now_ms() + d);
    sqlx::query(
        "insert into invites (code_hash, uses_left, expires_at, created_at) values (?, ?, ?, ?)",
    )
    .bind(hash(normalize_invite(&code).as_bytes()))
    .bind(uses.max(1) as i64)
    .bind(expires_at)
    .bind(now_ms())
    .execute(&db)
    .await?;
    Ok(code)
}

pub struct UserRow {
    pub username: String,
    pub created_at: i64,
    pub used_bytes: i64,
    pub sessions: i64,
    pub spaces: i64,
}

pub async fn users(data: &Path) -> anyhow::Result<Vec<UserRow>> {
    let db = open_db(data).await?;
    let rows = sqlx::query(
        "select a.username, a.created_at, a.used_bytes, \
         (select count(*) from sessions s where s.account_id = a.id) as sessions, \
         (select count(*) from members m where m.account_id = a.id) as spaces \
         from accounts a order by a.username",
    )
    .fetch_all(&db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| UserRow {
            username: r.get("username"),
            created_at: r.get("created_at"),
            used_bytes: r.get("used_bytes"),
            sessions: r.get("sessions"),
            spaces: r.get("spaces"),
        })
        .collect())
}

/// Deletes an account and every space it owns.
pub async fn delete_user(data: &Path, username: &str) -> anyhow::Result<()> {
    let db = open_db(data).await?;
    let row = sqlx::query("select id from accounts where username = ?")
        .bind(username.to_ascii_lowercase())
        .fetch_optional(&db)
        .await?;
    let Some(row) = row else { bail!("no user named {username}") };
    let id: Vec<u8> = row.get("id");
    let st = Arc::new(AppState {
        db: db.clone(),
        write: Default::default(),
        cfg: Config {
            data: data.to_path_buf(),
            open_signup: false,
            default_quota: None,
            trust_proxy: false,
            web_origins: Vec::new(),
            expire_sessions: true,
        },
        opaque: biko_core::opaque::Server::generate(),
        hub: Default::default(),
        logins: Default::default(),
        limits: Default::default(),
    });
    let owned =
        sqlx::query("select id from spaces where owner_id = ?").bind(&id).fetch_all(&db).await?;
    for r in owned {
        if let Some(s) = SpaceId::from_slice(&r.get::<Vec<u8>, _>("id")) {
            crate::spaces::delete_space_locked(&st, &s)
                .await
                .map_err(|e| anyhow::anyhow!(e.message))?;
        }
    }
    sqlx::query("delete from accounts where id = ?").bind(&id).execute(&db).await?;
    Ok(())
}

/// A consistent copy: `VACUUM INTO` for the database, then the blobs and the
/// OPAQUE setup.
pub async fn backup(data: &Path, dest: &Path) -> anyhow::Result<()> {
    let db = open_db(data).await?;
    backup_from(&db, data, dest).await
}

/// [`backup`] through a pool that's already open (the server inside the Mac
/// app, decisions/embedded.md).
pub async fn backup_from(db: &SqlitePool, data: &Path, dest: &Path) -> anyhow::Result<()> {
    if dest.join("biko.db").exists() {
        bail!("{} already holds a backup", dest.display());
    }
    std::fs::create_dir_all(dest)?;
    let target = dest.join("biko.db");
    sqlx::query("vacuum into ?").bind(target.to_string_lossy().to_string()).execute(db).await?;
    copy_dir(&data.join("blobs"), &dest.join("blobs"))?;
    let key = data.join("server-setup.key");
    if key.exists() {
        std::fs::copy(&key, dest.join("server-setup.key"))?;
    }
    Ok(())
}

fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    if !from.exists() {
        return Ok(());
    }
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)? {
        let e = e?;
        let p = e.path();
        if e.file_type()?.is_dir() {
            copy_dir(&p, &to.join(e.file_name()))?;
        } else if p.extension().is_none_or(|x| x != "tmp") {
            std::fs::copy(&p, to.join(e.file_name()))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses() {
        assert_eq!(parse_duration("7d").unwrap(), 7 * 86_400_000);
        assert_eq!(parse_size("5GiB").unwrap(), 5 << 30);
        assert_eq!(parse_size("0").unwrap(), 0);
        assert!(parse_size("5 parsecs").is_err());
        let c = new_invite_code();
        assert_eq!(c.len(), 19);
        assert_eq!(normalize_invite(&c.to_lowercase()).len(), 16);
    }
}
