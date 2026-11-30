//! The unlocked account: its spaces, socket, persistence and timers.

use super::log::{Log, Outgoing};
use super::space::{Space, SpaceSync, Upload};
use super::store::{self, AccountRecord, LogRecord, OutboxRecord, SpaceRecord, UploadRecord};
use super::{Io, OpId, SyncStatus, Usage};
use crate::crypto::Key32;
use crate::crypto::identity::{Identity, KeyBundle, entry_hash, entry_sig_message};
use crate::crypto::kdf::{self, AccountKeys};
use crate::ids::{AccountId, AttachmentId, ClientEntryId, LogId, SessionId, SpaceId};
use crate::protocol::{ClientMsg, Role};
use std::collections::{BTreeMap, HashMap, HashSet};

pub const PING_MS: i64 = 30_000;
/// Close the socket if nothing arrives for this long.
pub const SOCKET_TIMEOUT_MS: i64 = 75_000;
pub const PERSIST_MS: i64 = 1_000;
pub const MAINTENANCE_MS: i64 = 6 * 3600 * 1000;
pub const TRASH_DAYS: i64 = 30;
pub const GC_GRACE_MS: i64 = 7 * 24 * 3600 * 1000;

/// What's known while unlocking, before the account is built.
pub struct Unlocking {
    pub op: OpId,
    pub account_id: AccountId,
    pub username: String,
    pub token: String,
    pub session_id: Option<SessionId>,
    pub account_key: Key32,
    pub key_bundle: Option<KeyBundle>,
    pub stay: bool,
    /// A password sign-in on this device: label the session.
    pub fresh_login: bool,
    /// Just signed up: create the settings space and a first space.
    pub new_account: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Socket {
    Closed { retry_at: i64, attempts: u32 },
    Connecting { since: i64 },
    Open { welcomed: bool, last_rx: i64, last_ping: i64 },
}

pub struct Account {
    pub id: AccountId,
    pub username: String,
    pub(crate) token: String,
    pub(crate) session_id: Option<SessionId>,
    pub(crate) account_key: Key32,
    pub(crate) keys: AccountKeys,
    pub(crate) identity: Identity,
    pub(crate) key_bundle: KeyBundle,
    pub(crate) settings_id: SpaceId,
    pub(crate) spaces: BTreeMap<SpaceId, Space>,
    pub(crate) socket: Socket,
    pub(crate) usage: Option<Usage>,
    pub(crate) order: u64,
    pub(crate) client_index: HashMap<ClientEntryId, (SpaceId, LogId)>,
    pub(crate) persist_due: Option<i64>,
    pub(crate) account_dirty: bool,
    pub(crate) last_maintenance: i64,
    pub(crate) spaces_fetched: bool,
    /// Bumped for every `/spaces` request, so a stale answer can be told apart.
    pub(crate) spaces_gen: u64,
    /// Spaces deleted here, with the generation at the time, so a stale
    /// listing doesn't bring them back.
    pub(crate) deleted_spaces: HashMap<SpaceId, u64>,
    pub(crate) quota_hit: bool,
    pub(crate) status: SyncStatus,
    pub(crate) exports: HashMap<u32, super::blobs::ExportJob>,
    pub(crate) presence: super::share::PresenceState,
    /// Notes with an editor attached: (space, note).
    pub(crate) open_notes: Vec<(SpaceId, LogId)>,
    /// Lines added and removed between two versions of a note, by (log, seq
    /// before, seq after). Old versions never change, so neither do these.
    pub(crate) line_stats: HashMap<(LogId, u64, u64), (u32, u32)>,
}

impl Account {
    pub(crate) fn build(u: &Unlocking, kb: KeyBundle, identity: Identity) -> Account {
        Account {
            id: u.account_id,
            username: u.username.clone(),
            token: u.token.clone(),
            session_id: u.session_id,
            account_key: u.account_key.clone(),
            keys: AccountKeys::derive(&u.account_key),
            identity,
            key_bundle: kb,
            settings_id: kdf::settings_space_id(&u.account_key),
            spaces: BTreeMap::new(),
            socket: Socket::Closed { retry_at: 0, attempts: 0 },
            usage: None,
            order: 0,
            client_index: HashMap::new(),
            persist_due: None,
            account_dirty: true,
            last_maintenance: 0,
            spaces_fetched: false,
            spaces_gen: 0,
            deleted_spaces: HashMap::new(),
            quota_hit: false,
            status: SyncStatus::default(),
            exports: HashMap::new(),
            presence: Default::default(),
            open_notes: Vec::new(),
            line_stats: Default::default(),
        }
    }

