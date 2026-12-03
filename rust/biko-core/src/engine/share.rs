//! Sharing between accounts (PLAN stage 4): members, roles, key rotation,
//! safety codes, and live cursors.

use super::account::Account;
use super::{
    Effect, Engine, Event, HttpBody, Io, Member, Method, OpId, OpResult, Pending, PresenceInfo,
    Response, SafetyCheck,
};
use crate::crypto::identity::sign_keyring;
use crate::crypto::kdf::EpochKeys;
use crate::crypto::{Key32, Padding, ad, hpke, open, seal, sealed_epoch};
use crate::doc::Doc;
use crate::doc::settings::Contact;
use crate::doc::text::utf16_len;
use crate::ids::{AccountId, LogId, SpaceId};
use crate::payload::{self, PresencePayload};
use crate::protocol::{
    AddMemberReq, ClientMsg, KeyringEntry, MemberInfo, MemberKey, Role, RotateKeysReq, SetRoleReq,
    UserKeys,
};
use std::collections::HashMap;

/// At most this often per note (10 a second, §8.7).
const PRESENCE_MIN_MS: i64 = 100;

#[derive(Default)]
pub struct PresenceState {
    last_sent: HashMap<(SpaceId, LogId), i64>,
    /// A selection waiting for the rate limit: UTF-16 (anchor, head).
    queued: HashMap<(SpaceId, LogId), (usize, usize)>,
}

