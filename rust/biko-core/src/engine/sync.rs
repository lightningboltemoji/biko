//! The socket, server messages, catch-up and the space list (PLAN §8.1–8.5).

use super::account::{Account, PING_MS, SOCKET_TIMEOUT_MS, Socket};
use super::log::{Incoming, Log};
use super::space::{Space, SpaceSync};
use super::store::{self, SigCheck};
use super::{
    BannerKind, Effect, Event, HttpBody, Io, JobKind, Method, OpId, OpResult, Pending, Response,
};
use crate::crypto::identity::{sign_keyring, verify_keyring};
use crate::crypto::{Key32, hpke};
use crate::doc::Doc;
use crate::ids::{ClientEntryId, LogId, SpaceId};
use crate::protocol::{
    ChangesResp, ClientMsg, CreateSpaceReq, EntriesResp, KeyringEntry, Me, PutSessionLabelReq,
    Role, ServerMsg, SpaceInfo, limits,
};
use std::collections::{BTreeMap, HashSet};

impl Account {
    /// Called once the account is unlocked.
    pub(crate) fn start(&mut self, io: &mut Io, now: i64, fresh_login: bool, new_account: bool) {
        if new_account {
            self.create_space(io, now, 0, "", true);
            let notes = self.create_space(io, now, 0, "Notes", false);
            let _ = notes;
        }
        // Spaces created offline in an earlier session: ask again.
        let creating: Vec<SpaceId> =
            self.spaces.values().filter(|s| s.creating).map(|s| s.id).collect();
        for id in creating {
            if !new_account {
                self.post_space(io, id, None);
            }
        }
        self.refresh_spaces(io, None);
        self.refresh_me(io, None);
        if fresh_login {
            self.put_device_label(io);
        }
        self.socket = Socket::Closed { retry_at: now, attempts: 0 };
        self.socket_tick(io, now);
        self.persist(io);
    }

    pub(crate) fn token(&self) -> Option<&str> {
        Some(&self.token)
    }

    pub(crate) fn get(&self, io: &mut Io, path: String, p: Pending) -> u32 {
        io.http(Method::Get, path, self.token(), HttpBody::Empty, p)
    }

    // ------------------------------------------------------------ socket

    pub(crate) fn socket_tick(&mut self, io: &mut Io, now: i64) {
        match self.socket.clone() {
            Socket::Closed { retry_at, attempts } if retry_at <= now => {
                io.fx.push(Effect::WsOpen);
                self.socket = Socket::Connecting { since: now };
                let _ = attempts;
            }
            Socket::Connecting { since } if now - since > 10_000 => {
                io.fx.push(Effect::WsClose);
                self.ws_closed(io, now);
            }
            Socket::Open { last_rx, last_ping, welcomed } => {
                if now - last_rx > SOCKET_TIMEOUT_MS {
                    io.fx.push(Effect::WsClose);
                    self.ws_closed(io, now);
                } else if now - last_ping >= PING_MS {
                    io.fx.push(Effect::WsSend(ClientMsg::Ping.encode()));
                    self.socket = Socket::Open { welcomed, last_rx, last_ping: now };
                }
            }
            _ => {}
        }
    }

    pub(crate) fn ws_opened(&mut self, io: &mut Io, now: i64) {
        let hello = ClientMsg::Hello {
            token: self.token.clone(),
            client_version: io.cfg.client_version.clone(),
        };
        io.fx.push(Effect::WsSend(hello.encode()));
        self.socket = Socket::Open { welcomed: false, last_rx: now, last_ping: now };
    }

    pub(crate) fn ws_closed(&mut self, io: &mut Io, now: i64) {
        let attempts = match self.socket {
            Socket::Closed { attempts, .. } => attempts,
            Socket::Open { welcomed: true, .. } => 0,
            _ => 0,
        };
        let failed_before =
            matches!(self.socket, Socket::Connecting { .. } | Socket::Open { welcomed: false, .. });
        let attempts = if failed_before { attempts + 1 } else { attempts };
        let backoff = (1000i64 << attempts.min(5)).min(30_000);
        self.socket = Socket::Closed {
            retry_at: now + backoff,
            attempts: attempts + u32::from(failed_before),
        };
        for sp in self.spaces.values_mut() {
            for log in sp.logs.values_mut() {
                for o in log.outbox.iter_mut() {
                    o.sent = false;
                }
            }
        }
        self.presence_reset(io);
        self.report_status(io);
    }

