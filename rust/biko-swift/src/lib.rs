//! biko-core for Swift (PLAN stage 3), through UniFFI.
//!
//! The Mac app hosts the same sans-IO engine the web app does: it performs the
//! effects (URLSession, a WebSocket task, SQLite via GRDB, a background task for
//! Argon2) and feeds results back. Effects cross as a typed enum so bytes stay
//! bytes; events and query results cross as JSON, decoded with `Codable`.
//! Positions are UTF-16 code units, the unit NSString uses.

use biko_core::doc::index::SortOrder;
use biko_core::doc::md;
use biko_core::doc::text::TextChange;
use biko_core::engine::{
    Clock, ComputeJob, Config, Effect, Engine, Event, HttpBody, Method, OpResult,
};
use biko_core::ids::{AccountId, AttachmentId, LogId, SessionId, SpaceId};
use biko_core::protocol::Role;
use biko_core::template::NoteTemplate;
use serde::Serialize;
use std::sync::{Arc, Mutex};

uniffi::setup_scaffolding!();

#[cfg(feature = "embedded")]
mod local;

#[derive(Debug, uniffi::Error)]
pub enum FfiError {
    Failed { message: String },
}

impl std::fmt::Display for FfiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FfiError::Failed { message } => f.write_str(message),
        }
    }
}

impl std::error::Error for FfiError {}

fn fail(e: impl std::fmt::Display) -> FfiError {
    FfiError::Failed { message: e.to_string() }
}

type R<T> = Result<T, FfiError>;

fn json<T: Serialize>(v: &T) -> String {
    serde_json::to_string(v).unwrap_or_else(|_| "null".into())
}

fn space(s: &str) -> R<SpaceId> {
    SpaceId::from_b64(s).ok_or_else(|| fail("invalid space id"))
}

fn log(s: &str) -> R<LogId> {
    LogId::from_b64(s).ok_or_else(|| fail("invalid note id"))
}

fn account(s: &str) -> R<AccountId> {
    AccountId::from_b64(s).ok_or_else(|| fail("invalid account id"))
}

fn role(s: &str) -> R<Role> {
    Role::parse(s).ok_or_else(|| fail("invalid role"))
}

/// Something the host must do.
#[derive(Debug, uniffi::Enum)]
pub enum FfiEffect {
    Http {
        id: u32,
        method: String,
        path: String,
        token: Option<String>,
        json: Option<String>,
        bytes: Option<Vec<u8>>,
    },
    WsOpen,
    WsSend {
        frame: Vec<u8>,
    },
    WsClose,
    /// Run `run_compute(job)` off the main thread, then call `computed`.
    Compute {
        id: u32,
        job: String,
    },
    Store {
        key: String,
        value: Vec<u8>,
    },
    Remove {
        key: String,
    },
    RemovePrefix {
        prefix: String,
    },
    LoadAll {
        prefix: String,
    },
    Load {
        id: u32,
        key: String,
    },
    /// An `Event`, as JSON.
    Event {
        json: String,
    },
    /// An `OpDone` whose result is bytes (an attachment, an export).
    OpBytes {
        op: u32,
        bytes: Vec<u8>,
    },
}

impl From<Effect> for FfiEffect {
    fn from(e: Effect) -> FfiEffect {
        match e {
            Effect::Http(r) => {
                let method = match r.method {
                    Method::Get => "GET",
                    Method::Post => "POST",
                    Method::Put => "PUT",
                    Method::Delete => "DELETE",
                };
                let (json, bytes) = match r.body {
                    HttpBody::Empty => (None, None),
                    HttpBody::Json(j) => (Some(j), None),
                    HttpBody::Bytes(b) => (None, Some(b)),
                };
                FfiEffect::Http {
                    id: r.id,
                    method: method.into(),
                    path: r.path,
                    token: r.token,
                    json,
                    bytes,
                }
            }
            Effect::WsOpen => FfiEffect::WsOpen,
            Effect::WsSend(frame) => FfiEffect::WsSend { frame },
            Effect::WsClose => FfiEffect::WsClose,
            Effect::Compute { id, job } => FfiEffect::Compute { id, job: json(&job) },
            Effect::Store { key, value } => FfiEffect::Store { key, value },
            Effect::Remove { key } => FfiEffect::Remove { key },
            Effect::RemovePrefix { prefix } => FfiEffect::RemovePrefix { prefix },
            Effect::LoadAll { prefix } => FfiEffect::LoadAll { prefix },
            Effect::Load { id, key } => FfiEffect::Load { id, key },
            Effect::Event(Event::OpDone { op, result: OpResult::Bytes(bytes) }) => {
                FfiEffect::OpBytes { op, bytes }
            }
            Effect::Event(ev) => FfiEffect::Event { json: json(&ev) },
        }
    }
}

