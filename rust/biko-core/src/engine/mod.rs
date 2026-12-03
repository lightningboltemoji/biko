//! A host drains [`Effect`]s with [`Engine::take_effects`] after every call,
//! performs them in order, and feeds results back through the `http_response`,
//! `ws_*`, `computed`, `records_loaded` and `loaded` methods. It also calls
//! [`Engine::tick`] no later than [`Engine::next_wakeup`].

mod account;
pub mod activity;
mod auth;
mod blobs;
mod exporting;
mod history;
mod log;
mod ops;
pub mod organize;
mod search;
mod share;
mod space;
pub mod store;
mod sync;
pub mod types;

pub use account::Account;
pub use activity::{LineAuthor, person_color};
pub use organize::{
    Clock, FolderSettingsView, NoteStats, SettingSource, Template, arrange, natural_cmp,
    preview_template, template_guide, templates,
};
pub use types::*;

use crate::ids::{AccountId, AttachmentId, BlobId, LogId, SpaceId};
use crate::opaque;
use crate::payload::ChunkRef;
use crate::protocol::{Checkpoint, ErrorBody, Role};
use serde::Serialize;
use std::collections::HashMap;
use zeroize::Zeroizing;

pub use log::{FLUSH_IDLE_MS, FLUSH_MAX_MS, SNAPSHOT_BYTES, SNAPSHOT_ENTRIES};
pub use search::fuzzy_score;

pub const CLIENT_VERSION: &str = concat!("biko-core/", env!("CARGO_PKG_VERSION"));

pub fn run_compute(job: &ComputeJob) -> ComputeResult {
    match job {
        ComputeJob::LoginFinish { state, input, response } => {
            match opaque::login_finish(state, input, response) {
                Ok(f) => ComputeResult::Login {
                    ok: true,
                    finalization: f.finalization,
                    export_key: f.export_key,
                },
                Err(_) => {
                    ComputeResult::Login { ok: false, finalization: vec![], export_key: vec![] }
                }
            }
        }
        ComputeJob::RegistrationFinish { state, input, response } => {
            match opaque::registration_finish(state, input, response) {
                Ok(f) => ComputeResult::Registration {
                    ok: true,
                    upload: f.upload,
                    export_key: f.export_key,
                },
                Err(_) => {
                    ComputeResult::Registration { ok: false, upload: vec![], export_key: vec![] }
                }
            }
        }
    }
}

#[derive(Clone, Debug)]
pub struct Config {
    pub device_label: String,
    pub client_version: String,
}

impl Default for Config {
    fn default() -> Self {
        Config { device_label: "Unknown device".into(), client_version: CLIENT_VERSION.into() }
    }
}

#[derive(Clone, Debug)]
pub(crate) enum JobKind {
    Checkpoint { log: LogId, checkpoint: Checkpoint },
    SnapshotChunks { log: LogId, covered_seq: u64 },
    EntryChunks { log: LogId, seq: u64 },
    Attachment { op: OpId },
    Export { export: u32, attachment: AttachmentId },
}

pub(crate) struct BlobJob {
    pub space: SpaceId,
    pub kind: JobKind,
    pub blobs: Vec<BlobId>,
    pub chunk_ref: Option<ChunkRef>,
    pub data: Vec<Option<Vec<u8>>>,
    pub failed: bool,
}