    fn subscribe(&mut self, io: &mut Io, ids: Vec<SpaceId>) {
        let spaces: Vec<(SpaceId, u64)> = ids
            .into_iter()
            .filter_map(|id| self.spaces.get(&id))
            .filter(|s| !s.creating)
            .map(|s| (s.id, s.cursor))
            .collect();
        if !spaces.is_empty() && self.is_online() {
            io.fx.push(Effect::WsSend(ClientMsg::Subscribe { spaces }.encode()));
        }
    }

    pub(crate) fn on_server_msg(&mut self, io: &mut Io, msg: ServerMsg, now: i64) {
        if let Socket::Open { welcomed, last_ping, .. } = self.socket {
            self.socket = Socket::Open { welcomed, last_rx: now, last_ping };
        }
        match msg {
            ServerMsg::Welcome { .. } => {
                self.socket = Socket::Open { welcomed: true, last_rx: now, last_ping: now };
                let ids: Vec<SpaceId> = self.spaces.keys().copied().collect();
                self.subscribe(io, ids.clone());
                // Once a session, each space checks every log against a full
                // listing (§8.5). The server only announces spaces whose cursor
                // is behind, so a cache that lost a log some other way would
                // otherwise never notice.
                for id in ids {
                    if self.spaces.get(&id).is_some_and(|s| !s.verified && !s.creating) {
                        self.start_catchup(io, id, true);
                    }
                }
                self.send_outbox(io);
                self.report_status(io);
            }
            ServerMsg::Ack { client_id, seq } => self.on_ack(io, client_id, seq, now),
            ServerMsg::Nack { client_id, error } => self.on_nack(io, client_id, &error, now),
            ServerMsg::Entry { space_id, log_id, seq, sealed, author, sig } => {
                let Some(sp) = self.spaces.get_mut(&space_id) else { return };
                let kind = sp.log_kind_for(&log_id);
                let log = sp.logs.entry(log_id).or_insert_with(|| Log::new(log_id, kind));
                if seq <= log.last_seq {
                    return;
                }
                log.server_head = log.server_head.max(seq);
                log.ahead.insert(seq, Incoming { sealed, author, sig });
                self.drain_log(io, space_id, log_id, None, now);
                let log = &self.spaces[&space_id].logs[&log_id];
                if !log.ahead.is_empty() && log.blocked.is_none() {
                    self.fetch_log(io, space_id, log_id);
                }
            }
            ServerMsg::Changed { space_id, cursor } => {
                let Some(sp) = self.spaces.get_mut(&space_id) else { return };
                if cursor < sp.cursor {
                    self.rollback(io, space_id, now);
                } else if cursor > sp.cursor {
                    self.start_catchup(io, space_id, false);
                }
            }
            ServerMsg::Presence { space_id, log_id, account_id, sealed } => {
                self.on_presence(io, space_id, log_id, account_id, &sealed, now);
            }
            ServerMsg::SpacesChanged => self.refresh_spaces(io, None),
            ServerMsg::Ping => io.fx.push(Effect::WsSend(ClientMsg::Pong.encode())),
            ServerMsg::Pong => {}
        }
    }

    fn on_ack(&mut self, io: &mut Io, client_id: ClientEntryId, seq: u64, now: i64) {
        let Some((space, log_id)) = self.client_index.remove(&client_id) else { return };
        let me = self.id;
        let Some(log) = self.spaces.get_mut(&space).and_then(|s| s.logs.get_mut(&log_id)) else {
            return;
        };
        let Some(pos) = log.outbox.iter().position(|o| o.client_id == client_id) else { return };
        let o = log.outbox.remove(pos);
        io.remove(store::outbox_key(&me, &space, &log_id, &client_id));
        if seq == log.last_seq + 1 {
            log.record_point(seq, o.at, Some(me), o.end_vv, o.sealed.len(), SigCheck::Verified);
            self.drain_log(io, space, log_id, None, now);
        } else if seq > log.last_seq + 1 {
            log.acked_ahead.insert(seq, o);
            self.fetch_log(io, space, log_id);
        }
        self.mark_persist(now);
        self.report_status(io);
    }

    fn on_nack(&mut self, io: &mut Io, client_id: ClientEntryId, error: &str, now: i64) {
        let Some(&(space, log_id)) = self.client_index.get(&client_id) else { return };
        match error {
            "quota_exceeded" => {
                self.quota_hit = true;
                io.emit(Event::Banner {
                    kind: BannerKind::QuotaExceeded,
                    space: Some(space),
                    active: true,
                });
            }
            "forbidden" => {
                // Not allowed to write here any more: these edits can't be sent.
                io.emit(Event::Banner {
                    kind: BannerKind::WriteRefused,
                    space: Some(space),
                    active: true,
                });
                self.refresh_spaces(io, None);
            }
            "not_found" => self.refresh_spaces(io, None),
            _ => {}
        }
        if let Some(log) = self.spaces.get_mut(&space).and_then(|s| s.logs.get_mut(&log_id))
            && let Some(o) = log.outbox.iter_mut().find(|o| o.client_id == client_id)
        {
            o.sent = false;
        }
        let _ = now;
    }

