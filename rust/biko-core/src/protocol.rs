use crate::ids::{AccountId, BlobId, ClientEntryId, LogId, SessionId, SpaceId, bytes, opt_bytes};
use serde::{Deserialize, Serialize};

pub const PROTOCOL_VERSION: &str = "1";

// ---------------------------------------------------------------- limits

pub mod limits {
    use crate::crypto::pad;

    pub const MAX_ENTRY_SEALED: usize = pad::ENTRY_BUCKETS[4];
    pub const MAX_BLOB_SEALED: usize = pad::MAX_BLOB_SEALED;
    pub const ENTRIES_PAGE: usize = 500;
    pub const MAX_APPEND_BATCH: usize = 100;
    pub const PRESENCE_PER_SECOND: u32 = 10;
    pub const LOGIN_STATE_SECS: u64 = 60;
    pub const SESSION_IDLE_DAYS: i64 = 30;
}

pub fn normalize_username(s: &str) -> Option<String> {
    let s = s.trim();
    let ok = (3..=32).contains(&s.len())
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    ok.then(|| s.to_ascii_lowercase())
}

// ---------------------------------------------------------------- errors

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    BadRequest,
    Unauthorized,
    Forbidden,
    NotFound,
    UsernameTaken,
    InvalidUsername,
    InviteInvalid,
    LoginFailed,
    RateLimited,
    TooLarge,
    HashMismatch,
    BadSignature,
    QuotaExceeded,
    CheckpointStale,
    Conflict,
    Internal,
}