    /// Rebuilds spaces, logs, outboxes and uploads from cached records.
    /// Records that fail to open are skipped and rebuilt from the server: a
    /// space missing one of its logs syncs again from cursor 0, since the
    /// server only announces spaces whose cursor is behind.
    pub(crate) fn load_records(&mut self, records: Vec<(String, Vec<u8>)>) {
        let prefix = store::account_prefix(&self.id);
        let cache = self.keys.cache.clone();
        let mut logs: Vec<(SpaceId, LogId, LogRecord)> = Vec::new();
        let mut outs: Vec<(SpaceId, LogId, ClientEntryId, OutboxRecord)> = Vec::new();
        let mut ups: Vec<(SpaceId, AttachmentId, UploadRecord)> = Vec::new();
        let mut damaged: HashSet<SpaceId> = HashSet::new();
        for (key, value) in records {
            let Some(rest) = key.strip_prefix(&prefix) else { continue };
            let parts: Vec<&str> = rest.split('/').collect();
            match parts.as_slice() {
                ["space", s] => {
                    let (Some(id), Ok(r)) = (
                        SpaceId::from_b64(s),
                        store::open_record::<SpaceRecord>(&cache, &self.id, &key, &value),
                    ) else {
                        continue;
                    };
                    if let Ok(sp) = Space::from_record(id, r, id == self.settings_id) {
                        self.spaces.insert(id, sp);
                    }
                }
                ["log", s, l] => {
                    let Some(s) = SpaceId::from_b64(s) else { continue };
                    match (
                        LogId::from_b64(l),
                        store::open_record::<LogRecord>(&cache, &self.id, &key, &value),
                    ) {
                        (Some(l), Ok(r)) => logs.push((s, l, r)),
                        _ => {
                            damaged.insert(s);
                        }
                    }
                }
                ["out", s, l, c] => {
                    if let (Some(s), Some(l), Some(c), Ok(r)) = (
                        SpaceId::from_b64(s),
                        LogId::from_b64(l),
                        ClientEntryId::from_b64(c),
                        store::open_record::<OutboxRecord>(&cache, &self.id, &key, &value),
                    ) {
                        outs.push((s, l, c, r));
                    }
                }
                ["up", s, att] => {
                    if let (Some(s), Some(att), Ok(r)) = (
                        SpaceId::from_b64(s),
                        AttachmentId::from_b64(att),
                        store::open_record::<UploadRecord>(&cache, &self.id, &key, &value),
                    ) {
                        ups.push((s, att, r));
                    }
                }
                _ => {}
            }
        }
        for (s, l, r) in logs {
            match Log::from_record(l, r) {
                Ok(log) => {
                    if let Some(sp) = self.spaces.get_mut(&s) {
                        sp.logs.insert(l, log);
                    }
                }
                Err(_) => {
                    damaged.insert(s);
                }
            }
        }
        for s in damaged {
            if let Some(sp) = self.spaces.get_mut(&s) {
                sp.cursor = 0;
                sp.verified = false;
                sp.persist_dirty = true;
            }
        }
        for (s, l, c, r) in outs {
            self.order = self.order.max(r.order + 1);
            if let Some(sp) = self.spaces.get_mut(&s) {
                let kind = sp.log_kind_for(&l);
                let log = sp.logs.entry(l).or_insert_with(|| Log::new(l, kind));
                log.add_outgoing(r, c);
                self.client_index.insert(c, (s, l));
            }
        }
        for (s, att, r) in ups {
            if let Some(sp) = self.spaces.get_mut(&s) {
                sp.uploads.insert(att, Upload { record: r, in_flight: false, retry_at: 0 });
            }
        }
        for sp in self.spaces.values_mut() {
            for log in sp.logs.values_mut() {
                log.set_own_author(&self.id);
            }
        }
    }

    pub(crate) fn settings(&self) -> Option<&crate::doc::settings::SettingsDoc> {
        self.spaces.get(&self.settings_id)?.settings()
    }

    /// Keys to check a space's entry signatures with: ours, the members the
    /// server lists, and pinned contacts, which win over the server's list.
    pub(crate) fn signers(&self, space: &SpaceId) -> super::log::Signers {
        let mut s = super::log::Signers::new();
        for m in self.spaces.get(space).map(|sp| sp.members.as_slice()).unwrap_or_default() {
            if let Ok(k) = <[u8; 32]>::try_from(m.ed25519_public.as_slice()) {
                s.insert(m.account_id, k);
            }
        }
        for c in self.settings().map(|st| st.contacts()).unwrap_or_default() {
            if let Ok(k) = <[u8; 32]>::try_from(c.ed25519_public.as_slice()) {
                s.insert(c.account_id, k);
            }
        }
        s.insert(self.id, self.identity.ed25519_public());
        s
    }