    /// Applies whatever can be applied in a log and reports the effects.
    pub(crate) fn drain_log(
        &mut self,
        io: &mut Io,
        space: SpaceId,
        log_id: LogId,
        chunk_data: Option<(u64, Vec<u8>)>,
        now: i64,
    ) {
        let open = self.note_is_open(&space, &log_id);
        let signers = self.signers(&space);
        let Some(sp) = self.spaces.get_mut(&space) else { return };
        let keys = sp.epoch_keys.clone();
        let is_index = log_id == sp.index_log;
        let is_settings = sp.is_settings;
        let Some(log) = sp.logs.get_mut(&log_id) else { return };
        let applied = match log.drain(&space, &keys, &signers, chunk_data) {
            Ok(a) => a,
            Err(_) => {
                // An entry that won't open: skip it rather than wedge the log.
                let next = log.last_seq + 1;
                if let Some(bad) = log.ahead.remove(&next) {
                    let len = bad.sealed.len();
                    log.record_point(next, 0, None, Vec::new(), len, SigCheck::Invalid);
                }
                return self.drain_log(io, space, log_id, None, now);
            }
        };
        if applied.unknown_signer && !sp.members_fetched {
            // Learn (and pin) the members' keys; history checks again later.
            sp.members_fetched = true;
            self.fetch_members(io, space, None);
        }
        if !applied.note_batches.is_empty() && open {
            io.emit(Event::NoteChanged { space, note: log_id, batches: applied.note_batches });
        }
        if applied.count > 0 {
            self.mark_persist(now);
            if is_settings {
                io.emit(Event::SpacesChanged);
            } else if is_index {
                io.emit(Event::TreeChanged { space });
                self.index_changed(io, space, now);
            } else {
                // A note's last change and unread state are part of its row.
                io.emit(Event::TreeChanged { space });
            }
        }
        if let Some((seq, r)) = applied.needs_chunks {
            self.start_job(
                io,
                space,
                JobKind::EntryChunks { log: log_id, seq },
                r.chunks.clone(),
                Some(r),
            );
        }
        if applied.missing_epoch.is_some() {
            self.refresh_spaces(io, None);
        }
    }

    // ------------------------------------------------------------ catch-up

    pub(crate) fn start_catchup(&mut self, io: &mut Io, space: SpaceId, full: bool) {
        let Some(sp) = self.spaces.get_mut(&space) else { return };
        if sp.creating {
            return;
        }
        if sp.sync != SpaceSync::Idle {
            sp.resync = true;
            return;
        }
        sp.sync = SpaceSync::Changes { full };
        sp.retry_at = 0;
        let cursor = if full { 0 } else { sp.cursor };
        self.get(
            io,
            format!("/v1/spaces/{space}/changes?cursor={cursor}"),
            Pending::Changes { space, full },
        );
        self.report_status(io);
    }

    pub(crate) fn sync_tick(&mut self, io: &mut Io, now: i64) {
        let due: Vec<SpaceId> = self
            .spaces
            .values()
            .filter(|s| s.sync == SpaceSync::Idle && s.retry_at != 0 && s.retry_at <= now)
            .map(|s| s.id)
            .collect();
        for id in due {
            if let Some(sp) = self.spaces.get_mut(&id) {
                sp.retry_at = 0;
            }
            self.start_catchup(io, id, false);
        }
    }

    fn retry_later(&mut self, space: SpaceId, now: i64) {
        if let Some(sp) = self.spaces.get_mut(&space) {
            sp.sync = SpaceSync::Idle;
            sp.retry_at = now + 5_000;
            for l in sp.logs.values_mut() {
                l.fetching = false;
            }
        }
    }