#[derive(Debug, uniffi::Record)]
pub struct FfiRecord {
    pub key: String,
    pub value: Vec<u8>,
}

/// Runs a CPU-heavy job (Argon2 during login). Thread-safe; call it off the main thread.
#[uniffi::export]
pub fn run_compute(job: String) -> String {
    match serde_json::from_str::<ComputeJob>(&job) {
        Ok(j) => json(&biko_core::engine::run_compute(&j)),
        Err(e) => json(&e.to_string()),
    }
}

/// A new Secret Key, formatted to show and save (spec/envelope.md §3.1).
#[uniffi::export]
pub fn generate_secret_key() -> String {
    biko_core::crypto::secret_key::SecretKey::new_random().display().to_string()
}

/// A typed Secret Key in its canonical form, or nil if it isn't valid.
#[uniffi::export]
pub fn check_secret_key(key: String) -> Option<String> {
    biko_core::crypto::secret_key::SecretKey::parse(&key).ok().map(|k| k.display().to_string())
}

// ---------------------------------------------------------------- markdown

#[uniffi::export]
pub fn md_enter(text: String, from: u32, to: u32) -> Option<String> {
    md::enter(&text, from as usize, to as usize).map(|e| json(&e))
}

#[uniffi::export]
pub fn md_indent(text: String, from: u32, to: u32, outdent: bool) -> Option<String> {
    md::indent(&text, from as usize, to as usize, outdent).map(|e| json(&e))
}

#[uniffi::export]
pub fn md_toggle_task(text: String, pos: u32) -> Option<String> {
    md::toggle_task(&text, pos as usize).map(|c| json(&c))
}

#[uniffi::export]
pub fn md_toggle_wrap(text: String, from: u32, to: u32, marker: String) -> String {
    json(&md::toggle_wrap(&text, from as usize, to as usize, &marker))
}

#[uniffi::export]
pub fn md_wrap_link(text: String, from: u32, to: u32) -> String {
    json(&md::wrap_link(&text, from as usize, to as usize))
}

/// The constructs in a note with their ranges (spec/markdown.md §5), as JSON.
#[uniffi::export]
pub fn markdown_spans(text: String) -> String {
    json(&biko_core::markdown::spans(&text))
}

/// The note's outline as JSON: `[{level, number, title, slug, from, line}]`,
/// without its title heading.
#[uniffi::export]
pub fn note_outline(text: String) -> String {
    json(&biko_core::outline::outline(&text))
}

/// A heading's link anchor ("Day 2 · Strategy" → `day-2-strategy`).
#[uniffi::export]
pub fn heading_slug(title: String) -> String {
    biko_core::outline::slug(&title)
}

#[uniffi::export]
pub fn word_count(text: String) -> u32 {
    biko_core::outline::word_count(&text)
}

/// Which of the seven person colours an account wears (0–6).
#[uniffi::export]
pub fn person_color(account_id: String) -> u8 {
    AccountId::from_b64(&account_id).map_or(0, |a| biko_core::engine::person_color(&a))
}

/// The notes a new note can start from, as JSON: `[{id, name, body}]`.
#[uniffi::export]
pub fn note_templates() -> String {
    json(&biko_core::engine::templates())
}

/// What a new-note template makes, for its editor's preview, as JSON:
/// `{text, cursor}`. `offset_minutes` is the offset from UTC, east.
#[uniffi::export]
pub fn preview_template(
    title: String,
    body: String,
    folder: String,
    workspace: String,
    now_ms: i64,
    offset_minutes: i32,
) -> String {
    let t = NoteTemplate { title, body };
    let clock = Clock { now: now_ms, offset_minutes };
    json(&biko_core::engine::preview_template(&t, &folder, &workspace, clock))
}