    /// Visible spaces in the user's order.
    pub(crate) fn ordered_spaces(&self) -> Vec<SpaceId> {
        let mut order: Vec<SpaceId> = self
            .settings()
            .map(|s| s.spaces())
            .unwrap_or_default()
            .into_iter()
            .filter(|id| self.spaces.contains_key(id) && *id != self.settings_id)
            .collect();
        for id in self.spaces.keys() {
            if *id != self.settings_id && !order.contains(id) {
                order.push(*id);
            }
        }
        order
    }

    // ------------------------------------------------------------ persistence

    pub(crate) fn mark_persist(&mut self, now: i64) {
        self.persist_due.get_or_insert(now + PERSIST_MS);
    }

    fn any_dirty(&self) -> bool {
        self.account_dirty
            || self
                .spaces
                .values()
                .any(|s| s.persist_dirty || s.logs.values().any(|l| l.persist_dirty))
    }

    pub(crate) fn persist(&mut self, io: &mut Io) {
        self.persist_due = None;
        let cache = self.keys.cache.clone();
        if self.account_dirty {
            let key = store::account_key(&self.id);
            let rec = AccountRecord {
                username: self.username.clone(),
                key_bundle: self.key_bundle.to_bytes(),
                session_id: self.session_id,
            };
            io.store(key.clone(), store::seal_record(&cache, &self.id, &key, &rec));
            self.account_dirty = false;
        }
        for sp in self.spaces.values_mut() {
            if sp.creating {
                // Keep it anyway: the keys must survive a reload.
            }
            if sp.persist_dirty {
                let key = store::space_key(&self.id, &sp.id);
                io.store(key.clone(), store::seal_record(&cache, &self.id, &key, &sp.to_record()));
                sp.persist_dirty = false;
            }
            for log in sp.logs.values_mut() {
                if log.persist_dirty {
                    let key = store::log_key(&self.id, &sp.id, &log.id);
                    io.store(
                        key.clone(),
                        store::seal_record(&cache, &self.id, &key, &log.to_record()),
                    );
                    log.persist_dirty = false;
                }
            }
        }
    }

    pub(crate) fn store_outgoing(&self, io: &mut Io, space: &SpaceId, log: &LogId, o: &Outgoing) {
        let key = store::outbox_key(&self.id, space, log, &o.client_id);
        let rec = OutboxRecord {
            sealed: o.sealed.clone(),
            at: o.at,
            end_vv: o.end_vv.clone(),
            order: o.order,
        };
        io.store(key.clone(), store::seal_record(&self.keys.cache, &self.id, &key, &rec));
    }

    pub(crate) fn store_upload(
        &self,
        io: &mut Io,
        space: &SpaceId,
        att: &AttachmentId,
        r: &UploadRecord,
    ) {
        let key = store::upload_key(&self.id, space, att);
        io.store(key.clone(), store::seal_record(&self.keys.cache, &self.id, &key, r));
    }

    /// Drops a space and everything stored for it.
    pub(crate) fn forget_space(&mut self, io: &mut Io, id: &SpaceId) {
        if let Some(sp) = self.spaces.remove(id) {
            for log in sp.logs.values() {
                for o in &log.outbox {
                    self.client_index.remove(&o.client_id);
                }
            }
        }
        for p in store::space_prefix_keys(&self.id, id) {
            if p.ends_with('/') {
                io.remove_prefix(p);
            } else {
                io.remove(p);
            }
        }
        self.open_notes.retain(|(s, _)| s != id);
    }

    // ------------------------------------------------------------ flushing

    /// Seals pending local edits in one log into an outbox entry and sends it.
    pub(crate) fn flush_log(&mut self, io: &mut Io, space: SpaceId, log: LogId, now: i64) {
        let me = self.id;
        let order = self.order;
        let Some(sp) = self.spaces.get_mut(&space) else { return };
        if !sp.role.can_write() {
            if let Some(l) = sp.logs.get_mut(&log) {
                l.first_dirty = None;
                l.last_edit = None;
            }
            return;
        }
        let (epoch, keys) = sp.current_keys();
        let keys = keys.clone();
        let Some(l) = sp.logs.get_mut(&log) else { return };
        match l.flush(&space, epoch, &keys, &me, now, order) {
            Ok(Some((client_id, rec, blobs))) => {
                self.order += 1;
                let o = Outgoing {
                    client_id,
                    sealed: rec.sealed,
                    at: rec.at,
                    end_vv: rec.end_vv,
                    order: rec.order,
                    sent: false,
                    blobs,
                };
                self.store_outgoing(io, &space, &log, &o);
                self.client_index.insert(client_id, (space, log));
                let has_blobs = !o.blobs.is_empty();
                let blobs = o.blobs.clone();
                self.spaces.get_mut(&space).unwrap().logs.get_mut(&log).unwrap().outbox.push(o);
                if has_blobs {
                    self.upload_entry_chunks(io, space, log, client_id, blobs);
                }
                self.mark_persist(now);
                self.send_outbox(io);
            }
            Ok(None) => {}
            Err(e) => {
                // Can't seal: leave the edits in the document for the next try.
                let _ = e;
            }
        }
    }