    fn on_changes(&mut self, io: &mut Io, space: SpaceId, full: bool, r: Response, now: i64) {
        if r.status == 404 || r.status == 403 {
            self.retry_later(space, now);
            return self.refresh_spaces(io, None);
        }
        let Some(resp) = r.ok().then(|| r.parse::<ChangesResp>()).flatten() else {
            return self.retry_later(space, now);
        };
        let Some(sp) = self.spaces.get_mut(&space) else { return };
        // Rollback checks (§8.5).
        let mut rolled_back = resp.cursor < sp.cursor;
        for h in &resp.logs {
            if let Some(l) = sp.logs.get(&h.id)
                && h.head_seq < l.last_seq
            {
                rolled_back = true;
            }
        }
        if full {
            let listed: HashSet<LogId> = resp.logs.iter().map(|h| h.id).collect();
            let referenced: HashSet<LogId> = match sp.index() {
                Some(ix) => ix.notes().into_iter().filter_map(|(_, d)| d.note).collect(),
                None => HashSet::new(),
            };
            for l in sp.logs.values() {
                let expected = l.id == sp.index_log || referenced.contains(&l.id);
                if expected && l.last_seq > 0 && !listed.contains(&l.id) {
                    rolled_back = true;
                }
            }
            if !rolled_back {
                sp.verified = true;
                sp.persist_dirty = true;
            }
        }
        if rolled_back {
            sp.sync = SpaceSync::Idle;
            return self.rollback(io, space, now);
        }
        if full && sp.rollback {
            // The server has caught back up with everything we've seen.
            sp.rollback = false;
            sp.persist_dirty = true;
            io.emit(Event::Banner {
                kind: BannerKind::RollbackDetected,
                space: Some(space),
                active: false,
            });
            io.emit(Event::SpacesChanged);
            self.send_outbox(io);
        }
        let Some(sp) = self.spaces.get_mut(&space) else { return };
        let mut waiting = HashSet::new();
        for h in &resp.logs {
            let kind = sp.log_kind_for(&h.id);
            let log = sp.logs.entry(h.id).or_insert_with(|| Log::new(h.id, kind));
            log.server_head = log.server_head.max(h.head_seq);
            if let Some(c) = h.checkpoint {
                log.checkpoint = Some(c);
                log.since_checkpoint.0 = h.head_seq.saturating_sub(c.seq);
            } else {
                log.since_checkpoint.0 = h.head_seq;
            }
            if h.head_seq > log.last_seq {
                waiting.insert(h.id);
            }
        }
        if waiting.is_empty() {
            return self.finish_catchup(io, space, resp.cursor, now);
        }
        sp.sync = SpaceSync::Logs { cursor: resp.cursor, waiting: waiting.clone() };
        for id in waiting {
            self.fetch_log(io, space, id);
        }
    }

    /// Fetches a log from its checkpoint or from `last_seq`.
    pub(crate) fn fetch_log(&mut self, io: &mut Io, space: SpaceId, log_id: LogId) {
        let Some(log) = self.spaces.get_mut(&space).and_then(|s| s.logs.get_mut(&log_id)) else {
            return;
        };
        if log.fetching {
            log.fetch_wanted = true;
            return;
        }
        log.fetching = true;
        log.fetch_wanted = false;
        if log.last_seq == 0
            && let Some(c) = log.checkpoint
        {
            return self.start_job(
                io,
                space,
                JobKind::Checkpoint { log: log_id, checkpoint: c },
                vec![c.blob_id],
                None,
            );
        }
        let after = log.last_seq;
        self.get(
            io,
            format!(
                "/v1/spaces/{space}/logs/{log_id}/entries?after={after}&limit={}",
                limits::ENTRIES_PAGE
            ),
            Pending::Entries { space, log: log_id },
        );
    }

    fn on_entries(&mut self, io: &mut Io, space: SpaceId, log_id: LogId, r: Response, now: i64) {
        let Some(sp) = self.spaces.get_mut(&space) else { return };
        let Some(log) = sp.logs.get_mut(&log_id) else { return };
        log.fetching = false;
        if r.status == 404 {
            // The log is gone (purged elsewhere, or never appended).
            return self.log_caught_up(io, space, log_id, now);
        }
        let Some(resp) = r.ok().then(|| r.parse::<EntriesResp>()).flatten() else {
            return self.retry_later(space, now);
        };
        if resp.head_seq < log.last_seq {
            return self.rollback(io, space, now);
        }
        log.server_head = log.server_head.max(resp.head_seq);
        let got = resp.entries.len();
        for e in resp.entries {
            if e.seq > log.last_seq {
                log.ahead
                    .insert(e.seq, Incoming { sealed: e.sealed, author: e.author, sig: e.sig });
            }
        }
        self.drain_log(io, space, log_id, None, now);
        let log = &self.spaces[&space].logs[&log_id];
        if log.blocked.is_some() {
            return; // resumes when the chunks arrive
        }
        if log.last_seq < resp.head_seq && got > 0 {
            return self.fetch_log(io, space, log_id);
        }
        self.log_caught_up(io, space, log_id, now);
    }