/// What a template editor explains, each with what it makes now, as JSON:
/// `{placeholders: [{text, meaning, example}], formats: [{text, example}],
/// tokens: [{meaning, tokens: [{text, example}]}]}`.
#[uniffi::export]
pub fn template_guide(
    folder: String,
    workspace: String,
    now_ms: i64,
    offset_minutes: i32,
) -> String {
    let clock = Clock { now: now_ms, offset_minutes };
    json(&biko_core::engine::template_guide(&folder, &workspace, clock))
}

#[uniffi::export]
pub fn note_title(text: String) -> Option<String> {
    biko_core::doc::title::leading_heading(&text).map(|h| h.title)
}

#[uniffi::export]
pub fn image_size(bytes: Vec<u8>) -> Option<Vec<u32>> {
    biko_core::export::image_size(&bytes).map(|(w, h)| vec![w, h])
}

// ---------------------------------------------------------------- the engine

#[derive(uniffi::Object)]
pub struct BikoEngine {
    inner: Mutex<Engine>,
}

impl BikoEngine {
    fn with<T>(&self, f: impl FnOnce(&mut Engine) -> T) -> T {
        let mut g = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        f(&mut g)
    }
}

#[uniffi::export]
impl BikoEngine {
    #[uniffi::constructor]
    pub fn new(device_label: String) -> Arc<Self> {
        let clock = Box::new(|| {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis() as i64)
                .unwrap_or(0)
        });
        let cfg = Config { device_label, ..Config::default() };
        Arc::new(BikoEngine { inner: Mutex::new(Engine::new(cfg, clock)) })
    }

    pub fn take_effects(&self) -> Vec<FfiEffect> {
        self.with(|e| e.take_effects()).into_iter().map(FfiEffect::from).collect()
    }

    pub fn http_response(&self, id: u32, status: u16, body: Vec<u8>) {
        self.with(|e| e.http_response(id, status, body));
    }

    pub fn http_failed(&self, id: u32) {
        self.with(|e| e.http_failed(id));
    }

    pub fn ws_opened(&self) {
        self.with(|e| e.ws_opened());
    }

    pub fn ws_message(&self, frame: Vec<u8>) {
        self.with(|e| e.ws_message(&frame));
    }

    pub fn ws_closed(&self, code: Option<u16>) {
        self.with(|e| match code {
            Some(c) => e.ws_closed_code(c),
            None => e.ws_closed(),
        });
    }

    pub fn computed(&self, id: u32, result: String) -> R<()> {
        let r = serde_json::from_str(&result).map_err(fail)?;
        self.with(|e| e.computed(id, r));
        Ok(())
    }

    pub fn records_loaded(&self, records: Vec<FfiRecord>) {
        self.with(|e| e.records_loaded(records.into_iter().map(|r| (r.key, r.value)).collect()));
    }

    pub fn loaded(&self, id: u32, value: Option<Vec<u8>>) {
        self.with(|e| e.loaded(id, value));
    }

    pub fn tick(&self) {
        self.with(|e| e.tick());
    }

    pub fn next_wakeup(&self) -> Option<i64> {
        self.with(|e| e.next_wakeup())
    }

    pub fn flush_now(&self) {
        self.with(|e| e.flush_now());
    }

    pub fn reconnect(&self) {
        self.with(|e| e.reconnect());
    }

    // ------------------------------------------------------------ auth

    pub fn sign_up(
        &self,
        op: u32,
        username: String,
        password: String,
        secret_key: Option<String>,
        invite: Option<String>,
        stay: bool,
    ) {
        self.with(|e| e.sign_up(op, &username, &password, secret_key.as_deref(), invite, stay));
    }

    pub fn sign_in(
        &self,
        op: u32,
        username: String,
        password: String,
        secret_key: Option<String>,
        stay: bool,
    ) {
        self.with(|e| e.sign_in(op, &username, &password, secret_key.as_deref(), stay));
    }

    pub fn resume(
        &self,
        account_id: String,
        username: String,
        token: String,
        account_key: Vec<u8>,
    ) -> R<()> {
        let a = account(&account_id)?;
        self.with(|e| e.resume(a, &username, &token, &account_key));
        Ok(())
    }

    pub fn lock(&self) {
        self.with(|e| e.lock());
    }

    /// Lock, keeping the session for a Touch ID unlock.
    pub fn lock_keeping_session(&self) {
        self.with(|e| e.lock_keeping_session());
    }

    pub fn sign_out(&self, op: u32) {
        self.with(|e| e.sign_out(op));
    }

    /// Changes the password and/or the Secret Key.
    pub fn change_password(
        &self,
        op: u32,
        current: String,
        current_secret: Option<String>,
        new: String,
        new_secret: Option<String>,
    ) {
        self.with(|e| {
            e.change_password(op, &current, current_secret.as_deref(), &new, new_secret.as_deref())
        });
    }

    pub fn is_unlocked(&self) -> bool {
        self.with(|e| e.is_unlocked())
    }

    pub fn username(&self) -> Option<String> {
        self.with(|e| e.username())
    }

    pub fn account_id(&self) -> Option<String> {
        self.with(|e| e.account_id().map(|a| a.to_b64()))
    }

    pub fn sessions(&self, op: u32) {
        self.with(|e| e.sessions(op));
    }

    pub fn revoke_session(&self, op: u32, id: String) -> R<()> {
        let id = SessionId::from_b64(&id).ok_or_else(|| fail("invalid session id"))?;
        self.with(|e| e.revoke_session(op, &id));
        Ok(())
    }

    // ------------------------------------------------------------ queries (JSON)

    pub fn spaces(&self) -> String {
        self.with(|e| json(&e.spaces()))
    }

    pub fn tree(&self, space_id: String) -> R<String> {
        let s = space(&space_id)?;
        Ok(self.with(|e| json(&e.tree(&s))))
    }

    pub fn trash(&self, space_id: String) -> R<String> {
        let s = space(&space_id)?;
        Ok(self.with(|e| json(&e.trash(&s))))
    }

    pub fn note_info(&self, space_id: String, note: String) -> R<String> {
        let (s, n) = (space(&space_id)?, log(&note)?);
        Ok(self.with(|e| json(&e.note_info(&s, &n))))
    }

    pub fn note_text(&self, space_id: String, note: String) -> R<Option<String>> {
        let (s, n) = (space(&space_id)?, log(&note)?);
        Ok(self.with(|e| e.note_text(&s, &n)))
    }

    pub fn last_open(&self, space_id: String) -> R<Option<String>> {
        let s = space(&space_id)?;
        Ok(self.with(|e| e.last_open(&s).map(|l| l.to_b64())))
    }

    pub fn pref(&self, key: String) -> Option<String> {
        self.with(|e| e.pref(&key))
    }

    pub fn set_pref(&self, key: String, value: String) {
        self.with(|e| e.set_pref(&key, &value));
    }

    pub fn usage(&self) -> String {
        self.with(|e| json(&e.usage()))
    }

    pub fn sync_status(&self) -> String {
        self.with(|e| json(&e.sync_status()))
    }

    pub fn search(&self, space_id: String, query: String) -> R<String> {
        let s = space(&space_id)?;
        Ok(self.with(|e| json(&e.search(&s, &query))))
    }

    pub fn quick_open(&self, space_id: String, query: String) -> R<String> {
        let s = space(&space_id)?;
        Ok(self.with(|e| json(&e.quick_open(&s, &query))))
    }

    pub fn attachment_info(&self, space_id: String, id: String) -> R<String> {
        let s = space(&space_id)?;
        let a = AttachmentId::from_b64(&id).ok_or_else(|| fail("invalid attachment id"))?;
        Ok(self.with(|e| json(&e.attachment_info(&s, &a))))
    }

    pub fn history_preview(
        &self,
        space_id: String,
        note: String,
        seq: u64,
        base_seq: u64,
    ) -> R<String> {
        let (s, n) = (space(&space_id)?, log(&note)?);
        self.with(|e| e.history_preview(&s, &n, seq, base_seq)).map(|p| json(&p)).map_err(fail)
    }

    /// Names the version after entry `seq` (an empty name removes it).
    pub fn name_version(&self, space_id: String, note: String, seq: u64, name: String) -> R<()> {
        let (s, n) = (space(&space_id)?, log(&note)?);
        self.with(|e| e.name_version(&s, &n, seq, &name)).map_err(fail)
    }

    /// The pinned node IDs of a space as JSON, in order.
    pub fn pins(&self, space_id: String) -> R<String> {
        let s = space(&space_id)?;
        Ok(self.with(|e| json(&e.pins(&s))))
    }

    pub fn pin_node(&self, space_id: String, node: String) -> R<()> {
        let s = space(&space_id)?;
        self.with(|e| e.pin_node(&s, &node)).map_err(fail)
    }

    pub fn unpin_node(&self, space_id: String, node: String) -> R<()> {
        let s = space(&space_id)?;
        self.with(|e| e.unpin_node(&s, &node)).map_err(fail)
    }

    pub fn move_pin(&self, space_id: String, node: String, to: u32) -> R<()> {
        let s = space(&space_id)?;
        self.with(|e| e.move_pin(&s, &node, to as usize)).map_err(fail)
    }

    pub fn mark_seen(&self, space_id: String, note: String) -> R<()> {
        let (s, n) = (space(&space_id)?, log(&note)?);
        self.with(|e| e.mark_seen(&s, &n));
        Ok(())
    }

    /// `[{note, words, preview}]` as JSON for the given note IDs.
    pub fn note_stats(&self, space_id: String, notes: Vec<String>) -> R<String> {
        let s = space(&space_id)?;
        let notes: Vec<LogId> = notes.iter().map(|n| log(n)).collect::<R<_>>()?;
        Ok(self.with(|e| json(&e.note_stats(&s, &notes))))
    }

    /// Who last wrote each line, as JSON: `[{account, name, me, at}]`.
    pub fn blame(&self, space_id: String, note: String) -> R<String> {
        let (s, n) = (space(&space_id)?, log(&note)?);
        self.with(|e| e.blame(&s, &n)).map(|b| json(&b)).map_err(fail)
    }

    pub fn index_preview(&self, space_id: String, seq: u64) -> R<String> {
        let s = space(&space_id)?;
        self.with(|e| e.index_preview(&s, seq)).map(|p| json(&p)).map_err(fail)
    }

    // ------------------------------------------------------------ spaces and tree

    pub fn create_space(&self, op: u32, name: String) -> Option<String> {
        self.with(|e| e.create_space(op, &name)).map(|s| s.to_b64())
    }

    pub fn rename_space(&self, space_id: String, name: String) -> R<()> {
        let s = space(&space_id)?;
        self.with(|e| e.rename_space(&s, &name)).map_err(fail)
    }

    pub fn delete_space(&self, op: u32, space_id: String) -> R<()> {
        let s = space(&space_id)?;
        self.with(|e| e.delete_space(op, &s));
        Ok(())
    }

    pub fn move_space(&self, space_id: String, to: u32) -> R<()> {
        let s = space(&space_id)?;
        self.with(|e| e.move_space(&s, to as usize));
        Ok(())
    }

    pub fn refresh(&self, op: u32) {
        self.with(|e| e.refresh(op));
    }

    pub fn refresh_usage(&self, op: u32) {
        self.with(|e| e.refresh_usage(op));
    }

    /// Returns `{"node": …, "note": …}`.
    pub fn create_note(
        &self,
        space_id: String,
        parent: Option<String>,
        before: Option<String>,
    ) -> R<String> {
        let s = space(&space_id)?;
        let (node, note) =
            self.with(|e| e.create_note(&s, parent.as_deref(), before.as_deref())).map_err(fail)?;
        Ok(json(&serde_json::json!({ "node": node, "note": note.to_b64() })))
    }

    /// Returns `{"node": …, "note": …}`.
    pub fn create_note_with_text(
        &self,
        space_id: String,
        parent: Option<String>,
        before: Option<String>,
        text: String,
    ) -> R<String> {
        let s = space(&space_id)?;
        let (node, note) = self
            .with(|e| e.create_note_with_text(&s, parent.as_deref(), before.as_deref(), &text))
            .map_err(fail)?;
        Ok(json(&serde_json::json!({ "node": node, "note": note.to_b64() })))
    }

    /// A folder's sort order and new-note template (the workspace's top level
    /// for no folder), as JSON: what it sets, and what applies from where.
    pub fn folder_settings(&self, space_id: String, folder: Option<String>) -> R<String> {
        let s = space(&space_id)?;
        self.with(|e| e.folder_settings(&s, folder.as_deref())).map(|v| json(&v)).map_err(fail)
    }

    /// Sets a folder's own sort order (`manual`, `name_asc`, `name_desc`,
    /// `created_desc`, `created_asc`, `changed_desc`); none goes back to the
    /// one above.
    pub fn set_folder_sort(
        &self,
        space_id: String,
        folder: Option<String>,
        sort: Option<String>,
    ) -> R<()> {
        let s = space(&space_id)?;
        let sort = match sort {
            Some(x) => Some(SortOrder::parse(&x).ok_or_else(|| fail("invalid sort order"))?),
            None => None,
        };
        self.with(|e| e.set_folder_sort(&s, folder.as_deref(), sort)).map_err(fail)
    }

    /// Sets a folder's own new-note template; no title and no body (both
    /// `None`) go back to the one above.
    pub fn set_folder_template(
        &self,
        space_id: String,
        folder: Option<String>,
        title: Option<String>,
        body: Option<String>,
    ) -> R<()> {
        let s = space(&space_id)?;
        let t = (title.is_some() || body.is_some()).then(|| NoteTemplate {
            title: title.unwrap_or_default(),
            body: body.unwrap_or_default(),
        });
        self.with(|e| e.set_folder_template(&s, folder.as_deref(), t.as_ref())).map_err(fail)
    }

    /// The text a new note in `parent` starts with, as JSON `{text, cursor}`,
    /// or `None` when no template applies there. `title` replaces the
    /// template's.
    pub fn new_note_text(
        &self,
        space_id: String,
        parent: Option<String>,
        title: Option<String>,
        now_ms: i64,
        offset_minutes: i32,
    ) -> R<Option<String>> {
        let s = space(&space_id)?;
        let clock = Clock { now: now_ms, offset_minutes };
        self.with(|e| e.new_note_text(&s, parent.as_deref(), title.as_deref(), clock))
            .map(|t| t.map(|t| json(&t)))
            .map_err(fail)
    }

    /// Returns the copy's `{"node": …, "note": …}`.
    pub fn duplicate_note(&self, space_id: String, node: String) -> R<String> {
        let s = space(&space_id)?;
        let (node, note) = self.with(|e| e.duplicate_note(&s, &node)).map_err(fail)?;
        Ok(json(&serde_json::json!({ "node": node, "note": note.to_b64() })))
    }

    pub fn create_folder(
        &self,
        space_id: String,
        parent: Option<String>,
        before: Option<String>,
        name: String,
    ) -> R<String> {
        let s = space(&space_id)?;
        self.with(|e| e.create_folder(&s, parent.as_deref(), before.as_deref(), &name))
            .map_err(fail)
    }

    pub fn rename_node(&self, space_id: String, node: String, name: String) -> R<()> {
        let s = space(&space_id)?;
        self.with(|e| e.rename_node(&s, &node, &name)).map_err(fail)
    }

    pub fn move_node(
        &self,
        space_id: String,
        node: String,
        parent: Option<String>,
        before: Option<String>,
    ) -> R<()> {
        let s = space(&space_id)?;
        self.with(|e| e.move_node(&s, &node, parent.as_deref(), before.as_deref())).map_err(fail)
    }

    pub fn trash_node(&self, space_id: String, node: String) -> R<()> {
        let s = space(&space_id)?;
        self.with(|e| e.trash_node(&s, &node)).map_err(fail)
    }

    pub fn restore_node(&self, space_id: String, node: String) -> R<()> {
        let s = space(&space_id)?;
        self.with(|e| e.restore_node(&s, &node)).map_err(fail)
    }

    pub fn delete_node(&self, space_id: String, node: String) -> R<()> {
        let s = space(&space_id)?;
        self.with(|e| e.delete_node(&s, &node)).map_err(fail)
    }

    // ------------------------------------------------------------ notes

    pub fn open_note(&self, space_id: String, note: String) -> R<String> {
        let (s, n) = (space(&space_id)?, log(&note)?);
        self.with(|e| e.open_note(&s, &n)).map_err(fail)
    }

    pub fn close_note(&self, space_id: String, note: String) -> R<()> {
        let (s, n) = (space(&space_id)?, log(&note)?);
        self.with(|e| e.close_note(&s, &n));
        Ok(())
    }

    /// `changes`: JSON `[{from, to, insert}]`, UTF-16, original coordinates.
    pub fn apply_local(&self, space_id: String, note: String, changes: String) -> R<()> {
        let (s, n) = (space(&space_id)?, log(&note)?);
        let changes: Vec<TextChange> = serde_json::from_str(&changes).map_err(fail)?;
        self.with(|e| e.apply_local(&s, &n, &changes)).map_err(fail)
    }

    pub fn set_presence(&self, space_id: String, note: String, anchor: u32, head: u32) -> R<()> {
        let (s, n) = (space(&space_id)?, log(&note)?);
        self.with(|e| e.set_presence(&s, &n, anchor as usize, head as usize));
        Ok(())
    }

    pub fn add_attachment(
        &self,
        space_id: String,
        name: String,
        mime: String,
        bytes: Vec<u8>,
        width: Option<u32>,
        height: Option<u32>,
    ) -> R<String> {
        let s = space(&space_id)?;
        let image = width.zip(height).or_else(|| biko_core::export::image_size(&bytes));
        self.with(|e| e.add_attachment(&s, &name, &mime, &bytes, image))
            .map(|a| a.to_b64())
            .map_err(fail)
    }

    pub fn get_attachment(&self, op: u32, space_id: String, id: String) -> R<()> {
        let s = space(&space_id)?;
        let a = AttachmentId::from_b64(&id).ok_or_else(|| fail("invalid attachment id"))?;
        self.with(|e| e.get_attachment(op, &s, &a));
        Ok(())
    }

    // ------------------------------------------------------------ history

    pub fn history(&self, op: u32, space_id: String, note: Option<String>) -> R<()> {
        let s = space(&space_id)?;
        let n = note.as_deref().map(log).transpose()?;
        self.with(|e| e.history(op, &s, n));
        Ok(())
    }

    pub fn restore_version(&self, space_id: String, note: String, seq: u64) -> R<()> {
        let (s, n) = (space(&space_id)?, log(&note)?);
        self.with(|e| e.restore_version(&s, &n, seq)).map_err(fail)
    }

    pub fn restore_node_version(&self, space_id: String, seq: u64, node: String) -> R<()> {
        let s = space(&space_id)?;
        self.with(|e| e.restore_node_version(&s, seq, &node)).map_err(fail)
    }

    // ------------------------------------------------------------ export and import

    pub fn export_space(&self, op: u32, space_id: String) -> R<()> {
        let s = space(&space_id)?;
        self.with(|e| e.export_space(op, &s));
        Ok(())
    }

    pub fn import_files(
        &self,
        op: u32,
        space_id: String,
        parent: Option<String>,
        files: Vec<FfiRecord>,
    ) -> R<()> {
        let s = space(&space_id)?;
        let files = files.into_iter().map(|r| (r.key, r.value)).collect();
        self.with(|e| e.import_files(op, &s, parent.as_deref(), files));
        Ok(())
    }

    pub fn run_maintenance(&self) {
        self.with(|e| e.run_maintenance());
    }

    // ------------------------------------------------------------ sharing

    pub fn members(&self, op: u32, space_id: String) -> R<()> {
        let s = space(&space_id)?;
        self.with(|e| e.members(op, &s));
        Ok(())
    }

    pub fn check_user(&self, op: u32, username: String) {
        self.with(|e| e.check_user(op, &username));
    }

    pub fn add_member(
        &self,
        op: u32,
        space_id: String,
        username: String,
        role_name: String,
    ) -> R<()> {
        let (s, r) = (space(&space_id)?, role(&role_name)?);
        self.with(|e| e.add_member(op, &s, &username, r));
        Ok(())
    }

    pub fn remove_member(&self, op: u32, space_id: String, account_id: String) -> R<()> {
        let (s, a) = (space(&space_id)?, account(&account_id)?);
        self.with(|e| e.remove_member(op, &s, &a));
        Ok(())
    }

    pub fn set_role(
        &self,
        op: u32,
        space_id: String,
        account_id: String,
        role_name: String,
    ) -> R<()> {
        let (s, a, r) = (space(&space_id)?, account(&account_id)?, role(&role_name)?);
        self.with(|e| e.set_role(op, &s, &a, r));
        Ok(())
    }

    /// Pins the member's keys as verified if they still give `safety_code`.
    pub fn verify_member(
        &self,
        space_id: String,
        account_id: String,
        safety_code: String,
    ) -> R<bool> {
        let (s, a) = (space(&space_id)?, account(&account_id)?);
        Ok(self.with(|e| e.verify_member(&s, &a, &safety_code)))
    }
}
