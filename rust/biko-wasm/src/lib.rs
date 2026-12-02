//! biko-core for the browser (PLAN §4.3).
//!
//! The web app never parses frames or touches keys itself: it performs the
//! effects the engine asks for (fetch, WebSocket, IndexedDB, a Worker for
//! Argon2) and feeds results back. Identifiers cross the boundary as base64url
//! strings, byte strings as `Uint8Array`.

use biko_core::doc::index::SortOrder;
use biko_core::doc::md;
use biko_core::doc::text::TextChange;
use biko_core::engine::{Clock, ComputeJob, ComputeResult, Config, Engine};
use biko_core::ids::{AccountId, AttachmentId, LogId, SessionId, SpaceId};
use biko_core::protocol::Role;
use biko_core::template::NoteTemplate;
use serde::Serialize;
use wasm_bindgen::prelude::*;

fn to_js<T: Serialize + ?Sized>(v: &T) -> JsValue {
    let s = serde_wasm_bindgen::Serializer::new().serialize_maps_as_objects(true);
    v.serialize(&s).unwrap_or(JsValue::NULL)
}

fn err(e: impl std::fmt::Display) -> JsError {
    JsError::new(&e.to_string())
}

fn space(s: &str) -> Result<SpaceId, JsError> {
    SpaceId::from_b64(s).ok_or_else(|| err("invalid space id"))
}

fn log(s: &str) -> Result<LogId, JsError> {
    LogId::from_b64(s).ok_or_else(|| err("invalid note id"))
}

fn role(s: &str) -> Result<Role, JsError> {
    Role::parse(s).ok_or_else(|| err("invalid role"))
}

/// A node made by `createNote` and friends.
#[derive(Serialize)]
struct Created {
    node: String,
    note: String,
}

#[wasm_bindgen(start)]
pub fn start() {
    console_error_panic_hook::set_once();
}

/// Runs a CPU-heavy job (Argon2 during login). Call it from a Worker.
#[wasm_bindgen(js_name = runCompute)]
pub fn run_compute(job: JsValue) -> Result<JsValue, JsError> {
    let job: ComputeJob = serde_wasm_bindgen::from_value(job).map_err(err)?;
    Ok(to_js(&biko_core::engine::run_compute(&job)))
}

/// A new Secret Key, formatted to show and save (spec/envelope.md §3.1).
#[wasm_bindgen(js_name = generateSecretKey)]
pub fn generate_secret_key() -> String {
    biko_core::crypto::secret_key::SecretKey::new_random().display().to_string()
}

/// A typed Secret Key in its canonical form, or `undefined` if it isn't valid.
#[wasm_bindgen(js_name = checkSecretKey)]
pub fn check_secret_key(s: &str) -> Option<String> {
    biko_core::crypto::secret_key::SecretKey::parse(s).ok().map(|k| k.display().to_string())
}

/// The note's outline: `{level, number, title, slug, from, line}[]`, without
/// its title heading.
#[wasm_bindgen]
pub fn outline(text: &str) -> JsValue {
    to_js(&biko_core::outline::outline(text))
}

/// A heading's link anchor ("Day 2 · Strategy" → `day-2-strategy`).
#[wasm_bindgen]
pub fn slug(title: &str) -> String {
    biko_core::outline::slug(title)
}

#[wasm_bindgen(js_name = wordCount)]
pub fn word_count(text: &str) -> u32 {
    biko_core::outline::word_count(text)
}

/// Which of the seven person colours an account wears (0–6).
#[wasm_bindgen(js_name = personColor)]
pub fn person_color(account: &str) -> u8 {
    AccountId::from_b64(account).map_or(0, |a| biko_core::engine::person_color(&a))
}

/// The notes a new note can start from: `{id, name, body}[]`.
#[wasm_bindgen]
pub fn templates() -> JsValue {
    to_js(&biko_core::engine::templates())
}

/// What a new-note template makes, for its editor's preview: `{text, cursor}`.
/// `offset` is the device's offset from UTC in minutes east.
#[wasm_bindgen(js_name = previewTemplate)]
pub fn preview_template(
    title: &str,
    body: &str,
    folder: &str,
    workspace: &str,
    now: f64,
    offset: i32,
) -> JsValue {
    let t = NoteTemplate { title: title.into(), body: body.into() };
    let clock = Clock { now: now as i64, offset_minutes: offset };
    to_js(&biko_core::engine::preview_template(&t, folder, workspace, clock))
}

