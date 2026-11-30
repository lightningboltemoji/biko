//! The hidden settings document: space order, preferences, the last open note
//! per space, and known contacts' keys (PLAN §7.2, stage 4).

use super::{Doc, as_bin, as_bool, as_i64, as_str, loro_err, val};
use crate::Error;
use crate::ids::{AccountId, LogId, SpaceId};
use loro::{LoroDoc, LoroMap, LoroMovableList, LoroValue, ValueOrContainer};
use serde::{Deserialize, Serialize};

const SPACES: &str = "spaces";
const PREFS: &str = "prefs";
const LAST_OPEN: &str = "last_open";
const CONTACTS: &str = "contacts";
/// Each space's owner as first seen, pinned for checking keyring signatures.
const OWNERS: &str = "owners";
/// Spaces whose key must rotate (a member left) and hasn't yet.
const ROTATIONS: &str = "rotations";
/// Per space this account owns, the members it added: only they get keys.
const ADDED: &str = "added";
/// Per space, the pinned notes and folders in order (node IDs).
const PINS: &str = "pins";
/// Per note log, the newest sequence number this account has looked at.
const SEEN: &str = "seen";

pub struct SettingsDoc {
    pub(crate) doc: LoroDoc,
}

impl Doc for SettingsDoc {
    fn loro(&self) -> &LoroDoc {
        &self.doc
    }
    fn from_loro(doc: LoroDoc) -> Self {
        SettingsDoc { doc }
    }
}

impl Default for SettingsDoc {
    fn default() -> Self {
        SettingsDoc::new()
    }
}

/// Keys we've seen for another account, for trust on first use.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Contact {
    pub account_id: AccountId,
    pub username: String,
    pub x25519_public: Vec<u8>,
    pub ed25519_public: Vec<u8>,
    pub verified: bool,
    pub first_seen: i64,
}

impl SettingsDoc {
    pub fn new() -> SettingsDoc {
        SettingsDoc { doc: LoroDoc::new() }
    }

    /// The account's spaces in order, duplicates from concurrent inserts removed.
    pub fn spaces(&self) -> Vec<SpaceId> {
        let list = self.doc.get_movable_list(SPACES);
        let mut out: Vec<SpaceId> = Vec::new();
        for i in 0..list.len() {
            if let Some(id) =
                val(list.get(i)).and_then(|v| as_str(&v)).and_then(|s| SpaceId::from_b64(&s))
                && !out.contains(&id)
            {
                out.push(id);
            }
        }
        out
    }

    fn positions(&self, id: &SpaceId) -> Vec<usize> {
        let list = self.doc.get_movable_list(SPACES);
        let key = id.to_b64();
        (0..list.len())
            .filter(|&i| val(list.get(i)).and_then(|v| as_str(&v)).as_deref() == Some(&key))
            .collect()
    }

    pub fn add_space(&self, id: &SpaceId) -> Result<(), Error> {
        if self.positions(id).is_empty() {
            let list = self.doc.get_movable_list(SPACES);
            list.push(id.to_b64()).map_err(loro_err)?;
            self.doc.commit();
        }
        Ok(())
    }

    pub fn remove_space(&self, id: &SpaceId) -> Result<(), Error> {
        let list = self.doc.get_movable_list(SPACES);
        for i in self.positions(id).into_iter().rev() {
            list.delete(i, 1).map_err(loro_err)?;
        }
        self.doc.get_map(LAST_OPEN).delete(&id.to_b64()).map_err(loro_err)?;
        self.doc.commit();
        Ok(())
    }

    /// Moves a space to position `to` in the visible (deduplicated) order.
    pub fn move_space(&self, id: &SpaceId, to: usize) -> Result<(), Error> {
        let order = self.spaces();
        let Some(from_vis) = order.iter().position(|s| s == id) else { return Ok(()) };
        if from_vis == to {
            return Ok(());
        }
        let list = self.doc.get_movable_list(SPACES);
        let from = self.positions(id)[0];
        // Target raw index: where the space now at `to` sits.
        let target_id = order[to.min(order.len() - 1)];
        let target = self.positions(&target_id)[0];
        list.mov(from, target).map_err(loro_err)?;
        self.doc.commit();
        Ok(())
    }

    pub fn pref(&self, key: &str) -> Option<LoroValue> {
        val(self.doc.get_map(PREFS).get(key))
    }

    pub fn pref_str(&self, key: &str) -> Option<String> {
        self.pref(key).and_then(|v| as_str(&v))
    }