    pub(crate) fn log_caught_up(&mut self, io: &mut Io, space: SpaceId, log_id: LogId, now: i64) {
        let Some(sp) = self.spaces.get_mut(&space) else { return };
        if let Some(log) = sp.logs.get_mut(&log_id)
            && log.fetch_wanted
        {
            log.fetch_wanted = false;
            return self.fetch_log(io, space, log_id);
        }
        if let SpaceSync::Logs { cursor, waiting } = &mut sp.sync {
            waiting.remove(&log_id);
            if waiting.is_empty() {
                let c = *cursor;
                self.finish_catchup(io, space, c, now);
            }
        }
    }

    fn finish_catchup(&mut self, io: &mut Io, space: SpaceId, cursor: u64, now: i64) {
        let Some(sp) = self.spaces.get_mut(&space) else { return };
        sp.cursor = sp.cursor.max(cursor);
        sp.sync = SpaceSync::Idle;
        sp.persist_dirty = true;
        let became_ready = !sp.ready;
        sp.ready = true;
        let verify = !sp.verified;
        let resync = std::mem::take(&mut sp.resync);
        let is_settings = sp.is_settings;
        self.mark_persist(now);
        if became_ready || is_settings {
            io.emit(Event::SpacesChanged);
        }
        if is_settings {
            self.ensure_space_order(now);
            if became_ready {
                // Shared spaces wait for the settings (their owners' pins).
                self.refresh_spaces(io, None);
            }
        }
        if verify {
            self.start_catchup(io, space, true);
        } else if resync {
            self.start_catchup(io, space, false);
        }
        self.report_status(io);
    }

    pub(crate) fn rollback(&mut self, io: &mut Io, space: SpaceId, now: i64) {
        if let Some(sp) = self.spaces.get_mut(&space) {
            if !sp.rollback {
                sp.rollback = true;
                sp.persist_dirty = true;
                io.emit(Event::Banner {
                    kind: BannerKind::RollbackDetected,
                    space: Some(space),
                    active: true,
                });
                io.emit(Event::SpacesChanged);
            }
            sp.sync = SpaceSync::Idle;
            // Check again later, with a full listing.
            sp.verified = false;
            sp.retry_at = now + 60_000;
        }
        self.mark_persist(now);
    }

    // ------------------------------------------------------------ spaces

    pub(crate) fn refresh_spaces(&mut self, io: &mut Io, op: Option<OpId>) {
        self.spaces_gen += 1;
        let generation = self.spaces_gen;
        self.get(io, "/v1/spaces".into(), Pending::Spaces { op, generation });
    }

    pub(crate) fn refresh_me(&mut self, io: &mut Io, op: Option<OpId>) {
        self.get(io, "/v1/me".into(), Pending::Me { op, unlocking: false });
    }

    fn put_device_label(&mut self, io: &mut Io) {
        let Some(session) = self.session_id else { return };
        let sealed = crate::crypto::seal(
            &self.keys.device_label,
            0,
            &crate::crypto::ad::device_label(&self.id, &session),
            io.cfg.device_label.as_bytes(),
            crate::crypto::Padding::Entry,
            &mut rand_core::OsRng,
        );
        if let Ok(label_sealed) = sealed {
            let body = Io::json(&PutSessionLabelReq { label_sealed });
            io.http(
                Method::Put,
                "/v1/sessions/current".into(),
                self.token(),
                body,
                Pending::PutLabel,
            );
        }
    }