pub(crate) enum Pending {
    SignupStart {
        op: OpId,
        username: String,
        input: Zeroizing<Vec<u8>>,
        invite: Option<String>,
        stay: bool,
        state: Vec<u8>,
    },
    SignupFinish {
        op: OpId,
        unlock: Box<account::Unlocking>,
    },
    LoginStart {
        op: OpId,
        username: String,
        input: Zeroizing<Vec<u8>>,
        stay: bool,
        state: Vec<u8>,
        purpose: LoginPurpose,
    },
    LoginFinish {
        op: OpId,
        username: String,
        stay: bool,
        export_key: Vec<u8>,
        with_secret: bool,
    },
    Reauth {
        op: OpId,
        new_input: Zeroizing<Vec<u8>>,
    },
    PasswordStart {
        op: OpId,
        new_input: Zeroizing<Vec<u8>>,
        state: Vec<u8>,
    },
    PasswordFinish {
        op: OpId,
        key_bundle: Vec<u8>,
    },
    Logout {
        op: OpId,
    },
    Sessions {
        op: OpId,
    },
    RevokeSession {
        op: OpId,
    },
    PutLabel,
    Me {
        op: Option<OpId>,
        unlocking: bool,
    },
    Spaces {
        op: Option<OpId>,
        generation: u64,
    },
    CreateSpace {
        op: Option<OpId>,
        space: SpaceId,
    },
    DeleteSpace {
        op: OpId,
        space: SpaceId,
    },
    Changes {
        space: SpaceId,
        full: bool,
        /// Each log's `last_seq` when asked: the answer can't be behind it.
        asked_at: HashMap<LogId, u64>,
    },
    Entries {
        space: SpaceId,
        log: LogId,
        after: u64,
    },
    BlobGet {
        job: u32,
        index: usize,
    },
    BlobPut {
        space: SpaceId,
        blob: BlobId,
        purpose: PutPurpose,
    },
    BlobsMissing {
        space: SpaceId,
        purpose: PutPurpose,
        blobs: Vec<BlobId>,
    },
    BlobDelete {
        space: SpaceId,
        blob: BlobId,
    },
    PutCheckpoint {
        space: SpaceId,
        log: LogId,
        checkpoint: Checkpoint,
        old: Option<BlobId>,
    },
    DeleteLog,
    HistoryEntries {
        op: OpId,
        space: SpaceId,
        log: LogId,
    },
    UserKeys {
        op: OpId,
        space: Option<SpaceId>,
        role: Role,
        verify_only: bool,
    },
    Members {
        op: Option<OpId>,
        space: SpaceId,
        rotate: bool,
    },
    AddMember {
        op: OpId,
        space: SpaceId,
        account: AccountId,
    },
    RemoveMember {
        op: OpId,
        space: SpaceId,
        account: crate::ids::AccountId,
    },
    SetRole {
        op: OpId,
        space: SpaceId,
    },
    RotateKeys {
        op: Option<OpId>,
        space: SpaceId,
        epoch: u32,
        key: crate::crypto::Key32,
    },
}

#[derive(Clone, Debug)]
pub(crate) enum LoginPurpose {
    /// `with_secret`: a Secret Key was given, so failures mention it.
    SignIn {
        with_secret: bool,
    },
    PasswordCheck {
        new_input: Zeroizing<Vec<u8>>,
    },
}

#[derive(Clone, Debug)]
pub(crate) enum PutPurpose {
    Snapshot { log: LogId, checkpoint: Checkpoint, old: Option<BlobId> },
    Entry { log: LogId, client_id: crate::ids::ClientEntryId },
    Attachment { attachment: AttachmentId },
}

pub(crate) enum ComputeFor {
    Login { op: OpId, username: String, stay: bool, purpose: LoginPurpose, login_id: String },
    Signup { op: OpId, username: String, invite: Option<String>, stay: bool },
    PasswordChange { op: OpId },
}

pub(crate) enum LoadFor {
    Blob { job: u32, index: usize },
}

/// Everything the engine shares between its parts, apart from the account.
pub(crate) struct Io {
    pub fx: Vec<Effect>,
    pub next_id: u32,
    pub pending: HashMap<u32, Pending>,
    pub computes: HashMap<u32, ComputeFor>,
    pub loads: HashMap<u32, LoadFor>,
    pub jobs: HashMap<u32, BlobJob>,
    pub cfg: Config,
}

impl Io {
    pub fn id(&mut self) -> u32 {
        self.next_id = self.next_id.wrapping_add(1).max(1);
        self.next_id
    }

    pub fn emit(&mut self, e: Event) {
        self.fx.push(Effect::Event(e));
    }

    pub fn done(&mut self, op: OpId, result: OpResult) {
        if op != 0 {
            self.emit(Event::OpDone { op, result });
        }
    }