/// A short code two people compare to check they see the same keys.
/// Symmetric in its two arguments.
pub fn safety_code(a: (&AccountId, &[u8], &[u8]), b: (&AccountId, &[u8], &[u8])) -> String {
    let (first, second) = if a.0.0 <= b.0.0 { (a, b) } else { (b, a) };
    let mut h = blake3::Hasher::new_derive_key("biko v1 safety code");
    for (id, x, ed) in [first, second] {
        h.update(&id.0);
        h.update(x);
        h.update(ed);
    }
    let out = h.finalize();
    let b = out.as_bytes();
    (0..5)
        .map(|i| {
            let n = u32::from_be_bytes(b[i * 4..i * 4 + 4].try_into().unwrap()) % 100_000;
            format!("{n:05}")
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn utf16_to_unicode(text: &str, pos16: usize) -> usize {
    let mut acc = 0;
    for (i, c) in text.chars().enumerate() {
        if acc >= pos16 {
            return i;
        }
        acc += c.len_utf16();
    }
    text.chars().count()
}

fn unicode_to_utf16(text: &str, pos: usize) -> usize {
    text.chars().take(pos).map(char::len_utf16).sum()
}

impl Account {
    fn my_code_with(&self, other: &AccountId, x: &[u8], ed: &[u8]) -> String {
        safety_code(
            (&self.id, &self.identity.x25519_public(), &self.identity.ed25519_public()),
            (other, x, ed),
        )
    }

    /// Compares keys with what we saw first for this account.
    fn check_contact(&self, id: &AccountId, x: &[u8], ed: &[u8]) -> (bool, bool, bool) {
        match self.settings().and_then(|s| s.contact(id)) {
            None => (false, false, false),
            Some(c) => (true, c.x25519_public != x || c.ed25519_public != ed, c.verified),
        }
    }

    pub(crate) fn remember_contact(
        &mut self,
        id: &AccountId,
        username: &str,
        x: &[u8],
        ed: &[u8],
        now: i64,
    ) {
        let sid = self.settings_id;
        let Some(s) = self.settings() else { return };
        if s.contact(id).is_some() {
            return;
        }
        let _ = s.put_contact(&Contact {
            account_id: *id,
            username: username.into(),
            x25519_public: x.to_vec(),
            ed25519_public: ed.to_vec(),
            verified: false,
            first_seen: now,
        });
        self.touch_index(sid, now);
    }

    pub(crate) fn fetch_members(&mut self, io: &mut Io, space: SpaceId, op: Option<OpId>) {
        let p = Pending::Members { op, space, rotate: false };
        self.get(io, format!("/v1/spaces/{space}/members"), p);
    }

    /// Rotates from a fresh member list, never a remembered one (§6.4).
    fn fetch_members_and_rotate(&mut self, io: &mut Io, space: SpaceId, op: Option<OpId>) {
        let p = Pending::Members { op, space, rotate: true };
        self.get(io, format!("/v1/spaces/{space}/members"), p);
    }

    fn members_view(&self, space: &SpaceId) -> Vec<Member> {
        let Some(sp) = self.spaces.get(space) else { return Vec::new() };
        sp.members
            .iter()
            .map(|m| {
                let is_me = m.account_id == self.id;
                let (_, changed, verified) =
                    self.check_contact(&m.account_id, &m.x25519_public, &m.ed25519_public);
                Member {
                    account_id: m.account_id,
                    username: m.username.clone(),
                    role: m.role,
                    is_me,
                    safety_code: if is_me {
                        String::new()
                    } else {
                        self.my_code_with(&m.account_id, &m.x25519_public, &m.ed25519_public)
                    },
                    verified,
                    key_changed: changed,
                }
            })
            .collect()
    }

    /// Seals every epoch key of a space to a member, signed as its owner.
    fn keyring_for(
        &self,
        space: &SpaceId,
        member: &AccountId,
        x25519: &[u8],
    ) -> Option<Vec<KeyringEntry>> {
        let x: [u8; 32] = x25519.try_into().ok()?;
        let sp = self.spaces.get(space)?;
        sp.keys
            .iter()
            .map(|(e, k)| {
                hpke::seal_space_key(&x, space, *e, k, &mut rand_core::OsRng).ok().map(|sealed| {
                    let sig = sign_keyring(&self.identity, space, *e, member, &sealed);
                    KeyringEntry { epoch: *e, sealed, sig }
                })
            })
            .collect()
    }

    /// Whether a listed member is someone this account added to the space,
    /// with the keys it saw then: only they get a rotated key, so a member the
    /// server slipped into the list, or one whose keys it swapped, doesn't.
    fn pinned_member(&self, space: &SpaceId, m: &MemberInfo) -> bool {
        let Some(s) = self.settings() else { return false };
        s.added_members(space).contains(&m.account_id)
            && s.contact(&m.account_id).is_some_and(|c| {
                c.x25519_public == m.x25519_public && c.ed25519_public == m.ed25519_public
            })
    }

    /// A fresh epoch sealed to everyone left (§6.4): after removing someone,
    /// when someone leaves, and again later if it didn't get through.
    fn rotate(&mut self, io: &mut Io, space: SpaceId, removed: AccountId, op: Option<OpId>) {
        let Some(sp) = self.spaces.get(&space) else { return };
        let epoch = sp.current_epoch + 1;
        let key = Key32::new_random();
        let mut sealed = Vec::new();
        let mut refused = Vec::new();
        for m in sp.members.iter().filter(|m| m.account_id != removed && m.account_id != self.id) {
            if !self.pinned_member(&space, m) {
                refused.push(m.username.clone());
                continue;
            }
            let Ok(x) = <[u8; 32]>::try_from(m.x25519_public.as_slice()) else { continue };
            if let Ok(s) = hpke::seal_space_key(&x, &space, epoch, &key, &mut rand_core::OsRng) {
                let sig = sign_keyring(&self.identity, &space, epoch, &m.account_id, &s);
                sealed.push(MemberKey { account_id: m.account_id, sealed: s, sig });
            }
        }
        if !refused.is_empty() {
            // The server must get a key for every member, so this fails; the
            // rotation stays pending until it's sorted out.
            if let Some(op) = op {
                io.done(
                    op,
                    OpResult::err(
                        "key_changed",
                        format!(
                            "The space's key wasn't changed: {} isn't someone you added, or their keys changed. Compare safety codes, or remove them.",
                            refused.join(", ")
                        ),
                    ),
                );
            }
            return;
        }
        if let Ok(s) = hpke::seal_space_key(
            &self.identity.x25519_public(),
            &space,
            epoch,
            &key,
            &mut rand_core::OsRng,
        ) {
            let sig = sign_keyring(&self.identity, &space, epoch, &self.id, &s);
            sealed.push(MemberKey { account_id: self.id, sealed: s, sig });
        }
        let body = Io::json(&RotateKeysReq { epoch, sealed });
        io.http(
            Method::Post,
            format!("/v1/spaces/{space}/keys"),
            self.token(),
            body,
            Pending::RotateKeys { op, space, epoch, key },
        );
    }

    pub(crate) fn on_share_response(&mut self, io: &mut Io, p: Pending, r: Response, now: i64) {
        match p {
            Pending::Members { op, space, rotate: rotate_now } => {
                let Some(list) = r.ok().then(|| r.parse::<Vec<MemberInfo>>()).flatten() else {
                    if let Some(op) = op {
                        io.done(op, r.op_error());
                    }
                    return;
                };
                for m in &list {
                    if m.account_id != self.id {
                        self.remember_contact(
                            &m.account_id,
                            &m.username,
                            &m.x25519_public,
                            &m.ed25519_public,
                            now,
                        );
                    }
                }
                let mut rotate = false;
                if let Some(sp) = self.spaces.get_mut(&space) {
                    // Someone the owner knew is gone (they left): rotate.
                    let left = !sp.members.is_empty()
                        && sp
                            .members
                            .iter()
                            .any(|m| !list.iter().any(|n| n.account_id == m.account_id));
                    rotate = sp.role == Role::Owner && left;
                    sp.members = list;
                }
                let owned = self.spaces.get(&space).is_some_and(|s| s.role == Role::Owner);
                let sid = self.settings_id;
                if owned && let Some(s) = self.settings() {
                    if rotate {
                        let _ = s.set_rotation_pending(&space, true);
                    }
                    rotate = s.rotation_pending(&space);
                }
                if rotate_now {
                    // Pending was set by the caller; this is the fresh list.
                    return self.rotate(io, space, AccountId::default(), op);
                }
                if rotate {
                    self.touch_index(sid, now);
                    self.rotate(io, space, AccountId::default(), None);
                }
                if let Some(op) = op {
                    let v = self.members_view(&space);
                    io.done(op, OpResult::Members(v));
                }
                io.emit(Event::SpacesChanged);
            }
            Pending::UserKeys { op, space, role, verify_only } => {
                let Some(k) = r.ok().then(|| r.parse::<UserKeys>()).flatten() else {
                    let res = if r.status == 404 {
                        OpResult::err("not_found", "No account with that username.")
                    } else {
                        r.op_error()
                    };
                    return io.done(op, res);
                };
                if k.account_id == self.id {
                    return io.done(op, OpResult::err("bad_request", "That's you."));
                }
                let (known, mut key_changed, _) =
                    self.check_contact(&k.account_id, &k.x25519_public, &k.ed25519_public);
                // The same name under another account is a change too.
                if let Some(s) = self.settings() {
                    key_changed |= s.contacts().iter().any(|c| {
                        c.username.eq_ignore_ascii_case(&k.username) && c.account_id != k.account_id
                    });
                }
                if verify_only {
                    let code =
                        self.my_code_with(&k.account_id, &k.x25519_public, &k.ed25519_public);
                    return io.done(
                        op,
                        OpResult::Safety(SafetyCheck {
                            account_id: k.account_id,
                            username: k.username,
                            safety_code: code,
                            known,
                            key_changed,
                        }),
                    );
                }
                let Some(space) = space else { return };
                if key_changed {
                    // Never seal a space's keys to keys we haven't seen before
                    // for someone we know (trust on first use, §6.4).
                    return io.done(
                        op,
                        OpResult::err(
                            "key_changed",
                            format!(
                                "{}'s keys aren't the ones you saw before, so the space wasn't shared. Compare safety codes with them first.",
                                k.username
                            ),
                        ),
                    );
                }
                let Some(keyring) = self.keyring_for(&space, &k.account_id, &k.x25519_public)
                else {
                    return io.done(op, OpResult::err("crypto", "Couldn't seal the space key."));
                };
                self.remember_contact(
                    &k.account_id,
                    &k.username,
                    &k.x25519_public,
                    &k.ed25519_public,
                    now,
                );
                let body = Io::json(&AddMemberReq { account_id: k.account_id, role, keyring });
                io.http(
                    Method::Post,
                    format!("/v1/spaces/{space}/members"),
                    self.token(),
                    body,
                    Pending::AddMember { op, space, account: k.account_id },
                );
            }
            Pending::AddMember { op, space, account } => {
                if r.ok() {
                    let sid = self.settings_id;
                    if let Some(s) = self.settings() {
                        let _ = s.set_added_member(&space, &account, true);
                    }
                    self.touch_index(sid, now);
                    self.fetch_members(io, space, Some(op));
                } else {
                    io.done(op, r.op_error());
                }
            }
            Pending::SetRole { op, space } => {
                if r.ok() {
                    self.fetch_members(io, space, Some(op));
                } else {
                    io.done(op, r.op_error());
                }
            }
            Pending::RemoveMember { op, space, account } => {
                if !r.ok() {
                    return io.done(op, r.op_error());
                }
                if account == self.id {
                    // Left the space.
                    self.deleted_spaces.insert(space, self.spaces_gen);
                    self.forget_space(io, &space);
                    let sid = self.settings_id;
                    if let Some(s) = self.settings() {
                        let _ = s.remove_space(&space);
                    }
                    self.touch_index(sid, now);
                    io.emit(Event::SpacesChanged);
                    return io.done(op, OpResult::Ok);
                }
                let sid = self.settings_id;
                if let Some(s) = self.settings() {
                    let _ = s.set_rotation_pending(&space, true);
                    let _ = s.set_added_member(&space, &account, false);
                }
                self.touch_index(sid, now);
                if let Some(sp) = self.spaces.get_mut(&space) {
                    sp.members.retain(|m| m.account_id != account);
                }
                self.fetch_members_and_rotate(io, space, Some(op));
            }
            Pending::RotateKeys { op, space, epoch, key } => {
                if r.ok() {
                    if let Some(sp) = self.spaces.get_mut(&space) {
                        sp.epoch_keys.insert(epoch, EpochKeys::derive(&key));
                        sp.keys.insert(epoch, key);
                        sp.current_epoch = sp.current_epoch.max(epoch);
                        sp.persist_dirty = true;
                    }
                    let sid = self.settings_id;
                    if let Some(s) = self.settings() {
                        let _ = s.set_rotation_pending(&space, false);
                    }
                    self.touch_index(sid, now);
                    self.mark_persist(now);
                    self.fetch_members(io, space, op);
                } else if let Some(op) = op {
                    // Still pending; tried again with the next member list.
                    io.done(op, r.op_error());
                }
            }
            _ => {}
        }
    }

    // ------------------------------------------------------------ presence

    /// Presence goes only where someone else might be looking, which takes
    /// the member list: asked for here if nothing has fetched it yet, so a
    /// note opened straight from Go to or a link shows its reader too.
    pub(crate) fn presence_open(&mut self, io: &mut Io, space: SpaceId, _note: LogId) {
        if self.spaces.get(&space).is_some_and(|sp| sp.members.is_empty()) {
            self.fetch_members(io, space, None);
        }
    }

    pub(crate) fn presence_close(&mut self, io: &mut Io, space: SpaceId, note: LogId) {
        self.presence.queued.remove(&(space, note));
        self.send_presence(io, space, note, None);
    }

    pub(crate) fn presence_reset(&mut self, _io: &mut Io) {
        self.presence.last_sent.clear();
    }

    pub(crate) fn set_presence(
        &mut self,
        io: &mut Io,
        space: SpaceId,
        note: LogId,
        sel: (usize, usize),
        now: i64,
    ) {
        let key = (space, note);
        let last = self.presence.last_sent.get(&key).copied().unwrap_or(0);
        if now - last < PRESENCE_MIN_MS {
            self.presence.queued.insert(key, sel);
            return;
        }
        self.presence.last_sent.insert(key, now);
        self.send_presence(io, space, note, Some(sel));
    }

    pub(crate) fn presence_tick(&mut self, io: &mut Io, now: i64) {
        let due: Vec<((SpaceId, LogId), (usize, usize))> = self
            .presence
            .queued
            .iter()
            .filter(|(k, _)| {
                now - self.presence.last_sent.get(k).copied().unwrap_or(0) >= PRESENCE_MIN_MS
            })
            .map(|(k, v)| (*k, *v))
            .collect();
        for (k, sel) in due {
            self.presence.queued.remove(&k);
            self.presence.last_sent.insert(k, now);
            self.send_presence(io, k.0, k.1, Some(sel));
        }
    }

    fn send_presence(
        &mut self,
        io: &mut Io,
        space: SpaceId,
        note: LogId,
        sel: Option<(usize, usize)>,
    ) {
        if !self.is_online() {
            return;
        }
        let Some(sp) = self.spaces.get(&space) else { return };
        // Only worth sending where someone else might be looking. A list
        // the server sent always holds the owner, so an empty one is one not
        // fetched yet: it might be shared.
        if sp.members.len() == 1 && self.open_notes.len() < 2 {
            return;
        }
        let (anchor, head) = match (sel, sp.note_doc(&note)) {
            (Some((a, h)), Some(n)) => {
                let text = n.text();
                let t = n.loro().get_text(crate::doc::note::BODY);
                let cur = |p: usize| {
                    t.get_cursor(utf16_to_unicode(&text, p), loro::cursor::Side::Middle)
                        .map(|c| c.encode())
                        .unwrap_or_default()
                };
                (cur(a), cur(h))
            }
            _ => (Vec::new(), Vec::new()),
        };
        let (epoch, keys) = sp.current_keys();
        let payload =
            payload::encode(&PresencePayload { v: 1, name: self.username.clone(), anchor, head });
        let Ok(sealed) = seal(
            &keys.presence,
            epoch,
            &ad::presence(&space, &note, epoch),
            &payload,
            Padding::Entry,
            &mut rand_core::OsRng,
        ) else {
            return;
        };
        io.fx.push(Effect::WsSend(
            ClientMsg::Presence { space_id: space, log_id: note, sealed }.encode(),
        ));
    }

    pub(crate) fn on_presence(
        &mut self,
        io: &mut Io,
        space: SpaceId,
        note: LogId,
        who: AccountId,
        sealed: &[u8],
        _now: i64,
    ) {
        if !self.note_is_open(&space, &note) {
            return;
        }
        let Some(sp) = self.spaces.get(&space) else { return };
        let Ok(epoch) = sealed_epoch(sealed) else { return };
        let Some(keys) = sp.epoch_keys.get(&epoch) else { return };
        let Ok(plain) = open(&keys.presence, &ad::presence(&space, &note, epoch), sealed) else {
            return;
        };
        let Ok(p) = payload::decode::<PresencePayload>(&plain) else { return };
        let selection = match sp.note_doc(&note) {
            Some(n) if !p.anchor.is_empty() => {
                let text = n.text();
                let resolve = |b: &[u8]| -> Option<usize> {
                    let c = loro::cursor::Cursor::decode(b).ok()?;
                    let pos = n.loro().get_cursor_pos(&c).ok()?;
                    Some(unicode_to_utf16(&text, pos.current.pos).min(utf16_len(&text)))
                };
                resolve(&p.anchor).zip(resolve(&p.head))
            }
            _ => None,
        };
        io.emit(Event::Presence(PresenceInfo {
            space,
            note,
            account: who,
            name: p.name,
            selection,
        }));
    }
}

impl Engine {
    /// The members of a space with safety codes; arrives as `OpDone`.
    pub fn members(&mut self, op: OpId, space: &SpaceId) {
        let space = *space;
        self.with_account(|a, io, _| a.fetch_members(io, space, Some(op)));
    }

    /// Looks up an account's keys and our safety code with it.
    pub fn check_user(&mut self, op: OpId, username: &str) {
        let Some(u) = crate::protocol::normalize_username(username) else {
            return self.io.done(op, OpResult::err("not_found", "No account with that username."));
        };
        self.with_account(|a, io, _| {
            a.get(
                io,
                format!("/v1/users/{u}/keys"),
                Pending::UserKeys { op, space: None, role: Role::Viewer, verify_only: true },
            );
        });
    }

    /// Shares a space with another account.
    pub fn add_member(&mut self, op: OpId, space: &SpaceId, username: &str, role: Role) {
        let Some(u) = crate::protocol::normalize_username(username) else {
            return self.io.done(op, OpResult::err("not_found", "No account with that username."));
        };
        let space = *space;
        self.with_account(|a, io, _| {
            if a.role(&space) != Some(Role::Owner) {
                return io
                    .done(op, OpResult::err("forbidden", "Only the owner can share this space."));
            }
            a.get(
                io,
                format!("/v1/users/{u}/keys"),
                Pending::UserKeys { op, space: Some(space), role, verify_only: false },
            );
        });
    }

    /// Removes a member and rotates the space key. With your own account ID, leaves.
    pub fn remove_member(&mut self, op: OpId, space: &SpaceId, account: &AccountId) {
        let (space, account) = (*space, *account);
        self.with_account(|a, io, _| {
            io.http(
                Method::Delete,
                format!("/v1/spaces/{space}/members/{account}"),
                a.token(),
                HttpBody::Empty,
                Pending::RemoveMember { op, space, account },
            );
        });
    }

    pub fn set_role(&mut self, op: OpId, space: &SpaceId, account: &AccountId, role: Role) {
        let (space, account) = (*space, *account);
        self.with_account(|a, io, _| {
            let body = Io::json(&SetRoleReq { role });
            io.http(
                Method::Put,
                format!("/v1/spaces/{space}/members/{account}"),
                a.token(),
                body,
                Pending::SetRole { op, space },
            );
        });
    }

    /// Marks an account's keys as checked in person. `safety_code` is the code
    /// the person compared: the keys are pinned only if they still produce
    /// it, so keys swapped while the code was on screen don't get trusted.
    /// Returns whether they were marked.
    pub fn verify_member(
        &mut self,
        space: &SpaceId,
        account: &AccountId,
        safety_code: &str,
    ) -> bool {
        let compared = safety_code.split_whitespace().collect::<Vec<_>>().join(" ");
        self.with_account(|a, _io, now| {
            let Some(m) = a
                .spaces
                .get(space)
                .and_then(|s| s.members.iter().find(|m| m.account_id == *account))
                .cloned()
            else {
                return false;
            };
            if a.my_code_with(&m.account_id, &m.x25519_public, &m.ed25519_public) != compared {
                return false;
            }
            let sid = a.settings_id;
            if let Some(s) = a.settings() {
                let first_seen = s.contact(account).map_or(now, |c| c.first_seen);
                let _ = s.put_contact(&Contact {
                    account_id: m.account_id,
                    username: m.username,
                    x25519_public: m.x25519_public,
                    ed25519_public: m.ed25519_public,
                    verified: true,
                    first_seen,
                });
            }
            a.touch_index(sid, now);
            true
        })
        .unwrap_or(false)
    }

    /// Tells others where this device's cursor is in a note.
    pub fn set_presence(&mut self, space: &SpaceId, note: &LogId, anchor: usize, head: usize) {
        let (space, note) = (*space, *note);
        self.with_account(|a, io, now| a.set_presence(io, space, note, (anchor, head), now));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safety_code_is_symmetric() {
        let a = (AccountId([1; 16]), [2u8; 32], [3u8; 32]);
        let b = (AccountId([4; 16]), [5u8; 32], [6u8; 32]);
        let ab = safety_code((&a.0, &a.1, &a.2), (&b.0, &b.1, &b.2));
        let ba = safety_code((&b.0, &b.1, &b.2), (&a.0, &a.1, &a.2));
        assert_eq!(ab, ba);
        assert_eq!(ab.len(), 29);
        let c = safety_code((&a.0, &a.1, &a.2), (&b.0, &[7u8; 32], &b.2));
        assert_ne!(ab, c);
    }
}