    /// The keyring entries of a listing this account can trust: sealed to us
    /// and signed by the space's owner (spec/envelope.md §8.4). The owner is
    /// pinned in the settings document the first time a space appears, so the
    /// server can't name another one later, or on another device. `None`
    /// means "not yet": a shared space met before the settings document has
    /// loaded waits, since that's where the pins live.
    fn trusted_keyring(&mut self, info: &SpaceInfo, now: i64) -> Option<Vec<KeyringEntry>> {
        let claimed = info.owner.account_id;
        let pinned = self.settings().and_then(|s| s.space_owner(&info.id));
        let settings_ready = self.spaces.get(&self.settings_id).is_some_and(|s| s.ready);
        let owner = if info.id == self.settings_id {
            self.id
        } else if let Some(p) = pinned {
            p
        } else if claimed == self.id {
            self.id // checked against our own key, so a false claim gets nowhere
        } else if settings_ready {
            claimed // first sight: trust on first use, then pinned below
        } else {
            return None;
        };
        if claimed != owner {
            return Some(Vec::new());
        }
        let key = if owner == self.id {
            Some(self.identity.ed25519_public())
        } else {
            self.settings()
                .and_then(|s| s.contact(&owner))
                .map(|c| c.ed25519_public)
                .or_else(|| Some(info.owner.ed25519_public.clone()))
                .and_then(|k| <[u8; 32]>::try_from(k.as_slice()).ok())
        };
        let Some(key) = key else { return Some(Vec::new()) };
        let trusted: Vec<KeyringEntry> = info
            .keyring
            .iter()
            .filter(|e| verify_keyring(&key, &info.id, e.epoch, &self.id, &e.sealed, &e.sig))
            .cloned()
            .collect();
        if !trusted.is_empty() && pinned.is_none() && info.id != self.settings_id {
            if owner != self.id {
                let o = &info.owner;
                self.remember_contact(
                    &owner,
                    &o.username,
                    &o.x25519_public,
                    &o.ed25519_public,
                    now,
                );
            }
            let sid = self.settings_id;
            if let Some(s) = self.settings() {
                let _ = s.set_space_owner(&info.id, &owner);
            }
            self.touch_index(sid, now);
        }
        Some(trusted)
    }

    /// Applies a `/spaces` answer. Responses can arrive out of order, so one
    /// requested before a space was created (or deleted) here doesn't undo it.
    fn apply_space_list(&mut self, io: &mut Io, list: Vec<SpaceInfo>, generation: u64, now: i64) {
        let list: Vec<SpaceInfo> = list
            .into_iter()
            .filter(|s| self.deleted_spaces.get(&s.id).is_none_or(|&g| generation > g))
            .collect();
        let remote: HashSet<SpaceId> = list.iter().map(|s| s.id).collect();
        let mut new_ids = Vec::new();
        let mut rekeyed = Vec::new();
        for info in list {
            // Keys the space's owner didn't sign are never used (§8.4).
            let trusted = self.trusted_keyring(&info, now);
            let keyring = trusted.clone().unwrap_or_default();
            match self.spaces.get_mut(&info.id) {
                Some(sp) => {
                    if sp.role != info.role {
                        sp.role = info.role;
                        sp.persist_dirty = true;
                    }
                    if sp.creating {
                        sp.creating = false;
                        sp.persist_dirty = true;
                        new_ids.push(info.id);
                    }
                    if let Ok(true) = sp.absorb_keyring(&self.identity, &keyring) {
                        rekeyed.push(info.id);
                    }
                }
                None if trusted.is_none() => {}
                None => {
                    let mut keys = BTreeMap::new();
                    for e in &keyring {
                        if let Ok(k) = hpke::open_space_key(
                            self.identity.x25519_secret(),
                            &info.id,
                            e.epoch,
                            &e.sealed,
                        ) {
                            keys.insert(e.epoch, k);
                        }
                    }
                    if let Ok(sp) =
                        Space::new(info.id, info.role, keys, info.id == self.settings_id)
                    {
                        self.spaces.insert(info.id, sp);
                        new_ids.push(info.id);
                    }
                }
            }
        }
        // Spaces that vanished: deleted, or we were removed.
        let gone: Vec<SpaceId> = self
            .spaces
            .values()
            .filter(|s| !remote.contains(&s.id) && !s.creating && s.known_gen < generation)
            .map(|s| s.id)
            .collect();
        for id in gone {
            self.forget_space(io, &id);
        }
        // Spaces created offline that the server never got.
        let unsent: Vec<SpaceId> = self
            .spaces
            .values()
            .filter(|s| s.creating && !remote.contains(&s.id))
            .map(|s| s.id)
            .collect();
        for id in unsent {
            self.post_space(io, id, None);
        }
        // The settings space is made at signup and never again: one missing
        // from a listing is the server's doing, and a replacement made here
        // would hold settings under a key no other device has.
        self.spaces_fetched = true;
        for id in &new_ids {
            self.start_catchup(io, *id, false);
        }
        for id in rekeyed {
            let logs: Vec<LogId> = self.spaces[&id].logs.keys().copied().collect();
            for l in logs {
                self.drain_log(io, id, l, None, now);
            }
        }
        self.subscribe(io, new_ids);
        self.send_outbox(io);
        self.ensure_space_order(now);
        self.mark_persist(now);
        io.emit(Event::SpacesChanged);
    }