    pub fn http(
        &mut self,
        method: Method,
        path: String,
        token: Option<&str>,
        body: HttpBody,
        p: Pending,
    ) -> u32 {
        let id = self.id();
        self.pending.insert(id, p);
        self.fx.push(Effect::Http(HttpRequest {
            id,
            method,
            path,
            token: token.map(str::to_string),
            body,
        }));
        id
    }

    pub fn json<T: Serialize>(v: &T) -> HttpBody {
        HttpBody::Json(serde_json::to_string(v).expect("bodies serialize"))
    }

    pub fn store(&mut self, key: String, value: Vec<u8>) {
        self.fx.push(Effect::Store { key, value });
    }

    pub fn remove(&mut self, key: String) {
        self.fx.push(Effect::Remove { key });
    }

    pub fn remove_prefix(&mut self, prefix: String) {
        self.fx.push(Effect::RemovePrefix { prefix });
    }

    pub fn compute(&mut self, job: ComputeJob, f: ComputeFor) {
        let id = self.id();
        self.computes.insert(id, f);
        self.fx.push(Effect::Compute { id, job });
    }

    pub fn load(&mut self, key: String, f: LoadFor) {
        let id = self.id();
        self.loads.insert(id, f);
        self.fx.push(Effect::Load { id, key });
    }

    pub fn reset(&mut self) {
        self.pending.clear();
        self.computes.clear();
        self.loads.clear();
        self.jobs.clear();
    }
}

pub(crate) struct Response {
    pub status: u16,
    pub body: Vec<u8>,
}

impl Response {
    pub fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }

    pub fn parse<T: serde::de::DeserializeOwned>(&self) -> Option<T> {
        serde_json::from_slice(&self.body).ok()
    }

    pub fn error(&self) -> (String, String) {
        match serde_json::from_slice::<ErrorBody>(&self.body) {
            Ok(e) => (e.error.as_str().to_string(), e.message),
            Err(_) if self.status == 0 => ("network".into(), "Can't reach the server.".into()),
            Err(_) => ("http".into(), format!("The server answered {}.", self.status)),
        }
    }

    pub fn op_error(&self) -> OpResult {
        let (code, message) = self.error();
        OpResult::Error { code, message }
    }
}

pub struct Engine {
    clock: Box<dyn Fn() -> i64 + Send>,
    pub(crate) io: Io,
    pub(crate) account: Option<Box<Account>>,
    pub(crate) unlocking: Option<Box<account::Unlocking>>,
    /// Records loaded while waiting for `/me` during an unlock.
    pub(crate) pending_records: Option<Vec<(String, Vec<u8>)>>,
}

impl Engine {
    /// `clock` returns milliseconds since the Unix epoch.
    pub fn new(cfg: Config, clock: Box<dyn Fn() -> i64 + Send>) -> Engine {
        Engine {
            clock,
            io: Io {
                fx: Vec::new(),
                next_id: 0,
                pending: HashMap::new(),
                computes: HashMap::new(),
                loads: HashMap::new(),
                jobs: HashMap::new(),
                cfg,
            },
            account: None,
            unlocking: None,
            pending_records: None,
        }
    }

    pub fn now(&self) -> i64 {
        (self.clock)()
    }

    pub fn take_effects(&mut self) -> Vec<Effect> {
        std::mem::take(&mut self.io.fx)
    }

    pub fn is_unlocked(&self) -> bool {
        self.account.is_some()
    }

    pub fn account_id(&self) -> Option<crate::ids::AccountId> {
        self.account.as_ref().map(|a| a.id)
    }

    pub fn username(&self) -> Option<String> {
        self.account.as_ref().map(|a| a.username.clone())
    }

    // ------------------------------------------------------------ inputs

    pub fn http_response(&mut self, id: u32, status: u16, body: Vec<u8>) {
        let Some(p) = self.io.pending.remove(&id) else { return };
        let now = self.now();
        self.on_response(p, Response { status, body }, now);
    }