    pub fn pref_i64(&self, key: &str) -> Option<i64> {
        self.pref(key).and_then(|v| as_i64(&v))
    }

    pub fn pref_bool(&self, key: &str) -> Option<bool> {
        self.pref(key).and_then(|v| as_bool(&v))
    }

    pub fn set_pref(&self, key: &str, v: impl Into<LoroValue>) -> Result<(), Error> {
        self.doc.get_map(PREFS).insert(key, v).map_err(loro_err)?;
        self.doc.commit();
        Ok(())
    }

    pub fn last_open(&self, space: &SpaceId) -> Option<LogId> {
        val(self.doc.get_map(LAST_OPEN).get(&space.to_b64()))
            .and_then(|v| as_str(&v))
            .and_then(|s| LogId::from_b64(&s))
    }

    pub fn set_last_open(&self, space: &SpaceId, note: Option<&LogId>) -> Result<(), Error> {
        let m = self.doc.get_map(LAST_OPEN);
        if self.last_open(space).as_ref() == note {
            return Ok(());
        }
        match note {
            Some(n) => m.insert(&space.to_b64(), n.to_b64()).map_err(loro_err)?,
            None => m.delete(&space.to_b64()).map_err(loro_err)?,
        }
        self.doc.commit();
        Ok(())
    }

    // ------------------------------------------------------- owners

    pub fn space_owner(&self, space: &SpaceId) -> Option<AccountId> {
        val(self.doc.get_map(OWNERS).get(&space.to_b64()))
            .and_then(|v| as_str(&v))
            .and_then(|s| AccountId::from_b64(&s))
    }

    /// Pins a space's owner. The first answer stays.
    pub fn set_space_owner(&self, space: &SpaceId, owner: &AccountId) -> Result<(), Error> {
        if self.space_owner(space).is_some() {
            return Ok(());
        }
        self.doc.get_map(OWNERS).insert(&space.to_b64(), owner.to_b64()).map_err(loro_err)?;
        self.doc.commit();
        Ok(())
    }

    pub fn rotation_pending(&self, space: &SpaceId) -> bool {
        val(self.doc.get_map(ROTATIONS).get(&space.to_b64()))
            .and_then(|v| as_bool(&v))
            .unwrap_or(false)
    }

    pub fn set_rotation_pending(&self, space: &SpaceId, pending: bool) -> Result<(), Error> {
        if self.rotation_pending(space) == pending {
            return Ok(());
        }
        let m = self.doc.get_map(ROTATIONS);
        if pending {
            m.insert(&space.to_b64(), true).map_err(loro_err)?;
        } else {
            m.delete(&space.to_b64()).map_err(loro_err)?;
        }
        self.doc.commit();
        Ok(())
    }

    /// Members this account added to a space it owns.
    pub fn added_members(&self, space: &SpaceId) -> Vec<AccountId> {
        match self.doc.get_map(ADDED).get(&space.to_b64()) {
            Some(ValueOrContainer::Container(loro::Container::Map(m))) => {
                m.keys().filter_map(|k| AccountId::from_b64(&k)).collect()
            }
            _ => Vec::new(),
        }
    }

    pub fn set_added_member(
        &self,
        space: &SpaceId,
        account: &AccountId,
        added: bool,
    ) -> Result<(), Error> {
        let m = self.doc.get_map(ADDED).ensure_mergeable_map(&space.to_b64()).map_err(loro_err)?;
        if added {
            m.insert(&account.to_b64(), true).map_err(loro_err)?;
        } else {
            m.delete(&account.to_b64()).map_err(loro_err)?;
        }
        self.doc.commit();
        Ok(())
    }

    // ------------------------------------------------------- pins

    fn pin_list(&self, space: &SpaceId) -> Option<LoroMovableList> {
        match self.doc.get_map(PINS).get(&space.to_b64())? {
            ValueOrContainer::Container(loro::Container::MovableList(l)) => Some(l),
            _ => None,
        }
    }

    /// The pinned node IDs of a space in order, duplicates from concurrent
    /// pins removed.
    pub fn pins(&self, space: &SpaceId) -> Vec<String> {
        let Some(list) = self.pin_list(space) else { return Vec::new() };
        let mut out: Vec<String> = Vec::new();
        for i in 0..list.len() {
            if let Some(id) = val(list.get(i)).and_then(|v| as_str(&v))
                && !out.contains(&id)
            {
                out.push(id);
            }
        }
        out
    }

