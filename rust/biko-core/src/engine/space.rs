//! A space on this device: its keys, logs and catch-up state.

use super::log::{Log, LogDoc};
use super::store::{LogKind, SpaceRecord};
use crate::Error;
use crate::crypto::identity::Identity;
use crate::crypto::kdf::{self, EpochKeys};
use crate::crypto::{Key32, hpke};
use crate::doc::index::IndexDoc;
use crate::doc::settings::SettingsDoc;
use crate::ids::{AttachmentId, LogId, SpaceId};
use crate::protocol::{KeyringEntry, MemberInfo, Role};
use std::collections::{BTreeMap, HashMap, HashSet};

/// Where a space is in catching up with the server (§8.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpaceSync {
    Idle,
    /// Waiting on `changes`.
    Changes {
        full: bool,
    },
    /// Fetching the logs that moved; then the cursor becomes `cursor`.
    Logs {
        cursor: u64,
        waiting: HashSet<LogId>,
    },
}

pub struct Upload {
    pub record: super::store::UploadRecord,
    pub in_flight: bool,
    pub retry_at: i64,
}

pub struct Space {
    pub id: SpaceId,
    pub role: Role,
    pub keys: BTreeMap<u32, Key32>,
    pub epoch_keys: BTreeMap<u32, EpochKeys>,
    pub current_epoch: u32,
    pub index_log: LogId,
    pub is_settings: bool,
    pub cursor: u64,
    pub logs: HashMap<LogId, Log>,
    pub sync: SpaceSync,
    /// A higher cursor was announced while catching up.
    pub resync: bool,
    pub retry_at: i64,
    pub rollback: bool,
    pub verified: bool,
    pub persist_dirty: bool,
    pub members: Vec<MemberInfo>,
    /// Members were fetched this session to learn signers' keys.
    pub members_fetched: bool,
    pub uploads: HashMap<AttachmentId, Upload>,
    /// Created here and not yet confirmed by the server.
    pub creating: bool,
    /// Set once the first catch-up after unlock completes.
    pub ready: bool,
    /// The `/spaces` generation when this device last knew the space existed
    /// on the server; older listings can't remove it.
    pub known_gen: u64,
}

impl Space {
    pub fn new(
        id: SpaceId,
        role: Role,
        keys: BTreeMap<u32, Key32>,
        is_settings: bool,
    ) -> Result<Space, Error> {
        let k0 = keys.get(&0).ok_or_else(|| Error::Other("no epoch 0 key".into()))?;
        let index_log = kdf::index_log_id(k0);
        let epoch_keys = keys.iter().map(|(e, k)| (*e, EpochKeys::derive(k))).collect();
        let current_epoch = *keys.keys().max().unwrap();
        let mut logs = HashMap::new();
        let kind = if is_settings { LogKind::Settings } else { LogKind::Index };
        logs.insert(index_log, Log::new(index_log, kind));
        Ok(Space {
            id,
            role,
            keys,
            epoch_keys,
            current_epoch,
            index_log,
            is_settings,
            cursor: 0,
            logs,
            sync: SpaceSync::Idle,
            resync: false,
            retry_at: 0,
            rollback: false,
            verified: false,
            persist_dirty: true,
            members: Vec::new(),
            members_fetched: false,
            uploads: HashMap::new(),
            creating: false,
            ready: false,
            known_gen: 0,
        })
    }

    pub fn from_record(id: SpaceId, r: SpaceRecord, is_settings: bool) -> Result<Space, Error> {
        let keys = r.keys.iter().map(|(e, k)| (*e, Key32::from_bytes(*k))).collect();
        let mut s = Space::new(id, r.role, keys, is_settings)?;
        s.current_epoch = s.current_epoch.max(r.current_epoch);
        s.cursor = r.cursor;
        s.rollback = r.rollback;
        // Verified once per session, against a full listing (§8.5).
        s.verified = false;
        s.creating = r.creating;
        s.persist_dirty = false;
        s.ready = true;
        Ok(s)
    }

    pub fn to_record(&self) -> SpaceRecord {
        SpaceRecord {
            role: self.role,
            current_epoch: self.current_epoch,
            keys: self.keys.iter().map(|(e, k)| (*e, *k.expose())).collect(),
            cursor: self.cursor,
            rollback: self.rollback,
            verified: self.verified,
            creating: self.creating,
        }
    }

    /// Opens keyring entries sealed to us and adds any new epochs.
    pub fn absorb_keyring(
        &mut self,
        identity: &Identity,
        keyring: &[KeyringEntry],
    ) -> Result<bool, Error> {
        let mut changed = false;
        for e in keyring {
            if self.keys.contains_key(&e.epoch) {
                continue;
            }
            let k = hpke::open_space_key(identity.x25519_secret(), &self.id, e.epoch, &e.sealed)?;
            self.epoch_keys.insert(e.epoch, EpochKeys::derive(&k));
            self.keys.insert(e.epoch, k);
            changed = true;
        }
        if let Some(&max) = self.keys.keys().max()
            && max > self.current_epoch
        {
            self.current_epoch = max;
            changed = true;
        }
        if changed {
            self.persist_dirty = true;
        }
        Ok(changed)
    }

    pub fn index(&self) -> Option<&IndexDoc> {
        self.logs.get(&self.index_log)?.doc.index()
    }

    pub fn settings(&self) -> Option<&SettingsDoc> {
        self.logs.get(&self.index_log)?.doc.settings()
    }

    pub fn name(&self) -> String {
        self.index().map(|i| i.name()).unwrap_or_default()
    }

    /// Whether edits are allowed here. During a rollback they stay local
    /// (they're not sent), so editing continues.
    pub fn can_write(&self) -> bool {
        self.role.can_write()
    }

    /// The log for a note, created empty if this device hasn't seen it yet.
    pub fn note_log(&mut self, id: LogId) -> &mut Log {
        self.logs.entry(id).or_insert_with(|| Log::new(id, LogKind::Note))
    }

    pub fn log_kind_for(&self, id: &LogId) -> LogKind {
        if *id == self.index_log {
            if self.is_settings { LogKind::Settings } else { LogKind::Index }
        } else {
            LogKind::Note
        }
    }

    pub fn pending_entries(&self) -> usize {
        self.logs.values().map(|l| l.outbox.len()).sum()
    }

    pub fn current_keys(&self) -> (u32, &EpochKeys) {
        (self.current_epoch, &self.epoch_keys[&self.current_epoch])
    }

    pub fn note_doc(&self, id: &LogId) -> Option<&crate::doc::note::NoteDoc> {
        match &self.logs.get(id)?.doc {
            LogDoc::Note(n) => Some(n),
            _ => None,
        }
    }
}