    /// Makes sure the settings document lists every space we can see.
    pub(crate) fn ensure_space_order(&mut self, now: i64) {
        let Some(settings) = self.spaces.get(&self.settings_id) else { return };
        if !settings.ready {
            return;
        }
        let ids: Vec<SpaceId> =
            self.spaces.keys().filter(|id| **id != self.settings_id).copied().collect();
        let listed = settings.settings().map(|s| s.spaces()).unwrap_or_default();
        let missing: Vec<SpaceId> = ids.into_iter().filter(|id| !listed.contains(id)).collect();
        if missing.is_empty() {
            return;
        }
        let sid = self.settings_id;
        let sp = self.spaces.get_mut(&sid).unwrap();
        if let Some(s) = sp.settings() {
            for id in missing {
                let _ = s.add_space(&id);
            }
        }
        let index_log = sp.index_log;
        if let Some(l) = sp.logs.get_mut(&index_log) {
            l.touched(now);
        }
    }

    /// Creates a space here and asks the server to create it.
    pub(crate) fn create_space(
        &mut self,
        io: &mut Io,
        now: i64,
        op: OpId,
        name: &str,
        is_settings: bool,
    ) -> SpaceId {
        let id = if is_settings { self.settings_id } else { SpaceId::new_random() };
        let key = Key32::new_random();
        let mut keys = BTreeMap::new();
        keys.insert(0, key);
        let mut sp = Space::new(id, Role::Owner, keys, is_settings).expect("epoch 0 key present");
        sp.creating = true;
        sp.ready = true;
        sp.verified = true;
        if !is_settings {
            if let Some(ix) = sp.index() {
                let _ = ix.set_name(name);
            }
            let il = sp.index_log;
            sp.logs.get_mut(&il).unwrap().touched(now);
        }
        self.spaces.insert(id, sp);
        if !is_settings {
            let sid = self.settings_id;
            if let Some(settings) = self.spaces.get_mut(&sid) {
                if let Some(s) = settings.settings() {
                    let _ = s.add_space(&id);
                }
                let il = settings.index_log;
                if let Some(l) = settings.logs.get_mut(&il) {
                    l.touched(now);
                }
            }
        }
        self.persist(io);
        self.post_space(io, id, if op == 0 { None } else { Some(op) });
        id
    }

    pub(crate) fn post_space(&mut self, io: &mut Io, id: SpaceId, op: Option<OpId>) {
        let Some(sp) = self.spaces.get(&id) else { return };
        let Some(k0) = sp.keys.get(&0) else { return };
        let Ok(sealed_key) =
            hpke::seal_space_key(&self.identity.x25519_public(), &id, 0, k0, &mut rand_core::OsRng)
        else {
            return;
        };
        let sig = sign_keyring(&self.identity, &id, 0, &self.id, &sealed_key);
        let body = Io::json(&CreateSpaceReq { id, sealed_key, sig });
        io.http(
            Method::Post,
            "/v1/spaces".into(),
            self.token(),
            body,
            Pending::CreateSpace { op, space: id },
        );
    }

    fn on_space_created(
        &mut self,
        io: &mut Io,
        op: Option<OpId>,
        space: SpaceId,
        r: Response,
        now: i64,
    ) {
        // 409: it already exists (a retry after a lost response).
        if r.ok() || r.status == 409 {
            let generation = self.spaces_gen;
            if let Some(sp) = self.spaces.get_mut(&space) {
                sp.creating = false;
                sp.persist_dirty = true;
                // Listings requested before now may not include it yet.
                sp.known_gen = generation;
            }
            self.subscribe(io, vec![space]);
            self.send_outbox(io);
            self.mark_persist(now);
            if let Some(op) = op {
                io.done(op, OpResult::Space(space));
            }
            io.emit(Event::SpacesChanged);
        } else if let Some(op) = op {
            // Still created locally; it'll be sent again later.
            io.done(op, OpResult::Space(space));
        }
    }

    // ------------------------------------------------------------ responses