    fn pin_positions(list: &LoroMovableList, node: &str) -> Vec<usize> {
        (0..list.len())
            .filter(|&i| val(list.get(i)).and_then(|v| as_str(&v)).as_deref() == Some(node))
            .collect()
    }

    /// Pins a node at the end. Returns whether anything changed.
    pub fn pin(&self, space: &SpaceId, node: &str) -> Result<bool, Error> {
        if self.pins(space).iter().any(|p| p == node) {
            return Ok(false);
        }
        let list = self
            .doc
            .get_map(PINS)
            .ensure_mergeable_movable_list(&space.to_b64())
            .map_err(loro_err)?;
        list.push(node).map_err(loro_err)?;
        self.doc.commit();
        Ok(true)
    }

    /// Returns whether anything changed.
    pub fn unpin(&self, space: &SpaceId, node: &str) -> Result<bool, Error> {
        let Some(list) = self.pin_list(space) else { return Ok(false) };
        let positions = Self::pin_positions(&list, node);
        if positions.is_empty() {
            return Ok(false);
        }
        for i in positions.into_iter().rev() {
            list.delete(i, 1).map_err(loro_err)?;
        }
        self.doc.commit();
        Ok(true)
    }

    /// Moves a pin to position `to` in the visible (deduplicated) order.
    pub fn move_pin(&self, space: &SpaceId, node: &str, to: usize) -> Result<bool, Error> {
        let order = self.pins(space);
        let Some(from_vis) = order.iter().position(|p| p == node) else { return Ok(false) };
        let Some(list) = self.pin_list(space) else { return Ok(false) };
        let to = to.min(order.len() - 1);
        if from_vis == to {
            return Ok(false);
        }
        let from = Self::pin_positions(&list, node)[0];
        let target = Self::pin_positions(&list, &order[to])[0];
        list.mov(from, target).map_err(loro_err)?;
        self.doc.commit();
        Ok(true)
    }

    // ------------------------------------------------------- seen

    /// The newest sequence number of a note's log this account has looked at.
    pub fn seen(&self, note: &LogId) -> u64 {
        val(self.doc.get_map(SEEN).get(&note.to_b64()))
            .and_then(|v| as_i64(&v))
            .map_or(0, |n| n.max(0) as u64)
    }

    /// Records that the note was looked at up to `seq`. Never goes backwards.
    /// Returns whether anything changed.
    pub fn set_seen(&self, note: &LogId, seq: u64) -> Result<bool, Error> {
        if seq <= self.seen(note) {
            return Ok(false);
        }
        self.doc.get_map(SEEN).insert(&note.to_b64(), seq as i64).map_err(loro_err)?;
        self.doc.commit();
        Ok(true)
    }

    pub fn forget_seen(&self, note: &LogId) -> Result<(), Error> {
        let m = self.doc.get_map(SEEN);
        if m.get(&note.to_b64()).is_some() {
            m.delete(&note.to_b64()).map_err(loro_err)?;
            self.doc.commit();
        }
        Ok(())
    }

    // ------------------------------------------------------- contacts

    fn contact_map(&self, id: &AccountId) -> Option<LoroMap> {
        match self.doc.get_map(CONTACTS).get(&id.to_b64())? {
            ValueOrContainer::Container(loro::Container::Map(m)) => Some(m),
            _ => None,
        }
    }

    pub fn contact(&self, id: &AccountId) -> Option<Contact> {
        let m = self.contact_map(id)?;
        let get = |k: &str| val(m.get(k));
        Some(Contact {
            account_id: *id,
            username: get("username").and_then(|v| as_str(&v)).unwrap_or_default(),
            x25519_public: get("x25519").and_then(|v| as_bin(&v)).unwrap_or_default(),
            ed25519_public: get("ed25519").and_then(|v| as_bin(&v)).unwrap_or_default(),
            verified: get("verified").and_then(|v| as_bool(&v)).unwrap_or(false),
            first_seen: get("first_seen").and_then(|v| as_i64(&v)).unwrap_or(0),
        })
    }

    /// Every pinned contact.
    pub fn contacts(&self) -> Vec<Contact> {
        self.doc
            .get_map(CONTACTS)
            .keys()
            .filter_map(|k| AccountId::from_b64(&k))
            .filter_map(|id| self.contact(&id))
            .collect()
    }