/// What a template editor explains, each with what it makes now:
/// `{placeholders: {text, meaning, example}[], formats: {text, example}[],
/// tokens: {meaning, tokens: {text, example}[]}[]}`.
#[wasm_bindgen(js_name = templateGuide)]
pub fn template_guide(folder: &str, workspace: &str, now: f64, offset: i32) -> JsValue {
    let clock = Clock { now: now as i64, offset_minutes: offset };
    to_js(&biko_core::engine::template_guide(folder, workspace, clock))
}

#[wasm_bindgen]
pub struct BikoEngine {
    inner: Engine,
}

#[wasm_bindgen]
impl BikoEngine {
    #[wasm_bindgen(constructor)]
    pub fn new(device_label: String) -> BikoEngine {
        let cfg = Config { device_label, ..Config::default() };
        BikoEngine { inner: Engine::new(cfg, Box::new(|| js_sys::Date::now() as i64)) }
    }

    // ------------------------------------------------------------ plumbing

    #[wasm_bindgen(js_name = takeEffects)]
    pub fn take_effects(&mut self) -> JsValue {
        to_js(&self.inner.take_effects())
    }

    #[wasm_bindgen(js_name = httpResponse)]
    pub fn http_response(&mut self, id: u32, status: u16, body: Vec<u8>) {
        self.inner.http_response(id, status, body);
    }

    #[wasm_bindgen(js_name = httpFailed)]
    pub fn http_failed(&mut self, id: u32) {
        self.inner.http_failed(id);
    }

    #[wasm_bindgen(js_name = wsOpened)]
    pub fn ws_opened(&mut self) {
        self.inner.ws_opened();
    }

    #[wasm_bindgen(js_name = wsMessage)]
    pub fn ws_message(&mut self, frame: &[u8]) {
        self.inner.ws_message(frame);
    }

    #[wasm_bindgen(js_name = wsClosed)]
    pub fn ws_closed(&mut self, code: Option<u16>) {
        match code {
            Some(c) => self.inner.ws_closed_code(c),
            None => self.inner.ws_closed(),
        }
    }

    pub fn computed(&mut self, id: u32, result: JsValue) -> Result<(), JsError> {
        let r: ComputeResult = serde_wasm_bindgen::from_value(result).map_err(err)?;
        self.inner.computed(id, r);
        Ok(())
    }

    /// `records`: `[key, Uint8Array][]`.
    #[wasm_bindgen(js_name = recordsLoaded)]
    pub fn records_loaded(&mut self, records: JsValue) -> Result<(), JsError> {
        let recs: Vec<(String, serde_bytes::ByteBuf)> =
            serde_wasm_bindgen::from_value(records).map_err(err)?;
        self.inner.records_loaded(recs.into_iter().map(|(k, v)| (k, v.into_vec())).collect());
        Ok(())
    }

    pub fn loaded(&mut self, id: u32, value: Option<Vec<u8>>) {
        self.inner.loaded(id, value);
    }

    pub fn tick(&mut self) {
        self.inner.tick();
    }

    pub fn reconnect(&mut self) {
        self.inner.reconnect();
    }

    #[wasm_bindgen(js_name = nextWakeup)]
    pub fn next_wakeup(&self) -> Option<f64> {
        self.inner.next_wakeup().map(|t| t as f64)
    }

    #[wasm_bindgen(js_name = flushNow)]
    pub fn flush_now(&mut self) {
        self.inner.flush_now();
    }

    // ------------------------------------------------------------ auth

    #[wasm_bindgen(js_name = signUp)]
    pub fn sign_up(
        &mut self,
        op: u32,
        username: &str,
        password: &str,
        secret_key: Option<String>,
        invite: Option<String>,
        stay: bool,
    ) {
        self.inner.sign_up(op, username, password, secret_key.as_deref(), invite, stay);
    }

    #[wasm_bindgen(js_name = signIn)]
    pub fn sign_in(
        &mut self,
        op: u32,
        username: &str,
        password: &str,
        secret_key: Option<String>,
        stay: bool,
    ) {
        self.inner.sign_in(op, username, password, secret_key.as_deref(), stay);
    }