    pub(crate) fn flush_all(&mut self, io: &mut Io, now: i64, persist: bool) {
        let dirty: Vec<(SpaceId, LogId)> = self
            .spaces
            .values()
            .flat_map(|sp| {
                sp.logs.values().filter(|l| l.first_dirty.is_some()).map(move |l| (sp.id, l.id))
            })
            .collect();
        for (s, l) in dirty {
            self.flush_log(io, s, l, now);
        }
        if persist {
            self.persist(io);
        }
    }

    /// Whether appends may go out for this space.
    fn can_send(&self, sp: &Space) -> bool {
        matches!(self.socket, Socket::Open { welcomed: true, .. })
            && !sp.creating
            && !sp.rollback
            && sp.role.can_write()
            && !self.quota_hit
    }

    /// Sends every unsent outbox entry whose blobs are uploaded.
    pub(crate) fn send_outbox(&mut self, io: &mut Io) {
        let ids: Vec<SpaceId> = self.spaces.keys().copied().collect();
        for id in ids {
            if !self.can_send(&self.spaces[&id]) {
                continue;
            }
            let sp = self.spaces.get_mut(&id).unwrap();
            for log in sp.logs.values_mut() {
                for o in log.outbox.iter_mut() {
                    if o.sent || !o.blobs.is_empty() {
                        continue;
                    }
                    o.sent = true;
                    // Signed edits (spec/envelope.md §8.6).
                    let msg = entry_sig_message(&id, &log.id, &self.id, &entry_hash(&o.sealed));
                    let frame = ClientMsg::Append {
                        space_id: id,
                        log_id: log.id,
                        client_id: o.client_id,
                        sealed: o.sealed.clone(),
                        sig: self.identity.sign(&msg).to_vec(),
                    };
                    io.fx.push(super::Effect::WsSend(frame.encode()));
                }
            }
        }
    }

    // ------------------------------------------------------------ timers

    pub(crate) fn tick(&mut self, io: &mut Io, now: i64) {
        // Flush logs whose debounce ran out.
        let due: Vec<(SpaceId, LogId)> = self
            .spaces
            .values()
            .flat_map(|sp| {
                sp.logs
                    .values()
                    .filter(|l| l.flush_due().is_some_and(|t| t <= now))
                    .map(move |l| (sp.id, l.id))
            })
            .collect();
        for (s, l) in due {
            self.flush_log(io, s, l, now);
        }
        self.socket_tick(io, now);
        self.sync_tick(io, now);
        self.uploads_tick(io, now);
        self.snapshot_tick(io, now);
        self.presence_tick(io, now);
        if now - self.last_maintenance > MAINTENANCE_MS && self.spaces_fetched && self.is_online() {
            self.last_maintenance = now;
            self.maintenance(io, now);
        }
        if self.persist_due.is_some_and(|t| t <= now) {
            self.persist(io);
        } else if self.persist_due.is_none() && self.any_dirty() {
            self.mark_persist(now);
        }
        self.report_status(io);
    }

    pub(crate) fn next_wakeup(&self, now: i64) -> i64 {
        let mut t = now + 5_000;
        let mut at = |x: i64| t = t.min(x.max(now));
        for sp in self.spaces.values() {
            for l in sp.logs.values() {
                if let Some(d) = l.flush_due() {
                    at(d);
                }
            }
            if sp.retry_at > now {
                at(sp.retry_at);
            }
            for u in sp.uploads.values() {
                if !u.in_flight {
                    at(u.retry_at);
                }
            }
        }
        if let Some(p) = self.persist_due {
            at(p);
        }
        match self.socket {
            Socket::Closed { retry_at, .. } => at(retry_at),
            Socket::Open { last_ping, .. } => at(last_ping + PING_MS),
            Socket::Connecting { since } => at(since + 10_000),
        }
        t
    }

    pub(crate) fn is_online(&self) -> bool {
        matches!(self.socket, Socket::Open { welcomed: true, .. })
    }

    pub(crate) fn report_status(&mut self, io: &mut Io) {
        let s = SyncStatus {
            online: self.is_online(),
            pending: self.spaces.values().map(|s| s.pending_entries()).sum(),
            syncing: self.spaces.values().filter(|s| s.sync != SpaceSync::Idle).count(),
        };
        if s != self.status {
            self.status = s.clone();
            io.emit(super::Event::Status(s));
        }
    }

    /// Role of the account in a space.
    pub(crate) fn role(&self, space: &SpaceId) -> Option<Role> {
        self.spaces.get(space).map(|s| s.role)
    }

    pub(crate) fn note_is_open(&self, space: &SpaceId, note: &LogId) -> bool {
        self.open_notes.iter().any(|(s, n)| s == space && n == note)
    }
}