    pub(crate) fn on_response(&mut self, io: &mut Io, p: Pending, r: Response, now: i64) {
        match p {
            Pending::Spaces { op, generation } => {
                if let Some(list) = r.ok().then(|| r.parse::<Vec<SpaceInfo>>()).flatten() {
                    self.apply_space_list(io, list, generation, now);
                    if let Some(op) = op {
                        io.done(op, OpResult::Ok);
                    }
                } else if let Some(op) = op {
                    io.done(op, r.op_error());
                }
            }
            Pending::Me { op, .. } => {
                if let Some(me) = r.ok().then(|| r.parse::<Me>()).flatten() {
                    let usage =
                        super::Usage { used_bytes: me.used_bytes, quota_bytes: me.quota_bytes };
                    if self.quota_hit && me.quota_bytes.is_none_or(|q| me.used_bytes < q) {
                        self.quota_hit = false;
                        io.emit(Event::Banner {
                            kind: BannerKind::QuotaExceeded,
                            space: None,
                            active: false,
                        });
                        self.send_outbox(io);
                    }
                    self.usage = Some(usage.clone());
                    if let Some(op) = op {
                        io.done(op, OpResult::Usage(usage));
                    }
                } else if let Some(op) = op {
                    io.done(op, r.op_error());
                }
            }
            Pending::PutLabel => {}
            Pending::CreateSpace { op, space } => self.on_space_created(io, op, space, r, now),
            Pending::Changes { space, full } => self.on_changes(io, space, full, r, now),
            Pending::Entries { space, log, .. } => self.on_entries(io, space, log, r, now),
            Pending::Sessions { op } => self.on_sessions(io, op, r),
            Pending::RevokeSession { op } => {
                io.done(op, if r.ok() { OpResult::Ok } else { r.op_error() })
            }
            Pending::DeleteSpace { op, space } => {
                if r.ok() || r.status == 404 {
                    self.deleted_spaces.insert(space, self.spaces_gen);
                    self.forget_space(io, &space);
                    let sid = self.settings_id;
                    if let Some(s) = self.spaces.get_mut(&sid) {
                        if let Some(d) = s.settings() {
                            let _ = d.remove_space(&space);
                        }
                        let il = s.index_log;
                        if let Some(l) = s.logs.get_mut(&il) {
                            l.touched(now);
                        }
                    }
                    io.emit(Event::SpacesChanged);
                    io.done(op, OpResult::Ok);
                } else {
                    io.done(op, r.op_error());
                }
            }
            Pending::BlobGet { job, index } => self.on_blob_get(io, job, index, r, now),
            Pending::BlobPut { space, blob, purpose } => {
                self.on_blob_put(io, space, blob, purpose, r, now)
            }
            Pending::BlobsMissing { space, purpose, blobs } => {
                self.on_blobs_missing(io, space, purpose, blobs, r, now)
            }
            Pending::BlobDelete { space, blob } => self.on_blob_deleted(io, space, blob, r, now),
            Pending::PutCheckpoint { space, log, checkpoint, old } => {
                self.on_checkpoint_put(io, space, log, checkpoint, old, r, now)
            }
            Pending::DeleteLog => {}
            Pending::HistoryEntries { op, space, log } => {
                self.on_history_entries(io, op, space, log, r)
            }
            Pending::UserKeys { .. }
            | Pending::Members { .. }
            | Pending::AddMember { .. }
            | Pending::RemoveMember { .. }
            | Pending::SetRole { .. }
            | Pending::RotateKeys { .. } => self.on_share_response(io, p, r, now),
            _ => {}
        }
    }

    /// Called after the index of a space changes (local or remote).
    pub(crate) fn index_changed(&mut self, io: &mut Io, space: SpaceId, now: i64) {
        // Notes the index references but we've never fetched: start them.
        let Some(sp) = self.spaces.get_mut(&space) else { return };
        let Some(ix) = sp.index() else { return };
        let notes: Vec<LogId> = ix.notes().into_iter().filter_map(|(_, d)| d.note).collect();
        for n in notes {
            sp.logs.entry(n).or_insert_with(|| Log::new(n, super::store::LogKind::Note));
        }
        let _ = (io, now);
    }

    /// Drops a document locally (purged or deleted).
    pub(crate) fn drop_log(&mut self, io: &mut Io, space: SpaceId, log: LogId) {
        if let Some(sp) = self.spaces.get_mut(&space)
            && let Some(l) = sp.logs.remove(&log)
        {
            for o in &l.outbox {
                self.client_index.remove(&o.client_id);
                io.remove(store::outbox_key(&self.id, &space, &log, &o.client_id));
            }
            io.remove(store::log_key(&self.id, &space, &log));
        }
        self.open_notes.retain(|(s, n)| !(*s == space && *n == log));
    }

    pub(crate) fn delete_log_remote(&mut self, io: &mut Io, space: SpaceId, log: LogId) {
        io.http(
            Method::Delete,
            format!("/v1/spaces/{space}/logs/{log}"),
            self.token(),
            HttpBody::Empty,
            Pending::DeleteLog,
        );
    }
}

#[allow(dead_code)]
fn _assert_doc_trait<T: Doc>() {}