    pub fn resume(
        &mut self,
        account: &str,
        username: &str,
        token: &str,
        account_key: &[u8],
    ) -> Result<(), JsError> {
        let a = AccountId::from_b64(account).ok_or_else(|| err("invalid account id"))?;
        self.inner.resume(a, username, token, account_key);
        Ok(())
    }

    pub fn lock(&mut self) {
        self.inner.lock();
    }

    #[wasm_bindgen(js_name = signOut)]
    pub fn sign_out(&mut self, op: u32) {
        self.inner.sign_out(op);
    }

    /// Changes the password and/or the Secret Key (pass the same password to
    /// add or remove only the key).
    #[wasm_bindgen(js_name = changePassword)]
    pub fn change_password(
        &mut self,
        op: u32,
        current: &str,
        current_secret: Option<String>,
        new: &str,
        new_secret: Option<String>,
    ) {
        self.inner.change_password(
            op,
            current,
            current_secret.as_deref(),
            new,
            new_secret.as_deref(),
        );
    }

    #[wasm_bindgen(js_name = isUnlocked)]
    pub fn is_unlocked(&self) -> bool {
        self.inner.is_unlocked()
    }

    pub fn username(&self) -> Option<String> {
        self.inner.username()
    }

    #[wasm_bindgen(js_name = accountId)]
    pub fn account_id(&self) -> Option<String> {
        self.inner.account_id().map(|a| a.to_b64())
    }

    pub fn sessions(&mut self, op: u32) {
        self.inner.sessions(op);
    }

    #[wasm_bindgen(js_name = revokeSession)]
    pub fn revoke_session(&mut self, op: u32, id: &str) -> Result<(), JsError> {
        let id = SessionId::from_b64(id).ok_or_else(|| err("invalid session id"))?;
        self.inner.revoke_session(op, &id);
        Ok(())
    }

    // ------------------------------------------------------------ queries

    pub fn spaces(&self) -> JsValue {
        to_js(&self.inner.spaces())
    }

    pub fn tree(&self, s: &str) -> Result<JsValue, JsError> {
        Ok(to_js(&self.inner.tree(&space(s)?)))
    }

    pub fn trash(&self, s: &str) -> Result<JsValue, JsError> {
        Ok(to_js(&self.inner.trash(&space(s)?)))
    }

    #[wasm_bindgen(js_name = noteInfo)]
    pub fn note_info(&self, s: &str, n: &str) -> Result<JsValue, JsError> {
        Ok(to_js(&self.inner.note_info(&space(s)?, &log(n)?)))
    }

    #[wasm_bindgen(js_name = noteText)]
    pub fn note_text(&self, s: &str, n: &str) -> Result<Option<String>, JsError> {
        Ok(self.inner.note_text(&space(s)?, &log(n)?))
    }

    #[wasm_bindgen(js_name = lastOpen)]
    pub fn last_open(&self, s: &str) -> Result<Option<String>, JsError> {
        Ok(self.inner.last_open(&space(s)?).map(|l| l.to_b64()))
    }

    pub fn pref(&self, key: &str) -> Option<String> {
        self.inner.pref(key)
    }

    #[wasm_bindgen(js_name = setPref)]
    pub fn set_pref(&mut self, key: &str, value: &str) {
        self.inner.set_pref(key, value);
    }

    pub fn usage(&self) -> JsValue {
        to_js(&self.inner.usage())
    }

    #[wasm_bindgen(js_name = syncStatus)]
    pub fn sync_status(&self) -> JsValue {
        to_js(&self.inner.sync_status())
    }

    pub fn search(&self, s: &str, query: &str) -> Result<JsValue, JsError> {
        Ok(to_js(&self.inner.search(&space(s)?, query)))
    }

    #[wasm_bindgen(js_name = quickOpen)]
    pub fn quick_open(&self, s: &str, query: &str) -> Result<JsValue, JsError> {
        Ok(to_js(&self.inner.quick_open(&space(s)?, query)))
    }

    /// The pinned node IDs of a space, in order.
    pub fn pins(&self, s: &str) -> Result<JsValue, JsError> {
        Ok(to_js(&self.inner.pins(&space(s)?)))
    }

