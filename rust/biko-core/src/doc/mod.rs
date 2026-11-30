//! The CRDT documents (PLAN §7) and the markdown helpers both editors share.

pub mod index;
pub mod md;
pub mod note;
pub mod settings;
pub mod text;
pub mod title;

use crate::Error;
use loro::{ExportMode, Frontiers, LoroDoc, LoroValue, ValueOrContainer, VersionVector};

pub(crate) fn loro_err(e: impl std::fmt::Display) -> Error {
    Error::Other(format!("crdt: {e}"))
}

/// What every document type shares: export, import, snapshots and history.
pub trait Doc: Sized {
    fn loro(&self) -> &LoroDoc;
    fn from_loro(doc: LoroDoc) -> Self;

    fn from_snapshot(bytes: &[u8]) -> Result<Self, Error> {
        let doc = LoroDoc::from_snapshot(bytes).map_err(loro_err)?;
        Ok(Self::from_loro(doc))
    }

    /// Full snapshot with history, for the local cache.
    fn snapshot(&self) -> Vec<u8> {
        self.loro().commit();
        self.loro().export(ExportMode::Snapshot).expect("snapshot export")
    }

    /// A snapshot containing exactly the history up to `version`.
    fn snapshot_at(&self, version: &Frontiers) -> Result<Vec<u8>, Error> {
        self.loro().commit();
        self.loro()
            .export(ExportMode::SnapshotAt { version: std::borrow::Cow::Borrowed(version) })
            .map_err(loro_err)
    }

    /// Everything after `vv`, or `None` if there's nothing new.
    fn export_since(&self, vv: &VersionVector) -> Option<Vec<u8>> {
        self.loro().commit();
        if self.loro().oplog_vv() == *vv {
            return None;
        }
        self.loro().export(ExportMode::updates(vv)).ok()
    }

    fn export_all(&self) -> Vec<u8> {
        self.loro().commit();
        self.loro().export(ExportMode::all_updates()).expect("export")
    }

    fn import_update(&self, bytes: &[u8]) -> Result<(), Error> {
        self.loro().import(bytes).map_err(loro_err)?;
        Ok(())
    }

    fn version(&self) -> VersionVector {
        self.loro().commit();
        self.loro().oplog_vv()
    }

    /// A read-only copy as it was at `vv`.
    fn fork_at_vv(&self, vv: &VersionVector) -> Result<Self, Error> {
        self.loro().commit();
        let f = self.loro().vv_to_frontiers(vv);
        let doc = self.loro().fork_at(&f).map_err(loro_err)?;
        Ok(Self::from_loro(doc))
    }
}

// ------------------------------------------------- reading values from maps

pub(crate) fn val(v: Option<ValueOrContainer>) -> Option<LoroValue> {
    match v? {
        ValueOrContainer::Value(v) => Some(v),
        ValueOrContainer::Container(_) => None,
    }
}

pub(crate) fn as_str(v: &LoroValue) -> Option<String> {
    match v {
        LoroValue::String(s) => Some(s.to_string()),
        _ => None,
    }
}

pub(crate) fn as_i64(v: &LoroValue) -> Option<i64> {
    match v {
        LoroValue::I64(i) => Some(*i),
        LoroValue::Double(d) => Some(*d as i64),
        _ => None,
    }
}

pub(crate) fn as_bin(v: &LoroValue) -> Option<Vec<u8>> {
    match v {
        LoroValue::Binary(b) => Some(b.to_vec()),
        _ => None,
    }
}

pub(crate) fn as_bool(v: &LoroValue) -> Option<bool> {
    match v {
        LoroValue::Bool(b) => Some(*b),
        _ => None,
    }
}