    /// The request never got an answer (network failure).
    pub fn http_failed(&mut self, id: u32) {
        self.http_response(id, 0, Vec::new());
    }

    pub fn computed(&mut self, id: u32, result: ComputeResult) {
        let Some(f) = self.io.computes.remove(&id) else { return };
        self.on_computed(f, result);
    }

    pub fn records_loaded(&mut self, records: Vec<(String, Vec<u8>)>) {
        self.finish_unlock(records);
    }

    pub fn loaded(&mut self, id: u32, value: Option<Vec<u8>>) {
        let Some(LoadFor::Blob { job, index }) = self.io.loads.remove(&id) else { return };
        let now = self.now();
        self.blob_loaded(job, index, value, now);
    }

    pub fn ws_opened(&mut self) {
        let now = self.now();
        let Engine { io, account, .. } = self;
        if let Some(a) = account {
            a.ws_opened(io, now);
        }
    }

    pub fn ws_message(&mut self, frame: &[u8]) {
        let now = self.now();
        let Some(msg) = crate::protocol::ServerMsg::decode(frame) else { return };
        self.on_server_msg(msg, now);
    }

    pub fn ws_closed_code(&mut self, code: u16) {
        if code == crate::protocol::CLOSE_BAD_TOKEN && self.account.is_some() {
            return self.session_ended();
        }
        self.ws_closed();
    }

    pub fn ws_closed(&mut self) {
        let now = self.now();
        let Engine { io, account, .. } = self;
        if let Some(a) = account {
            a.ws_closed(io, now);
        }
    }

    /// The network came back: reconnect now instead of waiting out the backoff.
    pub fn reconnect(&mut self) {
        let now = self.now();
        let Engine { io, account, .. } = self;
        if let Some(a) = account
            && matches!(a.socket, account::Socket::Closed { .. })
        {
            a.socket = account::Socket::Closed { retry_at: now, attempts: 0 };
            a.tick(io, now);
        }
    }

    pub fn tick(&mut self) {
        let now = self.now();
        let Engine { io, account, .. } = self;
        if let Some(a) = account {
            a.tick(io, now);
        }
    }

    /// Milliseconds since the epoch.
    pub fn next_wakeup(&self) -> Option<i64> {
        self.account.as_ref().map(|a| a.next_wakeup(self.now()))
    }

    /// Call before the page or app goes away.
    pub fn flush_now(&mut self) {
        let now = self.now();
        let Engine { io, account, .. } = self;
        if let Some(a) = account {
            a.flush_all(io, now, true);
        }
    }

    fn on_response(&mut self, p: Pending, r: Response, now: i64) {
        match p {
            Pending::SignupStart { .. }
            | Pending::SignupFinish { .. }
            | Pending::LoginStart { .. }
            | Pending::LoginFinish { .. }
            | Pending::Reauth { .. }
            | Pending::PasswordStart { .. }
            | Pending::PasswordFinish { .. }
            | Pending::Logout { .. }
            | Pending::Me { unlocking: true, .. } => self.on_auth_response(p, r, now),
            other => {
                if r.status == 401 {
                    self.session_ended();
                    return;
                }
                let Engine { io, account, .. } = self;
                if let Some(a) = account {
                    a.on_response(io, other, r, now);
                }
            }
        }
    }

    fn on_server_msg(&mut self, msg: crate::protocol::ServerMsg, now: i64) {
        let Engine { io, account, .. } = self;
        if let Some(a) = account {
            a.on_server_msg(io, msg, now);
        }
    }

    fn blob_loaded(&mut self, job: u32, index: usize, value: Option<Vec<u8>>, now: i64) {
        let Engine { io, account, .. } = self;
        if let Some(a) = account {
            a.blob_loaded(io, job, index, value, now);
        }
    }

    pub(crate) fn with_account<R>(
        &mut self,
        f: impl FnOnce(&mut Account, &mut Io, i64) -> R,
    ) -> Option<R> {
        let now = self.now();
        let Engine { io, account, .. } = self;
        account.as_mut().map(|a| f(a, io, now))
    }
}

#[cfg(test)]
mod tests;