    /// `notes`: note IDs. Returns `{note, words, preview}[]`.
    #[wasm_bindgen(js_name = noteStats)]
    pub fn note_stats(&self, s: &str, notes: Vec<String>) -> Result<JsValue, JsError> {
        let notes: Vec<LogId> = notes.iter().map(|n| log(n)).collect::<Result<_, _>>()?;
        Ok(to_js(&self.inner.note_stats(&space(s)?, &notes)))
    }

    /// Who last wrote each line: `{account, name, me, at}[]`, one per line.
    pub fn blame(&self, s: &str, n: &str) -> Result<JsValue, JsError> {
        Ok(to_js(&self.inner.blame(&space(s)?, &log(n)?).map_err(err)?))
    }

    #[wasm_bindgen(js_name = attachmentInfo)]
    pub fn attachment_info(&self, s: &str, id: &str) -> Result<JsValue, JsError> {
        let id = AttachmentId::from_b64(id).ok_or_else(|| err("invalid attachment id"))?;
        Ok(to_js(&self.inner.attachment_info(&space(s)?, &id)))
    }

    // ------------------------------------------------------------ spaces

    #[wasm_bindgen(js_name = createSpace)]
    pub fn create_space(&mut self, op: u32, name: &str) -> Option<String> {
        self.inner.create_space(op, name).map(|s| s.to_b64())
    }

    #[wasm_bindgen(js_name = renameSpace)]
    pub fn rename_space(&mut self, s: &str, name: &str) -> Result<(), JsError> {
        self.inner.rename_space(&space(s)?, name).map_err(err)
    }

    #[wasm_bindgen(js_name = deleteSpace)]
    pub fn delete_space(&mut self, op: u32, s: &str) -> Result<(), JsError> {
        self.inner.delete_space(op, &space(s)?);
        Ok(())
    }

    #[wasm_bindgen(js_name = moveSpace)]
    pub fn move_space(&mut self, s: &str, to: usize) -> Result<(), JsError> {
        self.inner.move_space(&space(s)?, to);
        Ok(())
    }

    pub fn refresh(&mut self, op: u32) {
        self.inner.refresh(op);
    }

    #[wasm_bindgen(js_name = refreshUsage)]
    pub fn refresh_usage(&mut self, op: u32) {
        self.inner.refresh_usage(op);
    }

    // ------------------------------------------------------------ tree

    /// Returns `{ node, note }`.
    #[wasm_bindgen(js_name = createNote)]
    pub fn create_note(
        &mut self,
        s: &str,
        parent: Option<String>,
        before: Option<String>,
    ) -> Result<JsValue, JsError> {
        let (node, note) = self
            .inner
            .create_note(&space(s)?, parent.as_deref(), before.as_deref())
            .map_err(err)?;
        Ok(to_js(&Created { node, note: note.to_b64() }))
    }

    /// Returns `{ node, note }`.
    #[wasm_bindgen(js_name = createNoteWithText)]
    pub fn create_note_with_text(
        &mut self,
        s: &str,
        parent: Option<String>,
        before: Option<String>,
        text: &str,
    ) -> Result<JsValue, JsError> {
        let (node, note) = self
            .inner
            .create_note_with_text(&space(s)?, parent.as_deref(), before.as_deref(), text)
            .map_err(err)?;
        Ok(to_js(&Created { node, note: note.to_b64() }))
    }

    /// A folder's sort order and new-note template (the workspace's top level
    /// when `folder` is absent): what it sets, and what applies from where.
    #[wasm_bindgen(js_name = folderSettings)]
    pub fn folder_settings(&self, s: &str, folder: Option<String>) -> Result<JsValue, JsError> {
        Ok(to_js(&self.inner.folder_settings(&space(s)?, folder.as_deref()).map_err(err)?))
    }

    /// Sets a folder's own sort order (`manual`, `name_asc`, `name_desc`,
    /// `created_desc`, `created_asc`, `changed_desc`); absent goes back to the
    /// one above.
    #[wasm_bindgen(js_name = setFolderSort)]
    pub fn set_folder_sort(
        &mut self,
        s: &str,
        folder: Option<String>,
        sort: Option<String>,
    ) -> Result<(), JsError> {
        let sort = match sort {
            Some(x) => Some(SortOrder::parse(&x).ok_or_else(|| err("invalid sort order"))?),
            None => None,
        };
        self.inner.set_folder_sort(&space(s)?, folder.as_deref(), sort).map_err(err)
    }