    pub fn put_contact(&self, c: &Contact) -> Result<(), Error> {
        let m = self
            .doc
            .get_map(CONTACTS)
            .ensure_mergeable_map(&c.account_id.to_b64())
            .map_err(loro_err)?;
        m.insert("username", c.username.as_str()).map_err(loro_err)?;
        m.insert("x25519", c.x25519_public.clone()).map_err(loro_err)?;
        m.insert("ed25519", c.ed25519_public.clone()).map_err(loro_err)?;
        m.insert("verified", c.verified).map_err(loro_err)?;
        m.insert("first_seen", c.first_seen).map_err(loro_err)?;
        self.doc.commit();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn space_order() {
        let s = SettingsDoc::new();
        let (a, b, c) = (SpaceId([1; 16]), SpaceId([2; 16]), SpaceId([3; 16]));
        for id in [a, b, c] {
            s.add_space(&id).unwrap();
        }
        s.add_space(&a).unwrap();
        assert_eq!(s.spaces(), vec![a, b, c]);
        s.move_space(&c, 0).unwrap();
        assert_eq!(s.spaces(), vec![c, a, b]);
        s.move_space(&c, 2).unwrap();
        assert_eq!(s.spaces(), vec![a, b, c]);
        s.remove_space(&b).unwrap();
        assert_eq!(s.spaces(), vec![a, c]);
    }

    #[test]
    fn concurrent_adds_dedupe() {
        let x = SettingsDoc::new();
        let y = SettingsDoc::from_snapshot(&x.snapshot()).unwrap();
        x.add_space(&SpaceId([1; 16])).unwrap();
        y.add_space(&SpaceId([1; 16])).unwrap();
        x.import_update(&y.export_all()).unwrap();
        assert_eq!(x.spaces(), vec![SpaceId([1; 16])]);
    }

    #[test]
    fn pins_order_and_moves() {
        let s = SettingsDoc::new();
        let sp = SpaceId([1; 16]);
        assert!(s.pins(&sp).is_empty());
        assert!(s.pin(&sp, "1@1").unwrap());
        assert!(s.pin(&sp, "2@1").unwrap());
        assert!(s.pin(&sp, "3@1").unwrap());
        assert!(!s.pin(&sp, "2@1").unwrap());
        assert_eq!(s.pins(&sp), vec!["1@1", "2@1", "3@1"]);
        assert!(s.move_pin(&sp, "3@1", 0).unwrap());
        assert_eq!(s.pins(&sp), vec!["3@1", "1@1", "2@1"]);
        assert!(s.unpin(&sp, "1@1").unwrap());
        assert!(!s.unpin(&sp, "1@1").unwrap());
        assert_eq!(s.pins(&sp), vec!["3@1", "2@1"]);
        assert!(s.pins(&SpaceId([2; 16])).is_empty());
    }

    #[test]
    fn concurrent_first_pins_merge() {
        let x = SettingsDoc::new();
        let y = SettingsDoc::from_snapshot(&x.snapshot()).unwrap();
        let sp = SpaceId([1; 16]);
        x.pin(&sp, "1@1").unwrap();
        y.pin(&sp, "2@2").unwrap();
        y.pin(&sp, "1@1").unwrap();
        x.import_update(&y.export_all()).unwrap();
        y.import_update(&x.export_all()).unwrap();
        let mut px = x.pins(&sp);
        px.sort();
        assert_eq!(px, vec!["1@1", "2@2"]);
        assert_eq!(x.pins(&sp), y.pins(&sp));
    }

    #[test]
    fn seen_only_moves_forward() {
        let s = SettingsDoc::new();
        let n = LogId([5; 16]);
        assert_eq!(s.seen(&n), 0);
        assert!(s.set_seen(&n, 7).unwrap());
        assert!(!s.set_seen(&n, 3).unwrap());
        assert!(!s.set_seen(&n, 7).unwrap());
        assert_eq!(s.seen(&n), 7);
        s.forget_seen(&n).unwrap();
        assert_eq!(s.seen(&n), 0);
    }

    #[test]
    fn prefs_last_open_contacts() {
        let s = SettingsDoc::new();
        s.set_pref("view", "markdown").unwrap();
        assert_eq!(s.pref_str("view").as_deref(), Some("markdown"));
        s.set_last_open(&SpaceId([1; 16]), Some(&LogId([2; 16]))).unwrap();
        assert_eq!(s.last_open(&SpaceId([1; 16])), Some(LogId([2; 16])));
        let c = Contact {
            account_id: AccountId([4; 16]),
            username: "bob".into(),
            x25519_public: vec![1; 32],
            ed25519_public: vec![2; 32],
            verified: false,
            first_seen: 9,
        };
        s.put_contact(&c).unwrap();
        assert_eq!(s.contact(&AccountId([4; 16])), Some(c));
    }
}
