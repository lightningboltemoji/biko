//! What the engine asks of its host, and what it tells the UI.

use crate::doc::text::TextChange;
use crate::ids::{AccountId, AttachmentId, LogId, SessionId, SpaceId};
use crate::protocol::Role;
use serde::{Deserialize, Serialize};

/// Identifies a user-initiated operation, so the host can resolve a promise
/// when its `OpDone` event arrives.
pub type OpId = u32;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Method {
    Get,
    Post,
    Put,
    Delete,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum HttpBody {
    Empty,
    Json(String),
    Bytes(#[serde(with = "serde_bytes")] Vec<u8>),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HttpRequest {
    pub id: u32,
    pub method: Method,
    /// Starts with `/v1/`; the host prefixes the server address.
    pub path: String,
    /// Send as `Authorization: Bearer <token>`.
    pub token: Option<String>,
    pub body: HttpBody,
}

/// CPU-heavy work the host should run off the UI thread, then hand back with
/// `Engine::computed`. Run it with [`crate::engine::run_compute`].
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum ComputeJob {
    LoginFinish {
        #[serde(with = "serde_bytes")]
        state: Vec<u8>,
        /// OPAQUE's password input (the password, or derived with a Secret Key).
        #[serde(with = "serde_bytes")]
        input: Vec<u8>,
        #[serde(with = "serde_bytes")]
        response: Vec<u8>,
    },
    RegistrationFinish {
        #[serde(with = "serde_bytes")]
        state: Vec<u8>,
        /// OPAQUE's password input (the password, or derived with a Secret Key).
        #[serde(with = "serde_bytes")]
        input: Vec<u8>,
        #[serde(with = "serde_bytes")]
        response: Vec<u8>,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum ComputeResult {
    Login {
        ok: bool,
        #[serde(with = "serde_bytes")]
        finalization: Vec<u8>,
        #[serde(with = "serde_bytes")]
        export_key: Vec<u8>,
    },
    Registration {
        ok: bool,
        #[serde(with = "serde_bytes")]
        upload: Vec<u8>,
        #[serde(with = "serde_bytes")]
        export_key: Vec<u8>,
    },
}

/// Something for the host to do. Drain them with `Engine::take_effects` after
/// every call, and perform them in order.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Effect {
    Http(HttpRequest),
    /// Open the socket at `/v1/ws`. Report `ws_opened`, `ws_message`, `ws_closed`.
    WsOpen,
    WsSend(#[serde(with = "serde_bytes")] Vec<u8>),
    WsClose,
    Compute {
        id: u32,
        job: ComputeJob,
    },
    /// Write a record. Writes and removes must be applied in order.
    Store {
        key: String,
        #[serde(with = "serde_bytes")]
        value: Vec<u8>,
    },
    Remove {
        key: String,
    },
    RemovePrefix {
        prefix: String,
    },
    /// Load every record under `prefix`, then call `records_loaded`.
    LoadAll {
        prefix: String,
    },
    /// Load one record, then call `loaded(id, value)`.
    Load {
        id: u32,
        key: String,
    },
    Event(Event),
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum AuthState {
    SignedOut { username: Option<String> },
    Unlocking,
    Unlocked { account_id: AccountId, username: String },
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum BannerKind {
    /// The server reported less than this device has seen (§8.5).
    RollbackDetected,
    QuotaExceeded,
    /// Writes were refused (a viewer, or removed from the space).
    WriteRefused,
    /// The session was revoked or expired.
    SessionEnded,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Event {
    Auth(AuthState),
    /// "Stay unlocked" is on: keep these so a reload can call `resume`.
    PersistSession {
        account_id: AccountId,
        username: String,
        token: String,
        #[serde(with = "serde_bytes")]
        account_key: Vec<u8>,
    },
    /// Forget anything kept for `resume`.
    ForgetSession,
    OpDone {
        op: OpId,
        result: OpResult,
    },
    SpacesChanged,
    TreeChanged {
        space: SpaceId,
    },
    /// Remote changes to a note an editor is showing. Apply each batch in
    /// order; positions are UTF-16 in the text before that batch.
    NoteChanged {
        space: SpaceId,
        note: LogId,
        batches: Vec<Vec<TextChange>>,
    },
    Status(SyncStatus),
    Banner {
        kind: BannerKind,
        space: Option<SpaceId>,
        active: bool,
    },
    /// Another member's cursor in a note (stage 4).
    Presence(PresenceInfo),
    /// An attachment upload finished or failed.
    UploadState {
        space: SpaceId,
        attachment: AttachmentId,
        done: bool,
        error: Option<String>,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct SyncStatus {
    pub online: bool,
    /// Entries written here and not yet acknowledged by the server.
    pub pending: usize,
    /// Spaces still catching up.
    pub syncing: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct PresenceInfo {
    pub space: SpaceId,
    pub note: LogId,
    pub account: AccountId,
    pub name: String,
    /// UTF-16 offsets in the local copy, or `None` once the member leaves.
    pub selection: Option<(usize, usize)>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum OpResult {
    Ok,
    Error { code: String, message: String },
    Space(SpaceId),
    Bytes(#[serde(with = "serde_bytes")] Vec<u8>),
    Sessions(Vec<Device>),
    History(Vec<HistorySession>),
    Members(Vec<Member>),
    Usage(Usage),
    Imported { notes: usize, attachments: usize },
    Safety(SafetyCheck),
}

impl OpResult {
    pub fn err(code: &str, message: impl Into<String>) -> OpResult {
        OpResult::Error { code: code.into(), message: message.into() }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Device {
    pub id: SessionId,
    pub label: String,
    pub created_at: i64,
    pub last_seen_at: i64,
    pub current: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Usage {
    pub used_bytes: u64,
    pub quota_bytes: Option<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct SpaceSummary {
    pub id: SpaceId,
    pub name: String,
    pub role: Role,
    pub shared: bool,
    pub rollback: bool,
    pub ready: bool,
}

/// One session in a document's history: one author, no gap over 5 minutes.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct HistorySession {
    /// The last entry in the session; preview and restore use it.
    pub seq: u64,
    pub first_seq: u64,
    pub start: i64,
    pub end: i64,
    pub author: AccountId,
    pub author_name: String,
    pub entries: usize,
    /// Every entry in it carries the author's signature (spec/envelope.md §8.6).
    pub verified: bool,
    /// The name given to this version, if any. A named version ends its
    /// session, so the name always marks the session's last entry.
    pub name: Option<String>,
    /// Lines the session added and removed (blank lines aside); zero for the
    /// space's index.
    pub added: u32,
    pub removed: u32,
}

/// A note as it was, with what changed against the version before.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Preview {
    pub text: String,
    pub spans: Vec<DiffSpan>,
    /// The sections that differ from the version compared with.
    pub sections: Vec<crate::outline::SectionChange>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct DiffSpan {
    pub kind: DiffKind,
    pub text: String,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum DiffKind {
    Same,
    Added,
    Removed,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct SearchHit {
    pub note: LogId,
    pub node: String,
    pub title: String,
    pub path: Vec<String>,
    pub snippet: String,
    /// UTF-16 ranges within `snippet` to highlight.
    pub highlights: Vec<(usize, usize)>,
    pub score: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Member {
    pub account_id: AccountId,
    pub username: String,
    pub role: Role,
    pub is_me: bool,
    /// Safety code to compare out of band (stage 4).
    pub safety_code: String,
    pub verified: bool,
    /// The keys differ from the ones first seen for this account.
    pub key_changed: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct SafetyCheck {
    pub account_id: AccountId,
    pub username: String,
    pub safety_code: String,
    pub known: bool,
    pub key_changed: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct AttachmentInfo {
    pub id: AttachmentId,
    pub name: String,
    pub mime: String,
    pub size: u64,
    pub image: Option<(u32, u32)>,
    /// Still uploading from this device.
    pub uploading: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct NoteInfo {
    pub space: SpaceId,
    pub note: LogId,
    pub node: String,
    pub title: String,
    pub path: Vec<String>,
    pub trashed: bool,
    pub can_write: bool,
}