    /// Sets a folder's own new-note template, `{title, body}`; `null` goes
    /// back to the one above.
    #[wasm_bindgen(js_name = setFolderTemplate)]
    pub fn set_folder_template(
        &mut self,
        s: &str,
        folder: Option<String>,
        template: JsValue,
    ) -> Result<(), JsError> {
        let t: Option<NoteTemplate> = serde_wasm_bindgen::from_value(template).map_err(err)?;
        self.inner.set_folder_template(&space(s)?, folder.as_deref(), t.as_ref()).map_err(err)
    }

    /// The text a new note in `parent` starts with, `{text, cursor}`, or
    /// `null` when no template applies there. `title` replaces the template's.
    #[wasm_bindgen(js_name = newNoteText)]
    pub fn new_note_text(
        &self,
        s: &str,
        parent: Option<String>,
        title: Option<String>,
        now: f64,
        offset: i32,
    ) -> Result<JsValue, JsError> {
        let clock = Clock { now: now as i64, offset_minutes: offset };
        let t = self
            .inner
            .new_note_text(&space(s)?, parent.as_deref(), title.as_deref(), clock)
            .map_err(err)?;
        Ok(to_js(&t))
    }

    /// Returns `{ node, note }` for the copy.
    #[wasm_bindgen(js_name = duplicateNote)]
    pub fn duplicate_note(&mut self, s: &str, node: &str) -> Result<JsValue, JsError> {
        let (node, note) = self.inner.duplicate_note(&space(s)?, node).map_err(err)?;
        Ok(to_js(&Created { node, note: note.to_b64() }))
    }

    #[wasm_bindgen(js_name = pinNode)]
    pub fn pin_node(&mut self, s: &str, node: &str) -> Result<(), JsError> {
        self.inner.pin_node(&space(s)?, node).map_err(err)
    }

    #[wasm_bindgen(js_name = unpinNode)]
    pub fn unpin_node(&mut self, s: &str, node: &str) -> Result<(), JsError> {
        self.inner.unpin_node(&space(s)?, node).map_err(err)
    }

    #[wasm_bindgen(js_name = movePin)]
    pub fn move_pin(&mut self, s: &str, node: &str, to: usize) -> Result<(), JsError> {
        self.inner.move_pin(&space(s)?, node, to).map_err(err)
    }

    #[wasm_bindgen(js_name = markSeen)]
    pub fn mark_seen(&mut self, s: &str, n: &str) -> Result<(), JsError> {
        self.inner.mark_seen(&space(s)?, &log(n)?);
        Ok(())
    }

    #[wasm_bindgen(js_name = createFolder)]
    pub fn create_folder(
        &mut self,
        s: &str,
        parent: Option<String>,
        before: Option<String>,
        name: &str,
    ) -> Result<String, JsError> {
        self.inner
            .create_folder(&space(s)?, parent.as_deref(), before.as_deref(), name)
            .map_err(err)
    }

    #[wasm_bindgen(js_name = renameNode)]
    pub fn rename_node(&mut self, s: &str, node: &str, name: &str) -> Result<(), JsError> {
        self.inner.rename_node(&space(s)?, node, name).map_err(err)
    }

    #[wasm_bindgen(js_name = moveNode)]
    pub fn move_node(
        &mut self,
        s: &str,
        node: &str,
        parent: Option<String>,
        before: Option<String>,
    ) -> Result<(), JsError> {
        self.inner.move_node(&space(s)?, node, parent.as_deref(), before.as_deref()).map_err(err)
    }

    #[wasm_bindgen(js_name = trashNode)]
    pub fn trash_node(&mut self, s: &str, node: &str) -> Result<(), JsError> {
        self.inner.trash_node(&space(s)?, node).map_err(err)
    }

    #[wasm_bindgen(js_name = restoreNode)]
    pub fn restore_node(&mut self, s: &str, node: &str) -> Result<(), JsError> {
        self.inner.restore_node(&space(s)?, node).map_err(err)
    }

    #[wasm_bindgen(js_name = deleteNode)]
    pub fn delete_node(&mut self, s: &str, node: &str) -> Result<(), JsError> {
        self.inner.delete_node(&space(s)?, node).map_err(err)
    }