impl ErrorCode {
    pub fn status(self) -> u16 {
        match self {
            ErrorCode::BadRequest | ErrorCode::InvalidUsername => 400,
            ErrorCode::Unauthorized | ErrorCode::LoginFailed => 401,
            ErrorCode::Forbidden | ErrorCode::InviteInvalid => 403,
            ErrorCode::NotFound => 404,
            ErrorCode::UsernameTaken | ErrorCode::Conflict | ErrorCode::CheckpointStale => 409,
            ErrorCode::TooLarge => 413,
            ErrorCode::HashMismatch | ErrorCode::BadSignature => 422,
            ErrorCode::RateLimited => 429,
            ErrorCode::QuotaExceeded => 507,
            ErrorCode::Internal => 500,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            ErrorCode::BadRequest => "bad_request",
            ErrorCode::Unauthorized => "unauthorized",
            ErrorCode::Forbidden => "forbidden",
            ErrorCode::NotFound => "not_found",
            ErrorCode::UsernameTaken => "username_taken",
            ErrorCode::InvalidUsername => "invalid_username",
            ErrorCode::InviteInvalid => "invite_invalid",
            ErrorCode::LoginFailed => "login_failed",
            ErrorCode::RateLimited => "rate_limited",
            ErrorCode::TooLarge => "too_large",
            ErrorCode::HashMismatch => "hash_mismatch",
            ErrorCode::BadSignature => "bad_signature",
            ErrorCode::QuotaExceeded => "quota_exceeded",
            ErrorCode::CheckpointStale => "checkpoint_stale",
            ErrorCode::Conflict => "conflict",
            ErrorCode::Internal => "internal",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ErrorBody {
    pub error: ErrorCode,
    pub message: String,
}

// ---------------------------------------------------------------- auth

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ServerInfo {
    pub open_signup: bool,
    pub server_version: String,
    pub protocol: String,
    #[serde(default)]
    pub web_build: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SignupStartReq {
    pub username: String,
    pub invite: Option<String>,
    #[serde(with = "bytes")]
    pub registration_request: Vec<u8>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SignupStartResp {
    #[serde(with = "bytes")]
    pub registration_response: Vec<u8>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SignupFinishReq {
    pub username: String,
    pub invite: Option<String>,
    pub account_id: AccountId,
    #[serde(with = "bytes")]
    pub registration_upload: Vec<u8>,
    #[serde(with = "bytes")]
    pub key_bundle: Vec<u8>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SignupFinishResp {
    pub account_id: AccountId,
    pub session_token: String,
    pub session_id: SessionId,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LoginStartReq {
    pub username: String,
    #[serde(with = "bytes")]
    pub credential_request: Vec<u8>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LoginStartResp {
    pub login_id: String,
    #[serde(with = "bytes")]
    pub credential_response: Vec<u8>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LoginFinishReq {
    pub login_id: String,
    #[serde(with = "bytes")]
    pub credential_finalization: Vec<u8>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LoginFinishResp {
    pub session_token: String,
    pub session_id: SessionId,
    pub account_id: AccountId,
    #[serde(with = "bytes")]
    pub key_bundle: Vec<u8>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PasswordStartReq {
    #[serde(with = "bytes")]
    pub registration_request: Vec<u8>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PasswordStartResp {
    #[serde(with = "bytes")]
    pub registration_response: Vec<u8>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PasswordFinishReq {
    #[serde(with = "bytes")]
    pub registration_upload: Vec<u8>,
    #[serde(with = "bytes")]
    pub wrapped_account_key: Vec<u8>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SessionInfo {
    pub id: SessionId,
    #[serde(with = "opt_bytes")]
    pub label_sealed: Option<Vec<u8>>,
    pub created_at: i64,
    pub last_seen_at: i64,
    pub current: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PutSessionLabelReq {
    #[serde(with = "bytes")]
    pub label_sealed: Vec<u8>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Me {
    pub account_id: AccountId,
    pub username: String,
    pub used_bytes: u64,
    /// `None` means unlimited.
    pub quota_bytes: Option<u64>,
    #[serde(with = "bytes")]
    pub key_bundle: Vec<u8>,
}

// ---------------------------------------------------------------- spaces

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Owner,
    Editor,
    Viewer,
}

impl Role {
    pub fn as_str(self) -> &'static str {
        match self {
            Role::Owner => "owner",
            Role::Editor => "editor",
            Role::Viewer => "viewer",
        }
    }

    pub fn parse(s: &str) -> Option<Role> {
        match s {
            "owner" => Some(Role::Owner),
            "editor" => Some(Role::Editor),
            "viewer" => Some(Role::Viewer),
            _ => None,
        }
    }

    pub fn can_write(self) -> bool {
        self != Role::Viewer
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct KeyringEntry {
    pub epoch: u32,
    #[serde(with = "bytes")]
    pub sealed: Vec<u8>,
    /// May be empty on older keys.
    #[serde(with = "bytes")]
    pub sig: Vec<u8>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SpaceOwner {
    pub account_id: AccountId,
    pub username: String,
    #[serde(with = "bytes")]
    pub x25519_public: Vec<u8>,
    #[serde(with = "bytes")]
    pub ed25519_public: Vec<u8>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SpaceInfo {
    pub id: SpaceId,
    pub role: Role,
    pub current_epoch: u32,
    pub owner: SpaceOwner,
    pub keyring: Vec<KeyringEntry>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CreateSpaceReq {
    pub id: SpaceId,
    #[serde(with = "bytes")]
    pub sealed_key: Vec<u8>,
    #[serde(with = "bytes")]
    pub sig: Vec<u8>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct UserKeys {
    pub account_id: AccountId,
    pub username: String,
    #[serde(with = "bytes")]
    pub x25519_public: Vec<u8>,
    #[serde(with = "bytes")]
    pub ed25519_public: Vec<u8>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MemberInfo {
    pub account_id: AccountId,
    pub username: String,
    pub role: Role,
    #[serde(with = "bytes")]
    pub x25519_public: Vec<u8>,
    #[serde(with = "bytes")]
    pub ed25519_public: Vec<u8>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AddMemberReq {
    pub account_id: AccountId,
    pub role: Role,
    pub keyring: Vec<KeyringEntry>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SetRoleReq {
    pub role: Role,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MemberKey {
    pub account_id: AccountId,
    #[serde(with = "bytes")]
    pub sealed: Vec<u8>,
    #[serde(with = "bytes")]
    pub sig: Vec<u8>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RotateKeysReq {
    pub epoch: u32,
    pub sealed: Vec<MemberKey>,
}

// ---------------------------------------------------------------- logs

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Checkpoint {
    pub seq: u64,
    pub blob_id: BlobId,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LogHead {
    pub id: LogId,
    pub head_seq: u64,
    pub checkpoint: Option<Checkpoint>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ChangesResp {
    pub cursor: u64,
    pub logs: Vec<LogHead>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SealedEntry {
    pub seq: u64,
    #[serde(with = "bytes")]
    pub sealed: Vec<u8>,
    /// As the server recorded it.
    pub author: AccountId,
    /// May be empty on older entries.
    #[serde(with = "bytes")]
    pub sig: Vec<u8>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EntriesResp {
    pub head_seq: u64,
    pub entries: Vec<SealedEntry>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NewEntry {
    pub client_id: ClientEntryId,
    #[serde(with = "bytes")]
    pub sealed: Vec<u8>,
    #[serde(with = "bytes")]
    pub sig: Vec<u8>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AppendReq {
    pub entries: Vec<NewEntry>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AppendResp {
    pub seqs: Vec<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BlobsMissingReq {
    pub ids: Vec<BlobId>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BlobsMissingResp {
    pub missing: Vec<BlobId>,
}

// ---------------------------------------------------------------- socket

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum ClientMsg {
    Hello {
        token: String,
        client_version: String,
    },
    Subscribe {
        spaces: Vec<(SpaceId, u64)>,
    },
    Append {
        space_id: SpaceId,
        log_id: LogId,
        client_id: ClientEntryId,
        sealed: Vec<u8>,
        sig: Vec<u8>,
    },
    Presence {
        space_id: SpaceId,
        log_id: LogId,
        sealed: Vec<u8>,
    },
    Ping,
    Pong,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum ServerMsg {
    Welcome {
        account_id: AccountId,
        server_version: String,
    },
    Ack {
        client_id: ClientEntryId,
        seq: u64,
    },
    Nack {
        client_id: ClientEntryId,
        error: String,
    },
    Entry {
        space_id: SpaceId,
        log_id: LogId,
        seq: u64,
        sealed: Vec<u8>,
        author: AccountId,
        sig: Vec<u8>,
    },
    Changed {
        space_id: SpaceId,
        cursor: u64,
    },
    Presence {
        space_id: SpaceId,
        log_id: LogId,
        account_id: AccountId,
        sealed: Vec<u8>,
    },
    SpacesChanged,
    Ping,
    Pong,
}

pub const CLOSE_BAD_TOKEN: u16 = 4001;

impl ClientMsg {
    pub fn encode(&self) -> Vec<u8> {
        postcard::to_allocvec(self).expect("frames serialize")
    }
    pub fn decode(b: &[u8]) -> Option<ClientMsg> {
        postcard::from_bytes(b).ok()
    }
}

impl ServerMsg {
    pub fn encode(&self) -> Vec<u8> {
        postcard::to_allocvec(self).expect("frames serialize")
    }
    pub fn decode(b: &[u8]) -> Option<ServerMsg> {
        postcard::from_bytes(b).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usernames() {
        assert_eq!(normalize_username("Alice_1").as_deref(), Some("alice_1"));
        assert_eq!(normalize_username("ab"), None);
        assert_eq!(normalize_username(&"a".repeat(33)), None);
        assert_eq!(normalize_username("al ice"), None);
        assert_eq!(normalize_username("ålice"), None);
    }

    #[test]
    fn frames_roundtrip() {
        let m = ServerMsg::Entry {
            space_id: SpaceId([1; 16]),
            log_id: LogId([2; 16]),
            seq: 300,
            sealed: vec![9; 256],
            author: AccountId([4; 16]),
            sig: vec![5; 64],
        };
        assert_eq!(ServerMsg::decode(&m.encode()), Some(m));
        let c = ClientMsg::Subscribe { spaces: vec![(SpaceId([3; 16]), 7)] };
        assert_eq!(ClientMsg::decode(&c.encode()), Some(c));
    }

    #[test]
    fn json_shapes() {
        let r = ChangesResp {
            cursor: 5,
            logs: vec![LogHead {
                id: LogId([0; 16]),
                head_seq: 3,
                checkpoint: Some(Checkpoint { seq: 2, blob_id: BlobId([0; 32]) }),
            }],
        };
        let j = serde_json::to_string(&r).unwrap();
        assert_eq!(
            j,
            r#"{"cursor":5,"logs":[{"id":"AAAAAAAAAAAAAAAAAAAAAA","head_seq":3,"checkpoint":{"seq":2,"blob_id":"AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"}}]}"#
        );
        assert_eq!(serde_json::to_string(&Role::Viewer).unwrap(), "\"viewer\"");
        assert_eq!(serde_json::to_string(&ErrorCode::QuotaExceeded).unwrap(), "\"quota_exceeded\"");
    }
}