    // ------------------------------------------------------------ notes

    #[wasm_bindgen(js_name = openNote)]
    pub fn open_note(&mut self, s: &str, n: &str) -> Result<String, JsError> {
        self.inner.open_note(&space(s)?, &log(n)?).map_err(err)
    }

    #[wasm_bindgen(js_name = closeNote)]
    pub fn close_note(&mut self, s: &str, n: &str) -> Result<(), JsError> {
        self.inner.close_note(&space(s)?, &log(n)?);
        Ok(())
    }

    /// `changes`: `{from, to, insert}[]` in UTF-16, original coordinates.
    #[wasm_bindgen(js_name = applyLocal)]
    pub fn apply_local(&mut self, s: &str, n: &str, changes: JsValue) -> Result<(), JsError> {
        let changes: Vec<TextChange> = serde_wasm_bindgen::from_value(changes).map_err(err)?;
        self.inner.apply_local(&space(s)?, &log(n)?, &changes).map_err(err)
    }

    #[wasm_bindgen(js_name = setPresence)]
    pub fn set_presence(
        &mut self,
        s: &str,
        n: &str,
        anchor: usize,
        head: usize,
    ) -> Result<(), JsError> {
        self.inner.set_presence(&space(s)?, &log(n)?, anchor, head);
        Ok(())
    }

    // ------------------------------------------------------------ attachments

    #[wasm_bindgen(js_name = addAttachment)]
    pub fn add_attachment(
        &mut self,
        s: &str,
        name: &str,
        mime: &str,
        bytes: &[u8],
        width: Option<u32>,
        height: Option<u32>,
    ) -> Result<String, JsError> {
        let image = width.zip(height).or_else(|| biko_core::export::image_size(bytes));
        self.inner
            .add_attachment(&space(s)?, name, mime, bytes, image)
            .map(|a| a.to_b64())
            .map_err(err)
    }

    #[wasm_bindgen(js_name = getAttachment)]
    pub fn get_attachment(&mut self, op: u32, s: &str, id: &str) -> Result<(), JsError> {
        let id = AttachmentId::from_b64(id).ok_or_else(|| err("invalid attachment id"))?;
        self.inner.get_attachment(op, &space(s)?, &id);
        Ok(())
    }

    // ------------------------------------------------------------ history

    pub fn history(&mut self, op: u32, s: &str, note: Option<String>) -> Result<(), JsError> {
        let note = note.as_deref().map(log).transpose()?;
        self.inner.history(op, &space(s)?, note);
        Ok(())
    }

    #[wasm_bindgen(js_name = historyPreview)]
    pub fn history_preview(
        &self,
        s: &str,
        n: &str,
        seq: f64,
        base_seq: f64,
    ) -> Result<JsValue, JsError> {
        let p = self
            .inner
            .history_preview(&space(s)?, &log(n)?, seq as u64, base_seq as u64)
            .map_err(err)?;
        Ok(to_js(&p))
    }

    #[wasm_bindgen(js_name = restoreVersion)]
    pub fn restore_version(&mut self, s: &str, n: &str, seq: f64) -> Result<(), JsError> {
        self.inner.restore_version(&space(s)?, &log(n)?, seq as u64).map_err(err)
    }

    /// Names the version after entry `seq` (an empty name removes it).
    #[wasm_bindgen(js_name = nameVersion)]
    pub fn name_version(&mut self, s: &str, n: &str, seq: f64, name: &str) -> Result<(), JsError> {
        self.inner.name_version(&space(s)?, &log(n)?, seq as u64, name).map_err(err)
    }

    #[wasm_bindgen(js_name = indexPreview)]
    pub fn index_preview(&self, s: &str, seq: f64) -> Result<JsValue, JsError> {
        Ok(to_js(&self.inner.index_preview(&space(s)?, seq as u64).map_err(err)?))
    }

    #[wasm_bindgen(js_name = restoreNodeVersion)]
    pub fn restore_node_version(&mut self, s: &str, seq: f64, node: &str) -> Result<(), JsError> {
        self.inner.restore_node_version(&space(s)?, seq as u64, node).map_err(err)
    }

    // ------------------------------------------------------------ export

    #[wasm_bindgen(js_name = exportSpace)]
    pub fn export_space(&mut self, op: u32, s: &str) -> Result<(), JsError> {
        self.inner.export_space(op, &space(s)?);
        Ok(())
    }

    /// `files`: `[path, Uint8Array][]`.
    #[wasm_bindgen(js_name = importFiles)]
    pub fn import_files(
        &mut self,
        op: u32,
        s: &str,
        parent: Option<String>,
        files: JsValue,
    ) -> Result<(), JsError> {
        let files: Vec<(String, serde_bytes::ByteBuf)> =
            serde_wasm_bindgen::from_value(files).map_err(err)?;
        let files = files.into_iter().map(|(p, b)| (p, b.into_vec())).collect();
        self.inner.import_files(op, &space(s)?, parent.as_deref(), files);
        Ok(())
    }

    #[wasm_bindgen(js_name = runMaintenance)]
    pub fn run_maintenance(&mut self) {
        self.inner.run_maintenance();
    }

    // ------------------------------------------------------------ sharing

    pub fn members(&mut self, op: u32, s: &str) -> Result<(), JsError> {
        self.inner.members(op, &space(s)?);
        Ok(())
    }

    #[wasm_bindgen(js_name = checkUser)]
    pub fn check_user(&mut self, op: u32, username: &str) {
        self.inner.check_user(op, username);
    }

    #[wasm_bindgen(js_name = addMember)]
    pub fn add_member(&mut self, op: u32, s: &str, username: &str, r: &str) -> Result<(), JsError> {
        self.inner.add_member(op, &space(s)?, username, role(r)?);
        Ok(())
    }

    #[wasm_bindgen(js_name = removeMember)]
    pub fn remove_member(&mut self, op: u32, s: &str, account: &str) -> Result<(), JsError> {
        let a = AccountId::from_b64(account).ok_or_else(|| err("invalid account id"))?;
        self.inner.remove_member(op, &space(s)?, &a);
        Ok(())
    }

    #[wasm_bindgen(js_name = setRole)]
    pub fn set_role(&mut self, op: u32, s: &str, account: &str, r: &str) -> Result<(), JsError> {
        let a = AccountId::from_b64(account).ok_or_else(|| err("invalid account id"))?;
        self.inner.set_role(op, &space(s)?, &a, role(r)?);
        Ok(())
    }

    #[wasm_bindgen(js_name = verifyMember)]
    /// Pins the member's keys as verified if they still give `safety_code`,
    /// the code the person compared. Returns whether they did.
    pub fn verify_member(
        &mut self,
        s: &str,
        account: &str,
        safety_code: &str,
    ) -> Result<bool, JsError> {
        let a = AccountId::from_b64(account).ok_or_else(|| err("invalid account id"))?;
        Ok(self.inner.verify_member(&space(s)?, &a, safety_code))
    }
}

// ---------------------------------------------------------------- markdown

/// Enter in a list, task or quote. Returns `{changes, anchor, head}` or null.
#[wasm_bindgen(js_name = mdEnter)]
pub fn md_enter(text: &str, from: usize, to: usize) -> JsValue {
    to_js(&md::enter(text, from, to))
}

#[wasm_bindgen(js_name = mdIndent)]
pub fn md_indent(text: &str, from: usize, to: usize, outdent: bool) -> JsValue {
    to_js(&md::indent(text, from, to, outdent))
}

#[wasm_bindgen(js_name = mdToggleTask)]
pub fn md_toggle_task(text: &str, pos: usize) -> JsValue {
    to_js(&md::toggle_task(text, pos))
}

#[wasm_bindgen(js_name = mdToggleWrap)]
pub fn md_toggle_wrap(text: &str, from: usize, to: usize, marker: &str) -> JsValue {
    to_js(&md::toggle_wrap(text, from, to, marker))
}

#[wasm_bindgen(js_name = mdWrapLink)]
pub fn md_wrap_link(text: &str, from: usize, to: usize) -> JsValue {
    to_js(&md::wrap_link(text, from, to))
}

/// The leading `# heading` of a note, inline markdown stripped.
#[wasm_bindgen(js_name = noteTitle)]
pub fn note_title(text: &str) -> Option<String> {
    biko_core::doc::title::leading_heading(text).map(|h| h.title)
}
